//! Media previews of the Files view (SPEC §12A, ADR 0122): which files are media, a file read
//! in chunks over `fs.read_bytes`, and the cache of decoded images.
//! Pure: the shell owns the gpui images (`T`) and frees the ones handed back.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use gpui::ImageFormat;
use mkrew_protocol::{FS_READ_BYTES_MAX, FsBytes};
use ulid::Ulid;

use crate::documents::is_missing;
use crate::split::FileKey;

/// A larger file is not read past its first chunk.
pub const MAX_FILE_BYTES: u64 = 64 * 1024 * 1024;
/// A larger image is not decoded (decoding would take gigabytes).
pub const MAX_PIXELS: u64 = 100_000_000;
pub const MAX_SIDE: u32 = 16_384;
/// Decoded pixels plus file bytes the cache keeps beyond what is shown.
pub const CACHE_BUDGET: u64 = 256 * 1024 * 1024;
/// A file that changes during this many reads in a row fails.
pub const MAX_TRIES: u8 = 3;

/// What a media file is drawn as.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Image,
    Svg,
}

impl Kind {
    /// By extension, ASCII case-insensitive; `None` = not media.
    pub fn of(path: &str) -> Option<Kind> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let (_, ext) = name.rsplit_once('.')?;
        let is = |list: &[&str]| list.iter().any(|known| known.eq_ignore_ascii_case(ext));
        if is(&[
            "png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "ico",
        ]) {
            Some(Kind::Image)
        } else if is(&["svg"]) {
            Some(Kind::Svg)
        } else {
            None
        }
    }
}

/// Why a media file is not shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Read(String),
    Removed,
    TooLarge(u64),
    TooManyPixels { width: u32, height: u32 },
    Decode(String),
}

impl Failure {
    /// A failed `fs.read_bytes`: a missing file is `Removed`.
    pub fn of_error(error: String) -> Failure {
        if is_missing(&error) {
            Failure::Removed
        } else {
            Failure::Read(error)
        }
    }
}

/// One file being read, chunk after chunk.
#[derive(Debug, Default)]
pub struct Read {
    data: Vec<u8>,
    size: u64,
    version: Option<String>,
    tries: u8,
}

/// What to do after a chunk.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Next { offset: u64, len: u32 },
    Done { bytes: Vec<u8>, version: String },
    Failed(Failure),
}

impl Read {
    /// The first `fs.read_bytes` (offset, len) of a file.
    pub const FIRST: (u64, u32) = (0, FS_READ_BYTES_MAX);

    pub fn chunk(&mut self, got: FsBytes) -> Step {
        if self
            .version
            .as_ref()
            .is_some_and(|version| *version != got.version)
        {
            self.tries += 1;
            if self.tries >= MAX_TRIES {
                return Step::Failed(Failure::Read(
                    "The file kept changing while it was read.".into(),
                ));
            }
            *self = Read {
                tries: self.tries,
                ..Read::default()
            };
            return Step::Next {
                offset: 0,
                len: FS_READ_BYTES_MAX,
            };
        }
        if self.version.is_none() {
            if got.size > MAX_FILE_BYTES {
                return Step::Failed(Failure::TooLarge(got.size));
            }
            self.size = got.size;
            self.version = Some(got.version);
        }
        let short = got.data.is_empty();
        self.data.extend_from_slice(&got.data);
        let have = self.data.len() as u64;
        if have >= self.size {
            return Step::Done {
                bytes: std::mem::take(&mut self.data),
                version: self.version.take().unwrap_or_default(),
            };
        }
        if short {
            return Step::Failed(Failure::Read("The file ended early.".into()));
        }
        let left = (self.size - have).min(u64::from(FS_READ_BYTES_MAX));
        Step::Next {
            offset: have,
            len: u32::try_from(left).unwrap_or(FS_READ_BYTES_MAX),
        }
    }
}

/// gpui's format of a whole file: SVG by kind, others sniffed (a wrong extension still shows).
pub fn format(bytes: &[u8], kind: Kind) -> Result<ImageFormat, Failure> {
    if kind == Kind::Svg {
        return Ok(ImageFormat::Svg);
    }
    let sniffed = image::guess_format(bytes).map_err(|error| Failure::Decode(error.to_string()))?;
    Ok(match sniffed {
        image::ImageFormat::Png => ImageFormat::Png,
        image::ImageFormat::Jpeg => ImageFormat::Jpeg,
        image::ImageFormat::WebP => ImageFormat::Webp,
        image::ImageFormat::Gif => ImageFormat::Gif,
        image::ImageFormat::Bmp => ImageFormat::Bmp,
        image::ImageFormat::Tiff => ImageFormat::Tiff,
        image::ImageFormat::Ico => ImageFormat::Ico,
        image::ImageFormat::Pnm => ImageFormat::Pnm,
        other => return Err(Failure::Decode(format!("{other:?} images are not shown"))),
    })
}

/// The pixel size from the header alone, refused over the limits; `None` for an SVG (gpui
/// caps its raster side itself).
pub fn check_size(bytes: &[u8], kind: Kind) -> Result<Option<(u32, u32)>, Failure> {
    if kind == Kind::Svg {
        return Ok(None);
    }
    let (width, height) = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| Failure::Decode(error.to_string()))?
        .into_dimensions()
        .map_err(|error| Failure::Decode(error.to_string()))?;
    if width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(Failure::TooManyPixels { width, height });
    }
    Ok(Some((width, height)))
}

/// A file of a workspace (its folder in `FileKey::task`).
pub type Key = (Ulid, FileKey);

/// A decoded file.
#[derive(Debug, Clone)]
pub struct Ready<T> {
    pub image: T,
    /// The file as read: copied to the clipboard, and an SVG's source for sharper renders.
    pub bytes: Arc<[u8]>,
    pub format: ImageFormat,
    pub version: String,
    /// Natural size in pixels (an SVG's own size).
    pub width: u32,
    pub height: u32,
    /// Decoded pixels plus `bytes`, in bytes.
    pub cost: u64,
}

#[derive(Debug, Clone)]
pub enum State<T> {
    Loading,
    Ready(Ready<T>),
    Failed(Failure),
}

/// What the shell asks the daemon for after [`Cache::want`].
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Want {
    Nothing,
    /// The whole file.
    Read,
    /// Only its version (`len` 0): it may have changed.
    Check,
}

#[derive(Debug)]
struct Slot<T> {
    state: State<T>,
    stamp: u64,
    /// Its folder changed since it was read.
    stale: bool,
    /// A read or a check is in flight.
    busy: bool,
    /// Its folder changed while the read or check in flight ran: the result may predate it.
    changed: bool,
}

/// Decoded media by file, the least recently wanted evicted first.
#[derive(Debug)]
pub struct Cache<T> {
    slots: HashMap<Key, Slot<T>>,
    used: u64,
    clock: u64,
    budget: u64,
}

impl<T> Cache<T> {
    pub fn new(budget: u64) -> Self {
        Cache {
            slots: HashMap::new(),
            used: 0,
            clock: 0,
            budget,
        }
    }

    pub fn state(&self, key: &Key) -> Option<&State<T>> {
        self.slots.get(key).map(|slot| &slot.state)
    }

    /// `key` is shown or about to be: what to ask for, if anything (nothing while a read or a
    /// check is in flight, nor after a failure until [`Cache::retry`]).
    pub fn want(&mut self, key: &Key) -> Want {
        self.clock += 1;
        let stamp = self.clock;
        let Some(slot) = self.slots.get_mut(key) else {
            let slot = Slot {
                state: State::Loading,
                stamp,
                stale: false,
                busy: true,
                changed: false,
            };
            self.slots.insert(key.clone(), slot);
            return Want::Read;
        };
        slot.stamp = stamp;
        if slot.busy || !slot.stale || !matches!(slot.state, State::Ready(_)) {
            return Want::Nothing;
        }
        slot.busy = true;
        slot.changed = false;
        Want::Check
    }

    /// The answer to a `Check`: the same version clears it; another one asks for a `Read`
    /// (the old image stays until [`Cache::ready`]).
    pub fn checked(&mut self, key: &Key, version: &str) -> Want {
        let Some(slot) = self.slots.get_mut(key) else {
            return Want::Nothing;
        };
        match &slot.state {
            State::Ready(ready) if ready.version == version => {
                slot.stale = false;
                slot.busy = false;
                Want::Nothing
            }
            _ => {
                slot.changed = false;
                Want::Read
            }
        }
    }

    /// Stores a decoded file; returns the images to free: its previous one and the least
    /// recently wanted ones over the budget, never one in `keep` (shown now).
    pub fn ready(&mut self, key: Key, ready: Ready<T>, keep: &[Key]) -> Vec<T> {
        self.clock += 1;
        self.used += ready.cost;
        let mut freed = Vec::new();
        let changed = self.slots.get(&key).is_some_and(|slot| slot.changed);
        let slot = Slot {
            state: State::Ready(ready),
            stamp: self.clock,
            stale: changed,
            busy: false,
            changed: false,
        };
        if let Some(Slot {
            state: State::Ready(old),
            ..
        }) = self.slots.insert(key.clone(), slot)
        {
            self.used -= old.cost;
            freed.push(old.image);
        }
        while self.used > self.budget {
            let victim = (self.slots.iter())
                .filter(|(k, slot)| {
                    **k != key
                        && !keep.contains(k)
                        && !slot.busy
                        && matches!(slot.state, State::Ready(_))
                })
                .min_by_key(|(_, slot)| slot.stamp)
                .map(|(k, _)| k.clone());
            let Some(victim) = victim else { break };
            if let Some(Slot {
                state: State::Ready(old),
                ..
            }) = self.slots.remove(&victim)
            {
                self.used -= old.cost;
                freed.push(old.image);
            }
        }
        freed
    }

    /// A read failed: returns the image it replaces, to free.
    pub fn failed(&mut self, key: Key, failure: Failure) -> Option<T> {
        self.clock += 1;
        let changed = self.slots.get(&key).is_some_and(|slot| slot.changed);
        let slot = Slot {
            state: State::Failed(failure),
            stamp: self.clock,
            stale: false,
            busy: false,
            changed: false,
        };
        let old = self.slots.insert(key.clone(), slot);
        if changed {
            self.slots.remove(&key);
        }
        match old {
            Some(Slot {
                state: State::Ready(old),
                ..
            }) => {
                self.used -= old.cost;
                Some(old.image)
            }
            _ => None,
        }
    }

    /// Nobody shows `key` any more: a first read is forgotten, a check ends.
    pub fn abandon(&mut self, key: &Key) {
        match self.slots.get_mut(key) {
            Some(slot) if matches!(slot.state, State::Loading) => {
                self.slots.remove(key);
            }
            Some(slot) => slot.busy = false,
            None => {}
        }
    }

    /// The Retry button: a failed file is read again when next wanted.
    pub fn retry(&mut self, key: &Key) {
        if matches!(self.state(key), Some(State::Failed(_))) {
            self.slots.remove(key);
        }
    }

    /// `git.changed` of folder `task` of `project_id`: its decoded files are checked when next
    /// wanted, its failed ones are read again.
    pub fn mark_stale(&mut self, project_id: Ulid, task: Option<Ulid>) {
        self.slots.retain(|(project, file), slot| {
            if *project != project_id || file.task != task {
                return true;
            }
            slot.stale = true;
            slot.changed |= slot.busy;
            !matches!(slot.state, State::Failed(_))
        });
    }

    /// Keeps the files `keep` says; returns the images of the others, to free.
    pub fn retain(&mut self, keep: impl Fn(&Key) -> bool) -> Vec<T> {
        let gone: Vec<Key> = self.slots.keys().filter(|k| !keep(k)).cloned().collect();
        let mut freed = Vec::new();
        for key in gone {
            if let Some(Slot {
                state: State::Ready(old),
                ..
            }) = self.slots.remove(&key)
            {
                self.used -= old.cost;
                freed.push(old.image);
            }
        }
        freed
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn key(path: &str) -> Key {
        (Ulid::nil(), FileKey::new(path, None))
    }

    fn chunk(data: &[u8], size: u64, version: &str) -> FsBytes {
        FsBytes {
            data: data.to_vec(),
            size,
            version: version.into(),
        }
    }

    fn ready(image: u32, cost: u64, version: &str) -> Ready<u32> {
        Ready {
            image,
            bytes: Arc::from(&b""[..]),
            format: ImageFormat::Png,
            version: version.into(),
            width: 1,
            height: 1,
            cost,
        }
    }

    fn png(width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        image::RgbaImage::new(width, height)
            .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
            .unwrap();
        out
    }

    #[test]
    fn kinds_follow_the_extension_in_any_case() {
        assert_eq!(Kind::of("a/b.PNG"), Some(Kind::Image));
        assert_eq!(Kind::of("x.jpeg"), Some(Kind::Image));
        assert_eq!(Kind::of("icons/logo.Svg"), Some(Kind::Svg));
        assert_eq!(Kind::of("README.md"), None);
        assert_eq!(Kind::of("Makefile"), None);
        assert_eq!(Kind::of("dir.png/notes"), None);
    }

    #[test]
    fn chunks_assemble_the_file() {
        let mut read = Read::default();
        assert_eq!(Read::FIRST, (0, FS_READ_BYTES_MAX));
        assert_eq!(
            read.chunk(chunk(b"abc", 5, "v1")),
            Step::Next { offset: 3, len: 2 }
        );
        assert_eq!(
            read.chunk(chunk(b"de", 5, "v1")),
            Step::Done {
                bytes: b"abcde".to_vec(),
                version: "v1".into()
            }
        );
    }

    #[test]
    fn a_file_over_the_cap_stops_after_the_first_chunk() {
        let mut read = Read::default();
        let step = read.chunk(chunk(b"abc", MAX_FILE_BYTES + 1, "v1"));
        assert_eq!(step, Step::Failed(Failure::TooLarge(MAX_FILE_BYTES + 1)));
    }

    #[test]
    fn a_change_between_chunks_starts_over_and_fails_on_the_third_try() {
        let mut read = Read::default();
        let again = Step::Next {
            offset: 0,
            len: FS_READ_BYTES_MAX,
        };
        assert!(matches!(
            read.chunk(chunk(b"a", 3, "v1")),
            Step::Next { .. }
        ));
        assert_eq!(read.chunk(chunk(b"b", 3, "v2")), again);
        assert!(matches!(
            read.chunk(chunk(b"a", 3, "v2")),
            Step::Next { .. }
        ));
        assert_eq!(read.chunk(chunk(b"b", 3, "v3")), again);
        assert!(matches!(
            read.chunk(chunk(b"a", 3, "v3")),
            Step::Next { .. }
        ));
        assert!(matches!(
            read.chunk(chunk(b"b", 3, "v4")),
            Step::Failed(Failure::Read(_))
        ));
    }

    #[test]
    fn a_missing_file_is_removed() {
        assert_eq!(
            Failure::of_error(format!("no file a.png in project {}", Ulid::nil())),
            Failure::Removed
        );
        assert!(matches!(
            Failure::of_error("connection lost".into()),
            Failure::Read(_)
        ));
    }

    #[test]
    fn sizes_are_read_from_the_header_and_limited() {
        assert_eq!(check_size(&png(3, 2), Kind::Image), Ok(Some((3, 2))));
        assert_eq!(format(&png(3, 2), Kind::Image), Ok(ImageFormat::Png));
        assert_eq!(check_size(b"<svg/>", Kind::Svg), Ok(None));
        assert_eq!(
            check_size(&png(MAX_SIDE + 1, 1), Kind::Image),
            Err(Failure::TooManyPixels {
                width: MAX_SIDE + 1,
                height: 1
            })
        );
    }

    #[test]
    fn empty_and_truncated_images_are_decode_failures() {
        assert!(matches!(
            check_size(b"", Kind::Image),
            Err(Failure::Decode(_))
        ));
        assert!(matches!(format(b"", Kind::Image), Err(Failure::Decode(_))));
        let cut = &png(3, 2)[..12];
        assert!(matches!(
            check_size(cut, Kind::Image),
            Err(Failure::Decode(_))
        ));
    }

    #[test]
    fn the_least_recently_used_entry_is_evicted_but_never_a_shown_one() {
        let mut cache = Cache::new(10);
        let (a, b, c) = (key("a.png"), key("b.png"), key("c.png"));
        for k in [&a, &b, &c] {
            assert_eq!(cache.want(k), Want::Read);
        }
        assert!(cache.ready(a.clone(), ready(1, 4, "v"), &[]).is_empty());
        assert!(cache.ready(b.clone(), ready(2, 4, "v"), &[]).is_empty());
        assert_eq!(cache.want(&a), Want::Nothing);
        // c needs room: b is now the least recently wanted, but b is shown.
        assert_eq!(
            cache.ready(c.clone(), ready(3, 4, "v"), &[b.clone()]),
            vec![1]
        );
        assert!(cache.state(&a).is_none());
        assert!(matches!(cache.state(&b), Some(State::Ready(_))));
    }

    #[test]
    fn a_stale_entry_keeps_its_image_until_the_new_one_is_ready() {
        let mut cache = Cache::new(100);
        let a = key("a.png");
        cache.want(&a);
        cache.ready(a.clone(), ready(1, 4, "v1"), &[]);
        cache.mark_stale(Ulid::nil(), None);
        assert_eq!(cache.want(&a), Want::Check);
        assert_eq!(cache.want(&a), Want::Nothing, "one check at a time");
        assert_eq!(cache.checked(&a, "v2"), Want::Read);
        assert!(matches!(cache.state(&a), Some(State::Ready(r)) if r.image == 1));
        assert_eq!(cache.ready(a.clone(), ready(2, 4, "v2"), &[]), vec![1]);
        cache.mark_stale(Ulid::nil(), None);
        assert_eq!(cache.want(&a), Want::Check);
        assert_eq!(cache.checked(&a, "v2"), Want::Nothing);
        assert_eq!(cache.want(&a), Want::Nothing);
    }

    #[test]
    fn a_failed_read_is_retried_on_demand() {
        let mut cache: Cache<u32> = Cache::new(100);
        let a = key("a.png");
        cache.want(&a);
        assert_eq!(cache.failed(a.clone(), Failure::Read("lost".into())), None);
        assert_eq!(cache.want(&a), Want::Nothing);
        cache.retry(&a);
        assert_eq!(cache.want(&a), Want::Read);
    }

    #[test]
    fn an_abandoned_read_reads_again_when_wanted() {
        let mut cache: Cache<u32> = Cache::new(100);
        let a = key("a.png");
        assert_eq!(cache.want(&a), Want::Read);
        cache.abandon(&a);
        assert!(cache.state(&a).is_none());
        assert_eq!(cache.want(&a), Want::Read);
    }

    #[test]
    fn a_change_in_its_folder_reads_a_removed_file_again() {
        let mut cache: Cache<u32> = Cache::new(100);
        let a = key("a.png");
        cache.want(&a);
        cache.failed(a.clone(), Failure::Removed);
        cache.mark_stale(Ulid::new(), None);
        assert_eq!(cache.want(&a), Want::Nothing, "another project");
        cache.mark_stale(Ulid::nil(), None);
        assert_eq!(cache.want(&a), Want::Read);
    }

    #[test]
    fn a_change_during_a_read_is_checked_once_it_is_ready() {
        let mut cache = Cache::new(100);
        let a = key("a.png");
        cache.want(&a);
        cache.mark_stale(Ulid::nil(), None);
        cache.ready(a.clone(), ready(1, 4, "v1"), &[]);
        assert_eq!(cache.want(&a), Want::Check);
    }

    #[test]
    fn a_change_during_a_read_that_fails_reads_again() {
        let mut cache: Cache<u32> = Cache::new(100);
        let a = key("a.png");
        cache.want(&a);
        cache.mark_stale(Ulid::nil(), None);
        assert_eq!(cache.failed(a.clone(), Failure::Read("lost".into())), None);
        assert_eq!(cache.want(&a), Want::Read);
    }
}
