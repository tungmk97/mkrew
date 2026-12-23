//! The UI's log file, `<data>/logs/ui.log` (SPEC §8 Logging).

use std::fs::{self, File, OpenOptions};
use std::io;
use std::path::Path;

/// A file above this size moves to `ui.log.1` at the next start.
const CAP: u64 = 1024 * 1024;

/// Opens `<logs>/ui.log` for appending. Several processes (one per machine window) share it.
/// ponytail: rotated at start only; a run that logs for weeks grows one file until then.
pub fn open(logs: &Path) -> io::Result<File> {
    fs::create_dir_all(logs)?;
    let path = logs.join("ui.log");
    if fs::metadata(&path).is_ok_and(|meta| meta.len() > CAP) {
        // Fails while another process holds the old file: this run appends to it.
        let _ = fs::rename(&path, logs.join("ui.log.1"));
    }
    OpenOptions::new().create(true).append(true).open(path)
}

#[cfg(test)]
mod tests {
    use std::io::Write as _;

    use super::*;

    #[test]
    fn appends_across_starts_and_moves_a_full_file_aside() {
        let dir = tempfile::tempdir().unwrap();
        let logs = dir.path().join("logs");
        open(&logs).unwrap().write_all(b"one\n").unwrap();
        open(&logs).unwrap().write_all(b"two\n").unwrap();
        let path = logs.join("ui.log");
        assert_eq!(fs::read_to_string(&path).unwrap(), "one\ntwo\n");

        let full = vec![b'x'; CAP as usize + 1];
        fs::write(&path, &full).unwrap();
        open(&logs).unwrap().write_all(b"new\n").unwrap();
        assert_eq!(fs::read_to_string(&path).unwrap(), "new\n");
        assert_eq!(fs::read(logs.join("ui.log.1")).unwrap(), full);
    }
}
