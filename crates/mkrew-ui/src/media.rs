//! Media previews of the Files view (SPEC §12A, ADR 0122): which files are media, a file read
//! in chunks over `fs.read_bytes`, and the cache of decoded images.
//! Pure: the shell owns the gpui images (`T`) and frees the ones handed back.

use std::collections::HashMap;
use std::io::Cursor;
use std::sync::Arc;

use gpui::ImageFormat;
use mkrew_core::settings::MdMode;
use mkrew_protocol::{FS_READ_BYTES_MAX, FsBytes, FsEntry};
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
    /// Audio, video, PDF or AVIF: the web view shows the file, nothing here reads it (ADR 0146).
    Page,
}

impl Kind {
    /// By extension, ASCII case-insensitive; `None` = not media.
    pub fn of(path: &str) -> Option<Kind> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let (_, ext) = name.rsplit_once('.')?;
        let is = |list: &[&str]| list.iter().any(|known| known.eq_ignore_ascii_case(ext));
        if is(&[
            "png", "jpg", "jpeg", "jfif", "webp", "gif", "bmp", "tif", "tiff", "ico",
        ]) {
            Some(Kind::Image)
        } else if is(&["svg"]) {
            Some(Kind::Svg)
        } else if is(&[
            // What the web view shows from a `file://` page; it downloads `mov` and `aac`.
            "mp3", "wav", "m4a", "ogg", "opus", "flac", "mp4", "m4v", "webm", "mkv", "pdf", "avif",
        ]) {
            Some(Kind::Page)
        } else {
            None
        }
    }
}

/// A text file whose hover card shows its start: Markdown rendered, HTML as its source.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TextKind {
    Markdown,
    Html,
}

impl TextKind {
    /// By extension, ASCII case-insensitive; `None` = no text card.
    pub fn of(path: &str) -> Option<TextKind> {
        let name = path.rsplit('/').next().unwrap_or(path);
        let (_, ext) = name.rsplit_once('.')?;
        let is = |list: &[&str]| list.iter().any(|known| known.eq_ignore_ascii_case(ext));
        if is(&["md", "markdown"]) {
            Some(TextKind::Markdown)
        } else if is(&["html", "htm"]) {
            Some(TextKind::Html)
        } else {
            None
        }
    }
}

/// A text card reads only the file's start.
pub const TEXT_CARD_BYTES: u32 = 16 * 1024;
/// The Markdown blocks and HTML source lines a text card draws at most (it clips the rest).
pub const TEXT_CARD_BLOCKS: usize = 12;
pub const TEXT_CARD_LINES: usize = 40;

/// The text of a file's first `bytes`; `whole` = the file ends there. A cut file ends at its
/// last line break, so no half character or half line shows; invalid UTF-8 is replaced.
pub fn text_head(bytes: &[u8], whole: bool) -> String {
    let bytes = match bytes.iter().rposition(|b| *b == b'\n') {
        Some(end) if !whole => &bytes[..end],
        _ => bytes,
    };
    String::from_utf8_lossy(bytes).into_owned()
}

/// Why a media file is not shown.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Failure {
    Read(String),
    Removed,
    TooLarge(u64),
    TooManyPixels {
        width: u32,
        height: u32,
    },
    TooManyFrames {
        width: u32,
        height: u32,
        frames: u32,
    },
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

/// The `fs.read_bytes` chunk of a window of a machine: smaller, so one chunk does not hold the
/// link for long.
pub const MACHINE_CHUNK: u32 = 1024 * 1024;

/// The chunk of a read from this computer's daemon (8 MiB) or from a machine (1 MiB).
pub fn chunk_len(machine: bool) -> u32 {
    if machine {
        MACHINE_CHUNK
    } else {
        FS_READ_BYTES_MAX
    }
}

/// One file being read, chunk after chunk.
#[derive(Debug)]
pub struct Read {
    data: Vec<u8>,
    size: u64,
    version: Option<String>,
    tries: u8,
    chunk: u32,
}

/// What to do after a chunk.
#[derive(Debug, PartialEq, Eq)]
pub enum Step {
    Next { offset: u64, len: u32 },
    Done { bytes: Vec<u8>, version: String },
    Failed(Failure),
}

impl Read {
    /// A read in chunks of `chunk` bytes (see [`chunk_len`]).
    pub fn new(chunk: u32) -> Self {
        Read {
            data: Vec::new(),
            size: 0,
            version: None,
            tries: 0,
            chunk,
        }
    }

    /// The first `fs.read_bytes` (offset, len) of the file.
    pub fn first(&self) -> (u64, u32) {
        (0, self.chunk)
    }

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
                ..Read::new(self.chunk)
            };
            return Step::Next {
                offset: 0,
                len: self.chunk,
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
        let left = (self.size - have).min(u64::from(self.chunk));
        Step::Next {
            offset: have,
            len: u32::try_from(left).unwrap_or(self.chunk),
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

/// Whether a copy must be a PNG: gpui's clipboard writes a native image only for these
/// formats, and for SVG only the source text, which almost nothing pastes as a picture.
pub fn copies_as_png(format: ImageFormat) -> bool {
    matches!(
        format,
        ImageFormat::Svg | ImageFormat::Ico | ImageFormat::Pnm
    )
}

/// A PNG of a file the `image` crate decodes (ICO, PNM).
pub fn png_of_file(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let image = image::load_from_memory(bytes).map_err(|error| error.to_string())?;
    let mut png = Vec::new();
    image
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(png)
}

/// A PNG of a gpui frame: straight-alpha BGRA pixels (gpui divides by alpha when it renders).
pub fn png_of_bgra(width: u32, height: u32, bgra: &[u8]) -> Result<Vec<u8>, String> {
    let mut rgba = Vec::with_capacity(bgra.len());
    for px in bgra.as_chunks::<4>().0 {
        rgba.extend([px[2], px[1], px[0], px[3]]);
    }
    let buffer = image::RgbaImage::from_raw(width, height, rgba)
        .ok_or_else(|| "the pixels do not fit the size".to_string())?;
    let mut png = Vec::new();
    buffer
        .write_to(&mut Cursor::new(&mut png), image::ImageFormat::Png)
        .map_err(|error| error.to_string())?;
    Ok(png)
}

/// The pixel size from the header alone, refused over the limits; `None` for an SVG (gpui
/// caps its raster side itself). gpui decodes every frame of an animated GIF at the full
/// canvas size, so a GIF counts `frames x width x height` against `max_pixels` too.
pub fn check_size(
    bytes: &[u8],
    kind: Kind,
    max_pixels: u64,
) -> Result<Option<(u32, u32)>, Failure> {
    if kind == Kind::Svg {
        return Ok(None);
    }
    let decode = |error: image::ImageError| Failure::Decode(error.to_string());
    let reader = image::ImageReader::new(Cursor::new(bytes))
        .with_guessed_format()
        .map_err(|error| Failure::Decode(error.to_string()))?;
    let format = reader.format();
    let (width, height) = reader.into_dimensions().map_err(decode)?;
    let too_many = || Failure::TooManyPixels { width, height };
    let frame = u64::from(width) * u64::from(height);
    if width > MAX_SIDE || height > MAX_SIDE || frame > max_pixels {
        return Err(too_many());
    }
    if format == Some(image::ImageFormat::Gif) {
        use image::AnimationDecoder;
        let frames = image::codecs::gif::GifDecoder::new(Cursor::new(bytes)).map_err(decode)?;
        for (index, next) in frames.into_frames().enumerate() {
            next.map_err(decode)?;
            let counted = u32::try_from(index + 1).unwrap_or(u32::MAX);
            if frame * u64::from(counted) > max_pixels {
                return Err(Failure::TooManyFrames {
                    width,
                    height,
                    frames: counted - 1,
                });
            }
        }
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
                slot.stale = std::mem::take(&mut slot.changed);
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
    /// A check failed for a reason other than a removed file: the image stays and is checked
    /// again only after the next change or connection.
    pub fn check_failed(&mut self, key: &Key) {
        if let Some(slot) = self.slots.get_mut(key) {
            slot.busy = false;
            slot.stale = std::mem::take(&mut slot.changed);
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
        self.mark_where(|(project, file)| *project == project_id && file.task == task);
    }

    /// A new connection: every file may have changed meanwhile, and a failure may come from the
    /// lost connection. Images stay until the new ones are ready.
    pub fn mark_all_stale(&mut self) {
        self.mark_where(|_| true);
    }

    fn mark_where(&mut self, hit: impl Fn(&Key) -> bool) {
        self.slots.retain(|key, slot| {
            if !hit(key) {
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

/// Zoom levels the buttons and keys step through.
pub const ZOOM_STEPS: [f32; 14] = [
    0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0,
];
pub const ZOOM_MIN: f32 = 0.1;
pub const ZOOM_MAX: f32 = 8.0;
/// Zoom factor per wheel line.
pub const WHEEL_STEP: f32 = 1.1;
/// Touchpad scroll pixels that count as one wheel line.
pub const WHEEL_PIXELS_PER_LINE: f32 = 20.0;
/// The sharper render of an SVG has at most this many pixels along its longer side.
pub const SVG_RENDER_MAX_SIDE: f32 = 4096.0;

/// The squares of `side` px along one axis that show, as indices from the image rect's start:
/// the rect covers `start..start + len`, the view `visible.0..visible.1`.
pub fn visible_squares(
    start: f32,
    len: f32,
    visible: (f32, f32),
    side: f32,
) -> std::ops::Range<usize> {
    let from = (visible.0.max(start) - start).max(0.0);
    let to = visible.1.min(start + len) - start;
    if to <= from {
        return 0..0;
    }
    (from / side).floor() as usize..(to / side).ceil() as usize
}

/// Zoom and pan of one media view. `image` is the natural size, `area` the view's, both in
/// logical pixels. `pan` moves the image's centre away from the area's centre.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub struct View {
    /// `None` = fit.
    zoom: Option<f32>,
    pan: (f32, f32),
}

impl View {
    /// Fit: as large as the area allows, never above 100 %.
    pub fn fit_scale(image: (f32, f32), area: (f32, f32)) -> f32 {
        if image.0 <= 0.0 || image.1 <= 0.0 {
            return 1.0;
        }
        (area.0 / image.0).min(area.1 / image.1).min(1.0)
    }

    pub fn scale(&self, image: (f32, f32), area: (f32, f32)) -> f32 {
        self.zoom.unwrap_or_else(|| Self::fit_scale(image, area))
    }

    pub fn is_fit(&self) -> bool {
        self.zoom.is_none()
    }

    pub fn zoom_in(&mut self, image: (f32, f32), area: (f32, f32)) {
        let now = self.scale(image, area);
        let next = ZOOM_STEPS.iter().copied().find(|step| *step > now * 1.001);
        self.set(next.unwrap_or(ZOOM_MAX), image, area);
    }

    /// The lowest zoom: `ZOOM_MIN`, or the fit scale when the image fits smaller than that.
    fn floor(image: (f32, f32), area: (f32, f32)) -> f32 {
        ZOOM_MIN.min(Self::fit_scale(image, area))
    }

    pub fn zoom_out(&mut self, image: (f32, f32), area: (f32, f32)) {
        let now = self.scale(image, area);
        let next = ZOOM_STEPS
            .iter()
            .rev()
            .copied()
            .find(|step| *step < now * 0.999);
        self.set(next.unwrap_or(Self::floor(image, area)), image, area);
    }

    /// Fit <-> 100 %, centred.
    pub fn toggle_fit(&mut self) {
        *self = if self.is_fit() {
            View {
                zoom: Some(1.0),
                pan: (0.0, 0.0),
            }
        } else {
            View::default()
        };
    }

    /// `lines` up (positive) zooms in around `at` (area coordinates): that point of the image
    /// stays under the pointer.
    pub fn wheel(&mut self, lines: f32, at: (f32, f32), image: (f32, f32), area: (f32, f32)) {
        let old = self.scale(image, area);
        let new = (old * WHEEL_STEP.powf(lines)).clamp(Self::floor(image, area), ZOOM_MAX);
        let centre = (area.0 / 2.0, area.1 / 2.0);
        let point = (
            (at.0 - centre.0 - self.pan.0) / old,
            (at.1 - centre.1 - self.pan.1) / old,
        );
        self.zoom = Some(new);
        self.pan = (
            at.0 - centre.0 - point.0 * new,
            at.1 - centre.1 - point.1 * new,
        );
        self.clamp(image, area);
    }

    /// A drag on the image; nothing in fit.
    pub fn pan_by(&mut self, delta: (f32, f32), image: (f32, f32), area: (f32, f32)) {
        if self.is_fit() {
            return;
        }
        self.pan = (self.pan.0 + delta.0, self.pan.1 + delta.1);
        self.clamp(image, area);
    }

    /// Where the image is drawn in the area: (x, y, width, height).
    pub fn rect(&self, image: (f32, f32), area: (f32, f32)) -> (f32, f32, f32, f32) {
        let scale = self.scale(image, area);
        let (w, h) = (image.0 * scale, image.1 * scale);
        (
            (area.0 - w) / 2.0 + self.pan.0,
            (area.1 - h) / 2.0 + self.pan.1,
            w,
            h,
        )
    }

    fn set(&mut self, zoom: f32, image: (f32, f32), area: (f32, f32)) {
        self.zoom = Some(zoom.clamp(Self::floor(image, area), ZOOM_MAX));
        self.clamp(image, area);
    }

    /// A larger image's edge never comes inside the area; a smaller one stays centred.
    fn clamp(&mut self, image: (f32, f32), area: (f32, f32)) {
        let scale = self.scale(image, area);
        let room = |size: f32, space: f32| ((size * scale - space) / 2.0).max(0.0);
        let (x, y) = (room(image.0, area.0), room(image.1, area.1));
        self.pan = (self.pan.0.clamp(-x, x), self.pan.1.clamp(-y, y));
    }
}

/// The folder of a tree path (`""` = the root).
pub fn parent(path: &str) -> &str {
    path.rsplit_once('/').map_or("", |(dir, _)| dir)
}

/// The previous or next media file among `siblings` (tree order); `None` at either end.
pub fn step(siblings: &[FsEntry], current: &str, forward: bool) -> Option<String> {
    let media: Vec<&str> = (siblings.iter())
        .filter(|entry| !entry.is_dir && Kind::of(&entry.path).is_some())
        .map(|entry| entry.path.as_str())
        .collect();
    let at = media.iter().position(|path| *path == current)?;
    let next = if forward {
        at.checked_add(1)?
    } else {
        at.checked_sub(1)?
    };
    media.get(next).map(|path| (*path).to_owned())
}

/// A file leaf draws the media view: an image always, an SVG unless its leaf is in source
/// mode ("Edit source", ADR 0122).
pub fn shows_media(path: &str, md: Option<MdMode>) -> bool {
    match Kind::of(path) {
        Some(Kind::Image | Kind::Page) => true,
        Some(Kind::Svg) => md != Some(MdMode::Source),
        None => false,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn text_cards_are_markdown_and_html_files() {
        assert_eq!(TextKind::of("docs/README.MD"), Some(TextKind::Markdown));
        assert_eq!(TextKind::of("a.markdown"), Some(TextKind::Markdown));
        assert_eq!(TextKind::of("site/index.html"), Some(TextKind::Html));
        assert_eq!(TextKind::of("old.HTM"), Some(TextKind::Html));
        for path in ["a.mdx", "md", "html/a.rs", "a.png", "x.md/notes"] {
            assert_eq!(TextKind::of(path), None, "{path}");
        }
    }

    #[test]
    fn a_cut_text_head_ends_at_its_last_whole_line() {
        // "é" is two bytes: the cut fell inside it.
        let cut = "one\ntwo\nthré".as_bytes();
        let cut = &cut[..cut.len() - 1];
        assert_eq!(text_head(cut, false), "one\ntwo");
        assert_eq!(text_head(b"one\ntwo", true), "one\ntwo");
        // One long cut line keeps what it has.
        assert_eq!(text_head(b"abc", false), "abc");
    }

    #[test]
    fn only_formats_the_clipboard_cannot_hold_copy_as_png() {
        for format in [ImageFormat::Svg, ImageFormat::Ico, ImageFormat::Pnm] {
            assert!(copies_as_png(format), "{format:?}");
        }
        for format in [
            ImageFormat::Png,
            ImageFormat::Jpeg,
            ImageFormat::Gif,
            ImageFormat::Webp,
            ImageFormat::Bmp,
            ImageFormat::Tiff,
        ] {
            assert!(!copies_as_png(format), "{format:?}");
        }
    }

    #[test]
    fn a_bgra_frame_becomes_a_png_with_straight_rgba() {
        // One half-transparent red pixel, straight-alpha BGRA: only the channels swap.
        let png = png_of_bgra(1, 1, &[0, 0, 200, 128]).unwrap();
        let back = image::load_from_memory(&png).unwrap().to_rgba8();
        assert_eq!(back.get_pixel(0, 0).0, [200, 0, 0, 128]);
        assert!(png_of_bgra(2, 2, &[0; 4]).is_err());
    }

    #[test]
    fn an_ico_or_pnm_file_becomes_a_png() {
        let pnm = b"P3 1 1 255 255 0 0";
        let png = png_of_file(pnm).unwrap();
        assert_eq!(image::guess_format(&png).unwrap(), image::ImageFormat::Png);
        assert!(png_of_file(b"not an image").is_err());
    }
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
        for path in ["a/song.mp3", "clip.MP4", "Meeting 1.wav", "spec.pdf"] {
            assert_eq!(Kind::of(path), Some(Kind::Page), "{path}");
        }
        assert_eq!(Kind::of("README.md"), None);
        assert_eq!(Kind::of("Makefile"), None);
        assert_eq!(Kind::of("dir.png/notes"), None);
    }

    #[test]
    fn chunks_assemble_the_file() {
        let mut read = Read::new(FS_READ_BYTES_MAX);
        assert_eq!(read.first(), (0, FS_READ_BYTES_MAX));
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
    fn a_machine_window_reads_in_one_mebibyte_chunks() {
        assert_eq!(chunk_len(false), FS_READ_BYTES_MAX);
        let mut read = Read::new(chunk_len(true));
        assert_eq!(read.first(), (0, 1024 * 1024));
        let step = read.chunk(chunk(&[0; 1024 * 1024], 3 * 1024 * 1024 + 5, "v1"));
        assert_eq!(
            step,
            Step::Next {
                offset: 1024 * 1024,
                len: 1024 * 1024
            }
        );
    }

    #[test]
    fn a_file_over_the_cap_stops_after_the_first_chunk() {
        let mut read = Read::new(FS_READ_BYTES_MAX);
        let step = read.chunk(chunk(b"abc", MAX_FILE_BYTES + 1, "v1"));
        assert_eq!(step, Step::Failed(Failure::TooLarge(MAX_FILE_BYTES + 1)));
    }

    #[test]
    fn a_change_between_chunks_starts_over_and_fails_on_the_third_try() {
        let mut read = Read::new(FS_READ_BYTES_MAX);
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
        assert_eq!(
            check_size(&png(3, 2), Kind::Image, MAX_PIXELS),
            Ok(Some((3, 2)))
        );
        assert_eq!(format(&png(3, 2), Kind::Image), Ok(ImageFormat::Png));
        assert_eq!(check_size(b"<svg/>", Kind::Svg, MAX_PIXELS), Ok(None));
        assert_eq!(
            check_size(&png(MAX_SIDE + 1, 1), Kind::Image, MAX_PIXELS),
            Err(Failure::TooManyPixels {
                width: MAX_SIDE + 1,
                height: 1
            })
        );
    }

    fn gif(frames: u32, width: u32, height: u32) -> Vec<u8> {
        let mut out = Vec::new();
        {
            let mut encoder = image::codecs::gif::GifEncoder::new(&mut out);
            for _ in 0..frames {
                let frame = image::Frame::new(image::RgbaImage::new(width, height));
                encoder.encode_frame(frame).unwrap();
            }
        }
        out
    }

    #[test]
    fn an_animated_gif_counts_every_frame_against_the_pixel_limit() {
        let three = gif(3, 10, 10);
        // 3 frames x 100 px = 300: over 299 (the third frame passes it), within 300.
        assert_eq!(
            check_size(&three, Kind::Image, 299),
            Err(Failure::TooManyFrames {
                width: 10,
                height: 10,
                frames: 2
            })
        );
        assert_eq!(check_size(&three, Kind::Image, 300), Ok(Some((10, 10))));
        // A still image is only one frame.
        assert_eq!(
            check_size(&png(10, 10), Kind::Image, 100),
            Ok(Some((10, 10)))
        );
    }

    #[test]
    fn only_the_visible_squares_of_a_checkerboard_are_counted() {
        // An image rect from 100 to 180 px, squares of 8: the view shows 120..140.
        assert_eq!(visible_squares(100.0, 80.0, (120.0, 140.0), 8.0), 2..5);
        // Fully visible: every square, the last one partial.
        assert_eq!(visible_squares(0.0, 20.0, (-50.0, 50.0), 8.0), 0..3);
        // Scrolled off either side: nothing.
        assert_eq!(visible_squares(100.0, 80.0, (0.0, 90.0), 8.0), 0..0);
        assert_eq!(visible_squares(100.0, 80.0, (200.0, 300.0), 8.0), 0..0);
    }

    #[test]
    fn empty_and_truncated_images_are_decode_failures() {
        assert!(matches!(
            check_size(b"", Kind::Image, MAX_PIXELS),
            Err(Failure::Decode(_))
        ));
        assert!(matches!(format(b"", Kind::Image), Err(Failure::Decode(_))));
        let cut = &png(3, 2)[..12];
        assert!(matches!(
            check_size(cut, Kind::Image, MAX_PIXELS),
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
            cache.ready(c.clone(), ready(3, 4, "v"), std::slice::from_ref(&b)),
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
    fn a_change_during_a_check_is_checked_again() {
        let mut cache = Cache::new(100);
        let a = key("a.png");
        cache.want(&a);
        cache.ready(a.clone(), ready(1, 4, "v1"), &[]);
        cache.mark_stale(Ulid::nil(), None);
        assert_eq!(cache.want(&a), Want::Check);
        cache.mark_stale(Ulid::nil(), None);
        assert_eq!(cache.checked(&a, "v1"), Want::Nothing);
        assert_eq!(
            cache.want(&a),
            Want::Check,
            "the check may predate the change"
        );
        assert_eq!(cache.checked(&a, "v1"), Want::Nothing);
        assert_eq!(
            cache.want(&a),
            Want::Nothing,
            "nothing changed since: no loop"
        );
    }

    #[test]
    fn a_check_that_failed_is_not_repeated_until_the_next_change() {
        let mut cache = Cache::new(100);
        let a = key("a.png");
        cache.want(&a);
        cache.ready(a.clone(), ready(1, 4, "v1"), &[]);
        cache.mark_stale(Ulid::nil(), None);
        assert_eq!(cache.want(&a), Want::Check);
        cache.check_failed(&a);
        assert!(matches!(cache.state(&a), Some(State::Ready(r)) if r.image == 1));
        assert_eq!(cache.want(&a), Want::Nothing);
        cache.mark_stale(Ulid::nil(), None);
        assert_eq!(cache.want(&a), Want::Check);
        // A change during a failed check is still checked once.
        cache.mark_stale(Ulid::nil(), None);
        cache.check_failed(&a);
        assert_eq!(cache.want(&a), Want::Check);
        cache.check_failed(&a);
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
    fn a_new_connection_checks_every_image_and_forgets_every_failure() {
        let mut cache = Cache::new(100);
        let (ok, bad, busy) = (key("ok.png"), key("bad.png"), key("busy.png"));
        cache.want(&ok);
        cache.ready(ok.clone(), ready(1, 4, "v1"), &[]);
        cache.want(&bad);
        cache.failed(bad.clone(), Failure::Read("lost".into()));
        cache.want(&busy);
        cache.mark_all_stale();
        assert_eq!(cache.want(&ok), Want::Check);
        assert!(matches!(cache.state(&ok), Some(State::Ready(r)) if r.image == 1));
        assert_eq!(cache.want(&bad), Want::Read);
        cache.ready(busy.clone(), ready(2, 4, "v1"), &[]);
        assert_eq!(
            cache.want(&busy),
            Want::Check,
            "a read in flight is checked after"
        );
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

    const IMAGE: (f32, f32) = (400.0, 200.0);
    const AREA: (f32, f32) = (200.0, 200.0);

    fn entry(path: &str, is_dir: bool) -> FsEntry {
        FsEntry {
            name: path.rsplit('/').next().unwrap_or(path).into(),
            path: path.into(),
            is_dir,
            ignored: false,
            marker: None,
            has_changes: false,
        }
    }

    #[test]
    fn fit_never_enlarges_a_small_image() {
        assert_eq!(View::default().scale((16.0, 16.0), AREA), 1.0);
        assert_eq!(View::default().scale(IMAGE, AREA), 0.5);
        assert_eq!(
            View::default().rect((16.0, 16.0), AREA),
            (92.0, 92.0, 16.0, 16.0)
        );
    }

    #[test]
    fn zoom_steps_are_clamped_and_fit_toggles_with_actual_size() {
        let mut view = View::default();
        view.zoom_in(IMAGE, AREA);
        assert_eq!(view.scale(IMAGE, AREA), 0.67);
        view.toggle_fit();
        assert!(view.is_fit());
        view.toggle_fit();
        assert_eq!(view.scale(IMAGE, AREA), 1.0);
        for _ in 0..20 {
            view.zoom_in(IMAGE, AREA);
        }
        assert_eq!(view.scale(IMAGE, AREA), ZOOM_MAX);
        for _ in 0..20 {
            view.zoom_out(IMAGE, AREA);
        }
        assert_eq!(view.scale(IMAGE, AREA), ZOOM_MIN);
    }

    #[test]
    fn wheel_zoom_keeps_the_point_under_the_pointer() {
        let mut view = View::default();
        view.toggle_fit(); // 100 %: the image is 400 x 200 in a 200 x 200 area
        let at = (150.0, 100.0);
        let before = view.rect(IMAGE, AREA);
        let image_x = (at.0 - before.0) / before.2;
        view.wheel(2.0, at, IMAGE, AREA);
        let after = view.rect(IMAGE, AREA);
        assert!((view.scale(IMAGE, AREA) - 1.21).abs() < 1e-4);
        assert!(((at.0 - after.0) / after.2 - image_x).abs() < 1e-4);
    }

    #[test]
    fn pan_stays_inside_the_image() {
        let mut view = View::default();
        view.pan_by((50.0, 0.0), IMAGE, AREA);
        assert_eq!(view.rect(IMAGE, AREA).0, 0.0, "fit does not pan");
        view.toggle_fit();
        view.pan_by((1000.0, 1000.0), IMAGE, AREA);
        // 400 px wide in 200: at most 100 px either way; 200 tall in 200: none.
        assert_eq!(view.rect(IMAGE, AREA), (0.0, 0.0, 400.0, 200.0));
        view.pan_by((-1000.0, 0.0), IMAGE, AREA);
        assert_eq!(view.rect(IMAGE, AREA).0, -200.0);
    }

    #[test]
    fn stepping_follows_the_tree_and_stops_at_both_ends() {
        let siblings = [
            entry("img/sub", true),
            entry("img/a.png", false),
            entry("img/notes.md", false),
            entry("img/b.SVG", false),
        ];
        assert_eq!(parent("img/a.png"), "img");
        assert_eq!(parent("a.png"), "");
        assert_eq!(
            step(&siblings, "img/a.png", true).as_deref(),
            Some("img/b.SVG")
        );
        assert_eq!(
            step(&siblings, "img/b.SVG", false).as_deref(),
            Some("img/a.png")
        );
        assert_eq!(step(&siblings, "img/b.SVG", true), None);
        assert_eq!(step(&siblings, "img/a.png", false), None);
    }

    #[test]
    fn an_svg_in_source_mode_is_text() {
        assert!(shows_media("a.png", Some(MdMode::Source)));
        assert!(shows_media("a.svg", None));
        assert!(shows_media("a.svg", Some(MdMode::Preview)));
        assert!(!shows_media("a.svg", Some(MdMode::Source)));
        assert!(!shows_media("a.md", None));
    }

    #[test]
    fn zooming_out_of_a_tiny_fit_never_enlarges() {
        let (image, area) = ((16384.0, 100.0), (1000.0, 1000.0));
        let fit = View::fit_scale(image, area);
        assert!(fit < ZOOM_MIN);
        let mut view = View::default();
        view.zoom_out(image, area);
        assert_eq!(view.scale(image, area), fit);
        let mut view = View::default();
        view.wheel(-1.0, (500.0, 500.0), image, area);
        assert!(view.scale(image, area) <= fit);
    }
}
