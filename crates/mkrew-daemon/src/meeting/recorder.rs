//! The sound of a meeting as one WAV file (ADR 0133): both sources mixed, 16 kHz mono 16-bit.

use std::collections::BTreeMap;
use std::fs::{File, OpenOptions};
use std::io::{self, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};

use super::audio::{Block, RATE};
/// The sizes in the header are written again after this many blocks (1 s), so that a crash
/// leaves a file that plays.
const SIZES_EVERY: u32 = 10;
const HEADER: u32 = 44;

/// Written as the meeting goes; dropping it writes what still waits.
// ponytail: writes in the live task, as its SQLite saves do. The devices buffer meanwhile, so a
// slow disk delays words and loses none; give it a thread if a network folder proves too slow.
pub struct Recorder {
    file: File,
    path: PathBuf,
    /// Mixed blocks by meeting time.
    waiting: BTreeMap<i64, Vec<i16>>,
    bytes: u32,
    blocks: u32,
}

impl Recorder {
    /// Creates `folder` and the file `name` in it; never replaces a file.
    pub fn create(folder: &Path, name: &str) -> io::Result<Self> {
        std::fs::create_dir_all(folder)?;
        let path = folder.join(name);
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)?;
        file.write_all(&header())?;
        Ok(Self {
            file,
            path,
            waiting: BTreeMap::new(),
            bytes: 0,
            blocks: 0,
        })
    }

    pub fn path(&self) -> &Path {
        &self.path
    }

    /// The meeting did not start: the file goes.
    pub fn discard(self) {
        let path = self.path.clone();
        drop(self);
        if let Err(e) = std::fs::remove_file(path) {
            tracing::warn!("an unused recording was not removed: {e}");
        }
    }

    /// Mixes `block` in; [`Self::write_until`] writes it once the other source was heard too.
    pub fn add(&mut self, block: &Block) {
        (self.waiting.entry(block.at_ms))
            .and_modify(|mixed| {
                for (sample, other) in mixed.iter_mut().zip(&block.samples) {
                    *sample = sample.saturating_add(*other);
                }
            })
            .or_insert_with(|| block.samples.clone());
    }

    /// Writes the blocks that begin before `until`: both sources have given all of theirs. Time
    /// that neither has (a sleeping computer) is left out of the file.
    pub fn write_until(&mut self, until: i64) -> io::Result<()> {
        while let Some(entry) = self.waiting.first_entry()
            && *entry.key() < until
        {
            let samples = entry.remove();
            let bytes: Vec<u8> = samples.iter().flat_map(|s| s.to_le_bytes()).collect();
            let total = (self.bytes.checked_add(bytes.len() as u32))
                .filter(|total| total.checked_add(HEADER).is_some())
                .ok_or_else(|| io::Error::other("a WAV file holds at most 4 GB"))?;
            // Not where the cursor is: a write that failed may have left it anywhere.
            let end = u64::from(HEADER + self.bytes);
            self.file.seek(SeekFrom::Start(end))?;
            self.file.write_all(&bytes)?;
            self.bytes = total;
            self.blocks += 1;
            if self.blocks.is_multiple_of(SIZES_EVERY) {
                self.write_sizes()?;
            }
        }
        Ok(())
    }

    fn write_sizes(&mut self) -> io::Result<()> {
        self.file.seek(SeekFrom::Start(4))?;
        self.file
            .write_all(&(self.bytes + HEADER - 8).to_le_bytes())?;
        self.file.seek(SeekFrom::Start(u64::from(HEADER) - 4))?;
        self.file.write_all(&self.bytes.to_le_bytes())
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        let done = self.write_until(i64::MAX).and_then(|()| self.write_sizes());
        if let Err(e) = done {
            tracing::warn!("the end of a recording was not written: {e}");
        }
    }
}

/// A PCM header with no sound yet.
fn header() -> Vec<u8> {
    let mut h = Vec::with_capacity(HEADER as usize);
    h.extend(b"RIFF");
    h.extend((HEADER - 8).to_le_bytes());
    h.extend(b"WAVEfmt ");
    h.extend(16u32.to_le_bytes());
    h.extend(1u16.to_le_bytes()); // PCM
    h.extend(1u16.to_le_bytes()); // mono
    h.extend(RATE.to_le_bytes());
    h.extend((RATE * 2).to_le_bytes());
    h.extend(2u16.to_le_bytes());
    h.extend(16u16.to_le_bytes());
    h.extend(b"data");
    h.extend(0u32.to_le_bytes());
    h
}

#[cfg(test)]
mod tests {
    use super::*;

    fn block(at_ms: i64, sample: i16) -> Block {
        Block {
            at_ms,
            samples: vec![sample; 1_600],
        }
    }

    /// The samples, after checking that the sizes in the header match the file.
    fn read(path: &Path) -> Vec<i16> {
        let bytes = std::fs::read(path).unwrap();
        let size = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().unwrap()) as usize;
        assert_eq!(
            (&bytes[..4], &bytes[8..16]),
            (&b"RIFF"[..], &b"WAVEfmt "[..])
        );
        assert_eq!(size(4), bytes.len() - 8);
        assert_eq!(size(40), bytes.len() - 44);
        (bytes[44..].chunks(2))
            .map(|b| i16::from_le_bytes([b[0], b[1]]))
            .collect()
    }

    #[test]
    fn both_sources_are_mixed_in_time_order_without_overflow() {
        let dir = tempfile::tempdir().unwrap();
        // The folder is made on the way.
        let mut recorder = Recorder::create(&dir.path().join("new"), "a.wav").unwrap();
        let path = recorder.path().to_owned();
        recorder.add(&block(0, 100));
        recorder.add(&block(100, 30_000));
        recorder.add(&block(0, 11));
        recorder.add(&block(100, 30_000));
        // One source alone is written too.
        recorder.add(&block(200, -7));
        drop(recorder);
        let samples = read(&path);
        assert_eq!(samples.len(), 4_800);
        assert_eq!(
            (samples[0], samples[1_600], samples[3_200]),
            (111, i16::MAX, -7)
        );
    }

    #[test]
    fn a_crash_leaves_a_file_that_plays() {
        let dir = tempfile::tempdir().unwrap();
        let mut recorder = Recorder::create(dir.path(), "a.wav").unwrap();
        for n in 0..15 {
            recorder.add(&block(n * 100, 1));
        }
        recorder.write_until(1_200).unwrap();
        let bytes = std::fs::read(recorder.path()).unwrap();
        assert_eq!(bytes.len(), 44 + 12 * 3_200, "the last blocks wait");
        let size = u32::from_le_bytes(bytes[40..44].try_into().unwrap());
        assert_eq!(size, 10 * 3_200, "the first second is in the header");
        // The computer slept: that time is left out.
        recorder.add(&block(60_000, 2));
        let path = recorder.path().to_owned();
        drop(recorder);
        assert_eq!(read(&path).len(), 16 * 1_600);
    }

    #[test]
    fn a_file_is_never_replaced() {
        let dir = tempfile::tempdir().unwrap();
        std::fs::write(dir.path().join("a.wav"), "mine").unwrap();
        assert!(Recorder::create(dir.path(), "a.wav").is_err());
        let unused = Recorder::create(dir.path(), "b.wav").unwrap();
        unused.discard();
        assert!(!dir.path().join("b.wav").exists());
    }
}
