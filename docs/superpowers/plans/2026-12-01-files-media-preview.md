# Files Media Preview (part 1) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Preview images and SVGs from the Files tree: a hover card, a floating pane on click with zoom, pan, copy and stepping, a drag strip that drops the file into a tab, and a media pane inside tabs.

**Architecture:** A new daemon request `fs.read_bytes` returns file bytes in 8 MiB base64 chunks (protocol 65).
A pure `mkrew_ui::media` module assembles chunks, checks limits, caches decoded `gpui::RenderImage`s (LRU, 256 MiB) and computes zoom and pan.
The shell draws one media view (`render_media_pane`) inside a tab's pane frame and inside the floating pane; a file leaf shows media when `media::shows_media(path, md)` says so, so the tab layout format does not change.

**Tech Stack:** Rust, gpui-pre 0.3.7 (`img`, `RenderImage`, `canvas`, `svg_renderer`, `ClipboardItem::new_image`), `image` 0.25 (header-only dimensions), tokio (daemon), serde + base64 (protocol).

**Spec:** `docs/superpowers/specs/2026-12-01-files-media-preview-design.md` (read it before any task).

**Worktree:** `.worktrees/media-preview` on branch `feat/media-preview` from `master`.
In a worktree give every omp tool path as `.worktrees/media-preview/...` or absolute, and set `cwd` for bash (AGENTS.md).

## Global Constraints

- Protocol 64 -> 65; ADR `docs/decisions/0122-files-media-preview.md` (re-check that 0122 is still free before creating it).
- `fs.read_bytes` `len` max 8 MiB (`FS_READ_BYTES_MAX = 8 * 1024 * 1024`); above it: `ErrorCode::InvalidRequest`.
- UI limits: a file over 64 MiB, an image over 100 000 000 pixels or with a side over 16 384 px: not decoded.
- Cache budget: 256 MiB of decoded pixels plus file bytes; shown entries are never evicted.
- Zoom 10 %-800 %; steps `[0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0]`; fit never enlarges (fit scale <= 1).
- Kinds: `Image` = `png jpg jpeg webp gif bmp tif tiff ico`; `Svg` = `svg`; the extension match is ASCII case-insensitive.
- Every color, size, radius and duration comes from `crates/mkrew-ui/src/theme.rs`; spacing only 4/8/12/16/24/32 (`space::*`); interactive elements via `shell/widgets.rs` or `.pressable(..)` (mkrew-ui-design rule 11).
- No `unwrap`/`expect` outside tests unless provably infallible (comment why); `tracing` for logs.
- No test touches the network or a real agent.
- Commits: Conventional Commits, explicit paths, `git -c user.email=tungnv975@gmail.com commit`, never push.
- Never use the em dash character in docs or code comments; one sentence per line in long Markdown.
- Verify each task with the narrow `cargo test -p <crate> <filter>`; the full `sh scripts/verify.sh` (omp shell; plain `bash` is WSL) runs only in the last task.
  Low RAM: pass `-j 2`; LNK1102 or os error 1455 are environmental, retry with `-j 1`.

## Review Focus

1. An agent rewrites an image while it is shown: the old image stays until the new one is decoded (no flash of "Loading…"), and zoom and pan stay when the pixel size is unchanged. Test: Task 2 `a_stale_entry_keeps_its_image_until_the_new_one_is_ready`.
2. The connection drops or a worktree is removed during a read: the view shows "Cannot read this file." with Retry, never a stuck "Loading…", and Retry reads again. Test: Task 2 `a_failed_read_is_retried_on_demand`.
3. A tiny image (a 16x16 icon) in fit mode is drawn at 100 %, not blown up. Test: Task 3 `fit_never_enlarges_a_small_image`.
4. An empty or truncated image file shows "Cannot show this image.", not a panic or an endless load. Test: Task 2 `empty_and_truncated_images_are_decode_failures`.
5. The pointer sweeps over many rows: only a row still hovered after the delay is read, and leaving the row stops further chunks. Test: Task 2 `an_abandoned_read_reads_again_when_wanted`.

---

### Task 1: `fs.read_bytes` in the protocol and the daemon, ADR 0122

**Files:**
- Modify: `crates/mkrew-protocol/src/files.rs` (params and result after `FsContent` :473-495; request list test :846-912)
- Modify: `crates/mkrew-protocol/src/message.rs` (`Request` enum :266-273; import list :21; `mod base64_bytes` :2138 becomes `pub(crate)`)
- Modify: `crates/mkrew-protocol/src/lib.rs:16` (`PROTOCOL_VERSION` 64 -> 65)
- Modify: `crates/mkrew-protocol/src/message/tests.rs` (after `log_tail_and_transcript_bytes_are_base64` :1183)
- Modify: `crates/mkrew-daemon/src/files.rs` (`read_bytes` after `read` :334-365; import :7; unit test in `mod tests` :490)
- Modify: `crates/mkrew-daemon/src/server/fs.rs` (handler after `fs_read` :110-135; imports :11-21)
- Modify: `crates/mkrew-daemon/src/server.rs:477` (dispatch arm)
- Create: `crates/mkrew-daemon/tests/daemon/fs_bytes.rs`; Modify: `crates/mkrew-daemon/tests/daemon/main.rs` (imports :13-44, module list :49-67)
- Create: `docs/decisions/0122-files-media-preview.md`
- Modify: `docs/SPEC.md` (§7 `fs.*` rows :624-631, protocol notes after :729)

**Interfaces:**
- Produces: `mkrew_protocol::{FsReadBytesParams { project_id: Ulid, worktree_task_id: Option<Ulid>, path: String, offset: u64, len: u32 }, FsBytes { data: Vec<u8>, size: u64, version: String }, FS_READ_BYTES_MAX: u32, Request::FsReadBytes(FsReadBytesParams)}`; wire method `"fs.read_bytes"`.
- Produces: `mkrew_daemon::files::read_bytes(file: &Path, offset: u64, len: u32) -> Result<FsBytes, ReadError>`.
- Errors: `NotFound` with "no file <path> in project <id>" for a missing file (the UI's `documents::is_missing` recognizes that text), `InvalidRequest` for a bad path or a `len` over the cap.

- [ ] **Step 1: Write the failing protocol tests**

In `crates/mkrew-protocol/src/message/tests.rs`, after `log_tail_and_transcript_bytes_are_base64`:

```rust
#[test]
fn read_bytes_carries_base64_data() {
    let bytes = FsBytes {
        data: b"hi".to_vec(),
        size: 2,
        version: "2-7".into(),
    };
    let value = serde_json::to_value(&bytes).unwrap();
    assert_eq!(value, json!({"data": "aGk=", "size": 2, "version": "2-7"}));
    assert_eq!(serde_json::from_value::<FsBytes>(value).unwrap(), bytes);
    assert_eq!(FS_READ_BYTES_MAX, 8 * 1024 * 1024);
    assert_eq!(crate::PROTOCOL_VERSION, 65);
}
```

In `crates/mkrew-protocol/src/files.rs`, test `every_files_and_git_request_round_trips`, add after the `Request::FsRead(..)` entry (:852-857):

```rust
            Request::FsReadBytes(FsReadBytesParams {
                project_id,
                worktree_task_id: wt,
                path: "img/a.png".into(),
                offset: 8,
                len: 16,
            }),
```

and `"fs.read_bytes",` right after `"fs.read",` in `methods` (:907).

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p mkrew-protocol read_bytes -j 2` and `cargo test -p mkrew-protocol every_files_and_git_request_round_trips -j 2`
Expected: compile errors (`FsBytes`, `FsReadBytesParams`, `Request::FsReadBytes` not found).

- [ ] **Step 3: Add the types**

`crates/mkrew-protocol/src/message.rs:2138`: `mod base64_bytes {` becomes `pub(crate) mod base64_bytes {`.

`crates/mkrew-protocol/src/files.rs`, after `FsContent` (ends :495):

```rust
/// Largest `len` of one `fs.read_bytes` (8 MiB: about 10.7 MiB of base64, under the 16 MiB
/// frame cap).
pub const FS_READ_BYTES_MAX: u32 = 8 * 1024 * 1024;

/// `fs.read_bytes` (ADR 0122): `len` bytes of a project (or task worktree) file from `offset`,
/// for media previews (SPEC §12A). Same path rules as `fs.read`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsReadBytesParams {
    pub project_id: Ulid,
    #[serde(default)]
    pub worktree_task_id: Option<Ulid>,
    pub path: String,
    pub offset: u64,
    /// At most [`FS_READ_BYTES_MAX`]; `0` asks only for `size` and `version`.
    pub len: u32,
}

/// `fs.read_bytes` result.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FsBytes {
    /// The bytes read (fewer than asked at the end of the file), base64 on the wire.
    #[serde(with = "crate::message::base64_bytes")]
    pub data: Vec<u8>,
    /// The file's size in bytes.
    pub size: u64,
    /// The file's size and modification time: another value means the file changed.
    pub version: String,
}
```

`crates/mkrew-protocol/src/message.rs`, in `Request` after the `FsRead` variant (:269-270):

```rust
    /// Returns [`FsBytes`] (ADR 0122).
    #[serde(rename = "fs.read_bytes")]
    FsReadBytes(FsReadBytesParams),
```

Add `FsReadBytesParams` to the `use crate::files::{...}` list at :21.
`crates/mkrew-protocol/src/lib.rs:16`: `pub const PROTOCOL_VERSION: u32 = 65;`.

- [ ] **Step 4: Run the protocol tests**

Run: `cargo test -p mkrew-protocol -j 2`
Expected: PASS; a test that pins the old version (grep `64` in `crates/mkrew-protocol/src`) is moved to 65.

- [ ] **Step 5: Write the failing daemon unit test**

In `crates/mkrew-daemon/src/files.rs` `mod tests` (:490), using its `write(root, name, bytes)` helper:

```rust
    #[test]
    fn read_bytes_slices_the_file_and_versions_it() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path();
        write(root, "a.bin", b"0123456789");
        let file = root.join("a.bin");

        let head = read_bytes(&file, 0, 4).unwrap();
        assert_eq!((head.data.as_slice(), head.size), (&b"0123"[..], 10));
        let tail = read_bytes(&file, 8, 4).unwrap();
        assert_eq!(tail.data, b"89");
        let end = read_bytes(&file, 10, 4).unwrap();
        assert!(end.data.is_empty());
        let stat = read_bytes(&file, 0, 0).unwrap();
        assert!(stat.data.is_empty());
        assert_eq!(stat.version, head.version);

        write(root, "a.bin", b"0123456789ab");
        assert_ne!(read_bytes(&file, 0, 0).unwrap().version, head.version);
        assert!(matches!(
            read_bytes(&root.join("gone.bin"), 0, 4),
            Err(ReadError::NotFound)
        ));
    }
```

- [ ] **Step 6: Run it to see it fail**

Run: `cargo test -p mkrew-daemon --lib read_bytes_slices -j 2`
Expected: compile error, `read_bytes` not found.

- [ ] **Step 7: Implement `read_bytes`**

`crates/mkrew-daemon/src/files.rs`: the import at :7 becomes `use std::io::{self, Read as _, Seek as _, SeekFrom};`; add `FsBytes` to the file's `mkrew_protocol` import; after `read` (:365):

```rust
/// `fs.read_bytes` of `file` (ADR 0122): `len` bytes from `offset` (fewer at the end, none
/// past it), its size and a version that changes with its size or modification time.
pub fn read_bytes(file: &Path, offset: u64, len: u32) -> Result<FsBytes, ReadError> {
    let meta = existing_file(file)?;
    let size = meta.len();
    let modified = meta
        .modified()
        .ok()
        .and_then(|time| time.duration_since(std::time::UNIX_EPOCH).ok())
        .map_or(0, |since| since.as_nanos());
    let mut data = Vec::new();
    if offset < size && len > 0 {
        let mut opened = std::fs::File::open(file)?;
        opened.seek(SeekFrom::Start(offset))?;
        opened.take(u64::from(len)).read_to_end(&mut data)?;
    }
    Ok(FsBytes {
        data,
        size,
        version: format!("{size}-{modified}"),
    })
}
```

- [ ] **Step 8: Run the unit test**

Run: `cargo test -p mkrew-daemon --lib read_bytes_slices -j 2`
Expected: PASS.

- [ ] **Step 9: Write the failing end-to-end tests**

Create `crates/mkrew-daemon/tests/daemon/fs_bytes.rs`, following `fs_ai.rs:5-73` (`Env::new`, `env.repo()`, `git(..)`, `env.start()`, `client.add_project`, `error_code`):

```rust
//! `fs.read_bytes` (ADR 0122): chunks of a project file, its path checks and the cap.

use super::*;

fn bytes(project_id: Ulid, task: Option<Ulid>, path: &str, offset: u64, len: u32) -> Request {
    Request::FsReadBytes(FsReadBytesParams {
        project_id,
        worktree_task_id: task,
        path: path.into(),
        offset,
        len,
    })
}

#[test]
fn a_file_reads_back_in_chunks_and_bad_reads_are_refused() {
    let env = Env::new();
    let repo = env.repo();
    git(&repo, &["init", "-q", "-b", "main"]);
    let image: Vec<u8> = (0..=255u8).cycle().take(3 * 1000 + 7).collect();
    std::fs::create_dir(repo.join("img")).unwrap();
    std::fs::write(repo.join("img/a.png"), &image).unwrap();
    let (_daemon, mut client) = env.start();
    let id = client.add_project(&repo).id;

    let mut got = Vec::new();
    let mut version = None;
    loop {
        let chunk: FsBytes = client
            .call(bytes(id, None, "img/a.png", got.len() as u64, 1000))
            .into_result()
            .unwrap();
        assert_eq!(version.get_or_insert(chunk.version.clone()), &chunk.version);
        assert_eq!(chunk.size, image.len() as u64);
        if chunk.data.is_empty() {
            break;
        }
        got.extend(chunk.data);
    }
    assert_eq!(got, image);

    let over = bytes(id, None, "img/a.png", 0, FS_READ_BYTES_MAX + 1);
    assert_eq!(error_code(client.call(over)), ErrorCode::InvalidRequest);
    assert_eq!(error_code(client.call(bytes(id, None, "../x", 0, 8))), ErrorCode::InvalidRequest);
    assert_eq!(error_code(client.call(bytes(id, None, ".git/HEAD", 0, 8))), ErrorCode::InvalidRequest);
    assert_eq!(error_code(client.call(bytes(id, None, "img/gone.png", 0, 8))), ErrorCode::NotFound);
}
```

Add a second test, `a_worktree_file_and_an_absolute_note_read_too`:
- Worktree: copy the setup of `worktrees.rs:196-233` (a task with `worktree: true`, run it, `wait_task(.., |t| t.worktree_path.is_some())`), write `made.png` (8 bytes) into the worktree path, and assert `bytes(project.id, Some(task.id), "made.png", 0, 8)` returns those 8 bytes.
- Notes: copy `notes.rs:175-201` (`env.set_notes_folder(..)` before `env.start()`, `new_note(id)`), and assert `bytes(id, None, &made.path, 0, 0)` returns the note's size on disk.

Add `mod fs_bytes;` to the module list in `tests/daemon/main.rs` (:49-67) and `FsBytes, FsReadBytesParams, FS_READ_BYTES_MAX` to its `mkrew_protocol` import.

- [ ] **Step 10: Run them to see them fail**

Run: `cargo test -p mkrew-daemon --test daemon fs_bytes -j 2`
Expected: compile error in `server.rs` (the `Request` match is not exhaustive).

- [ ] **Step 11: Add the handler**

`crates/mkrew-daemon/src/server/fs.rs`, after `fs_read` (:135); add `FsReadBytesParams, FS_READ_BYTES_MAX` to the imports at :11-21:

```rust
    /// `fs.read_bytes` (ADR 0122): the same path checks as `fs.read`; `len` is capped.
    pub(super) async fn fs_read_bytes(&self, params: FsReadBytesParams) -> Outcome {
        if params.len > FS_READ_BYTES_MAX {
            return Outcome::error(
                ErrorCode::InvalidRequest,
                format!("fs.read_bytes: len {} is over {FS_READ_BYTES_MAX}", params.len),
            );
        }
        let (path, file, target) = match self
            .file_target(params.project_id, params.worktree_task_id, &params.path)
            .await
        {
            Ok(found) => found,
            Err(outcome) => return outcome,
        };
        let (offset, len) = (params.offset, params.len);
        let read =
            tokio::task::spawn_blocking(move || files::read_bytes(&file, offset, len)).await;
        match read {
            Ok(Ok(bytes)) => ok(&bytes),
            Ok(Err(e)) => read_error(target.project.id, &path, e),
            Err(e) => Outcome::error(ErrorCode::Internal, format!("fs.read_bytes failed: {e}")),
        }
    }
```

`crates/mkrew-daemon/src/server.rs`, after :477:

```rust
            Request::FsReadBytes(params) => (self.fs_read_bytes(params).await, After::Continue),
```

- [ ] **Step 12: Run the daemon tests**

Run: `cargo test -p mkrew-daemon --test daemon fs_bytes -j 2`, then `cargo test -p mkrew-daemon --lib files -j 2`
Expected: PASS.

- [ ] **Step 13: ADR and SPEC §7**

Create `docs/decisions/0122-files-media-preview.md` in the format of `0121-omp-view-switch.md`: title `# 0122 - Media preview in Files`, `- Date: 2026-12-01`, `- Status: accepted (SPEC §7, §12A, §13, §14)`, `- Protocol: 65 (fs.read_bytes). Migration: none.`, then Context, Decision, Consequences, one sentence per line.
Decision bullets:
- **Bytes through the daemon.** `fs.read_bytes {project_id, worktree_task_id, path, offset, len}` returns `{data (base64), size, version}`; `len` is at most 8 MiB, else `invalid_request`; `version` is the size and modification time.
- **UI cache.** The UI decodes media itself into `RenderImage`s (gpui's asset cache never frees `Image` assets), keeps them LRU within 256 MiB (decoded pixels plus file bytes) and frees evicted ones with `drop_image`; shown entries stay.
- **Limits.** Over 64 MiB, 100 megapixels or a 16 384 px side: not decoded.
- **One viewer.** A file leaf shows media when its extension is an image, or an SVG whose leaf mode (`md`) is not `source`; the layout format is unchanged.
- **Floating pane.** It is drawn over the workspace with the scrim but is not a modal (`modal_open()` would refuse the drops of its drag strip); it hides while its strip is dragged and closes when the file lands.
- **SVG sharpness.** gpui rasterizes an SVG once at 2x; a zoom above that renders it again at the shown scale.
- **Pan surface.** The media view's press-and-drag pan has no hover look (mkrew-ui-design rule 11 exemption, like resize grips).
Consequences end with the rejected alternatives: a binary frame kind (more plumbing for a 33 % saving), reading this computer's disk directly (breaks machine windows, skips the daemon's path checks), a `Leaf::Media` variant (layout format change).

`docs/SPEC.md` §7: after the `fs.read` row (:625) add a row in the table's format: `fs.read_bytes` with `{project_id, worktree_task_id?, path, offset, len}` and result `{data (base64), size, version}`: "up to 8 MiB of a file for media previews (ADR 0122)".
After "Protocol 62 (ADR 0111)" (:729) add the line `- Protocol 65 (ADR 0122): request fs.read_bytes.` in the same style.

- [ ] **Step 14: Commit**

```bash
git add crates/mkrew-protocol crates/mkrew-daemon docs/decisions/0122-files-media-preview.md docs/SPEC.md
git -c user.email=tungnv975@gmail.com commit -m "feat(daemon): fs.read_bytes for media previews (protocol 65, ADR 0122)"
```

---

### Task 2: `mkrew_ui::media` kinds, chunk assembly, limits and cache

**Files:**
- Create: `crates/mkrew-ui/src/media.rs`
- Modify: `crates/mkrew-ui/src/lib.rs` (add `pub mod media;` between `pub mod markdown;` :71 and `pub mod menu;` :72)
- Modify: `crates/mkrew-ui/Cargo.toml:35` (`image` features)

**Interfaces:**
- Consumes: `mkrew_protocol::{FsBytes, FS_READ_BYTES_MAX}` (Task 1); `crate::documents::is_missing(&str) -> bool` (documents.rs:765); `crate::split::FileKey` (split.rs:33).
- Produces (all `pub` in `mkrew_ui::media`):
  - `enum Kind { Image, Svg }`, `Kind::of(path: &str) -> Option<Kind>`
  - consts `MAX_FILE_BYTES: u64`, `MAX_PIXELS: u64`, `MAX_SIDE: u32`, `CACHE_BUDGET: u64`, `MAX_TRIES: u8`
  - `enum Failure { Read(String), Removed, TooLarge(u64), TooManyPixels { width: u32, height: u32 }, Decode(String) }`, `Failure::of_error(String) -> Failure`
  - `struct Read` (Default), `Read::FIRST: (u64, u32)`, `Read::chunk(&mut self, FsBytes) -> Step`; `enum Step { Next { offset: u64, len: u32 }, Done { bytes: Vec<u8>, version: String }, Failed(Failure) }`
  - `format(bytes: &[u8], kind: Kind) -> Result<gpui::ImageFormat, Failure>`, `check_size(bytes: &[u8], kind: Kind) -> Result<Option<(u32, u32)>, Failure>`
  - `type Key = (Ulid, FileKey)`; `struct Ready<T> { image: T, bytes: Arc<[u8]>, format: gpui::ImageFormat, version: String, width: u32, height: u32, cost: u64 }`; `enum State<T> { Loading, Ready(Ready<T>), Failed(Failure) }`; `enum Want { Nothing, Read, Check }`
  - `struct Cache<T>`: `new(budget)`, `state(&Key) -> Option<&State<T>>`, `want(&Key) -> Want`, `checked(&Key, version: &str) -> Want`, `ready(Key, Ready<T>, keep: &[Key]) -> Vec<T>`, `failed(Key, Failure) -> Option<T>`, `abandon(&Key)`, `retry(&Key)`, `mark_stale(project_id: Ulid, task: Option<Ulid>)`, `retain(impl Fn(&Key) -> bool) -> Vec<T>`

- [ ] **Step 1: Declare the `image` features**

`crates/mkrew-ui/Cargo.toml:35`, widen the comment and the features:

```toml
# Clipboard bitmaps (Windows CF_DIB → BMP) re-encoded as PNG for `attachment.save` (ADR 0026),
# and media preview headers (ADR 0122); every feature is already in the tree via gpui.
image = { version = "0.25", default-features = false, features = ["png", "bmp", "jpeg", "webp", "gif", "tiff", "ico", "pnm"] }
```

- [ ] **Step 2: Write the failing tests**

Create `crates/mkrew-ui/src/media.rs` with only this test module (the code comes in Step 4):

```rust
#[cfg(test)]
mod tests {
    use super::*;

    fn key(path: &str) -> Key {
        (Ulid::nil(), FileKey::new(path, None))
    }

    fn chunk(data: &[u8], size: u64, version: &str) -> FsBytes {
        FsBytes { data: data.to_vec(), size, version: version.into() }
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
        assert_eq!(read.chunk(chunk(b"abc", 5, "v1")), Step::Next { offset: 3, len: 2 });
        assert_eq!(
            read.chunk(chunk(b"de", 5, "v1")),
            Step::Done { bytes: b"abcde".to_vec(), version: "v1".into() }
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
        let again = Step::Next { offset: 0, len: FS_READ_BYTES_MAX };
        assert!(matches!(read.chunk(chunk(b"a", 3, "v1")), Step::Next { .. }));
        assert_eq!(read.chunk(chunk(b"b", 3, "v2")), again);
        assert!(matches!(read.chunk(chunk(b"a", 3, "v2")), Step::Next { .. }));
        assert_eq!(read.chunk(chunk(b"b", 3, "v3")), again);
        assert!(matches!(read.chunk(chunk(b"a", 3, "v3")), Step::Next { .. }));
        assert!(matches!(read.chunk(chunk(b"b", 3, "v4")), Step::Failed(Failure::Read(_))));
    }

    #[test]
    fn a_missing_file_is_removed() {
        assert_eq!(
            Failure::of_error(format!("no file a.png in project {}", Ulid::nil())),
            Failure::Removed
        );
        assert!(matches!(Failure::of_error("connection lost".into()), Failure::Read(_)));
    }

    #[test]
    fn sizes_are_read_from_the_header_and_limited() {
        assert_eq!(check_size(&png(3, 2), Kind::Image), Ok(Some((3, 2))));
        assert_eq!(format(&png(3, 2), Kind::Image), Ok(ImageFormat::Png));
        assert_eq!(check_size(b"<svg/>", Kind::Svg), Ok(None));
        assert_eq!(
            check_size(&png(MAX_SIDE + 1, 1), Kind::Image),
            Err(Failure::TooManyPixels { width: MAX_SIDE + 1, height: 1 })
        );
    }

    #[test]
    fn empty_and_truncated_images_are_decode_failures() {
        assert!(matches!(check_size(b"", Kind::Image), Err(Failure::Decode(_))));
        assert!(matches!(format(b"", Kind::Image), Err(Failure::Decode(_))));
        let cut = &png(3, 2)[..12];
        assert!(matches!(check_size(cut, Kind::Image), Err(Failure::Decode(_))));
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
        assert_eq!(cache.ready(c.clone(), ready(3, 4, "v"), &[b.clone()]), vec![1]);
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
}
```

- [ ] **Step 3: Run them to see them fail**

Run: `cargo test -p mkrew-ui --lib media:: -j 2`
Expected: compile errors (nothing is defined yet).

- [ ] **Step 4: Implement the module**

Above the test module in `crates/mkrew-ui/src/media.rs`:

```rust
//! Media previews of the Files view (SPEC §12A, ADR 0122): which files are media, a file read
//! in chunks over `fs.read_bytes`, the cache of decoded images, and (`View`) the zoom and pan
//! of a media view. Pure: the shell owns the gpui images (`T`) and frees the ones handed back.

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
        if is(&["png", "jpg", "jpeg", "webp", "gif", "bmp", "tif", "tiff", "ico"]) {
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
        if self.version.as_ref().is_some_and(|version| *version != got.version) {
            self.tries += 1;
            if self.tries >= MAX_TRIES {
                return Step::Failed(Failure::Read(
                    "The file kept changing while it was read.".into(),
                ));
            }
            *self = Read { tries: self.tries, ..Read::default() };
            return Step::Next { offset: 0, len: FS_READ_BYTES_MAX };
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
    let sniffed =
        image::guess_format(bytes).map_err(|error| Failure::Decode(error.to_string()))?;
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
    if width > MAX_SIDE || height > MAX_SIDE || u64::from(width) * u64::from(height) > MAX_PIXELS
    {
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
        Cache { slots: HashMap::new(), used: 0, clock: 0, budget }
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
            let slot = Slot { state: State::Loading, stamp, stale: false, busy: true };
            self.slots.insert(key.clone(), slot);
            return Want::Read;
        };
        slot.stamp = stamp;
        if slot.busy || !slot.stale || !matches!(slot.state, State::Ready(_)) {
            return Want::Nothing;
        }
        slot.busy = true;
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
            _ => Want::Read,
        }
    }

    /// Stores a decoded file; returns the images to free: its previous one and the least
    /// recently wanted ones over the budget, never one in `keep` (shown now).
    pub fn ready(&mut self, key: Key, ready: Ready<T>, keep: &[Key]) -> Vec<T> {
        self.clock += 1;
        self.used += ready.cost;
        let mut freed = Vec::new();
        let slot = Slot { state: State::Ready(ready), stamp: self.clock, stale: false, busy: false };
        if let Some(Slot { state: State::Ready(old), .. }) = self.slots.insert(key.clone(), slot) {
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
            if let Some(Slot { state: State::Ready(old), .. }) = self.slots.remove(&victim) {
                self.used -= old.cost;
                freed.push(old.image);
            }
        }
        freed
    }

    /// A read failed: returns the image it replaces, to free.
    pub fn failed(&mut self, key: Key, failure: Failure) -> Option<T> {
        self.clock += 1;
        let slot = Slot { state: State::Failed(failure), stamp: self.clock, stale: false, busy: false };
        match self.slots.insert(key, slot) {
            Some(Slot { state: State::Ready(old), .. }) => {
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
            !matches!(slot.state, State::Failed(_))
        });
    }

    /// Keeps the files `keep` says; returns the images of the others, to free.
    pub fn retain(&mut self, keep: impl Fn(&Key) -> bool) -> Vec<T> {
        let gone: Vec<Key> = self.slots.keys().filter(|k| !keep(k)).cloned().collect();
        let mut freed = Vec::new();
        for key in gone {
            if let Some(Slot { state: State::Ready(old), .. }) = self.slots.remove(&key) {
                self.used -= old.cost;
                freed.push(old.image);
            }
        }
        freed
    }
}
```

`FileKey` (split.rs:33) is already a `HashMap` key elsewhere, so it derives `Hash`, `Eq` and `Clone`.
Add `pub mod media;` to `crates/mkrew-ui/src/lib.rs` between `pub mod markdown;` and `pub mod menu;`; if the crate doc at the top of `lib.rs` lists modules, add one line for it.

- [ ] **Step 5: Run the tests**

Run: `cargo test -p mkrew-ui --lib media:: -j 2`
Expected: all 12 tests PASS.

- [ ] **Step 6: Commit**

```bash
git add crates/mkrew-ui/src/media.rs crates/mkrew-ui/src/lib.rs crates/mkrew-ui/Cargo.toml
git -c user.email=tungnv975@gmail.com commit -m "feat(ui): media kinds, chunked reads and the decoded-image cache"
```

---

### Task 3: zoom and pan model, folder stepping, `shows_media`

**Files:**
- Modify: `crates/mkrew-ui/src/media.rs`
- Modify: `crates/mkrew-ui/src/files_view.rs` (new `siblings` after `root` :113-115)

**Interfaces:**
- Consumes: `mkrew_protocol::FsEntry`; `mkrew_core::settings::MdMode` (`Preview`, `Split`, `Source`; settings.rs:394).
- Produces (`pub` in `mkrew_ui::media`):
  - `ZOOM_STEPS: [f32; 14]`, `ZOOM_MIN: f32 = 0.1`, `ZOOM_MAX: f32 = 8.0`, `WHEEL_STEP: f32 = 1.1`
  - `struct View` (`Default`, `Copy`): `View::fit_scale(image, area) -> f32`, `scale(image: (f32, f32), area: (f32, f32)) -> f32`, `is_fit() -> bool`, `zoom_in(image, area)`, `zoom_out(image, area)`, `toggle_fit()`, `wheel(lines: f32, at: (f32, f32), image, area)`, `pan_by(delta: (f32, f32), image, area)`, `rect(image, area) -> (f32, f32, f32, f32)`
  - `parent(path: &str) -> &str`, `step(siblings: &[FsEntry], current: &str, forward: bool) -> Option<String>`
  - `shows_media(path: &str, md: Option<MdMode>) -> bool`
- Produces: `FilesView::siblings(&self, dir: &str) -> Option<&[FsEntry]>` (`""` = the root).

- [ ] **Step 1: Write the failing tests** (append to `mod tests` in `media.rs`)

```rust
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
        assert_eq!(View::default().rect((16.0, 16.0), AREA), (92.0, 92.0, 16.0, 16.0));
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
        assert_eq!(step(&siblings, "img/a.png", true).as_deref(), Some("img/b.SVG"));
        assert_eq!(step(&siblings, "img/b.SVG", false).as_deref(), Some("img/a.png"));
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
```

In the `files_view.rs` tests, add `siblings_are_a_listed_folders_children`: list the root and a folder through `listed("", Ok(..))` and `listed("img", Ok(..))` (copy the setup of an existing `listed` test), then assert that `siblings("img")` returns the folder's entries in order, `siblings("")` the root's, and `siblings("nope")` is `None`.

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p mkrew-ui --lib media:: -j 2` and `cargo test -p mkrew-ui --lib files_view -j 2`
Expected: compile errors.

- [ ] **Step 3: Implement**

`media.rs`: add `FsEntry` to the `mkrew_protocol` import and `use mkrew_core::settings::MdMode;`, then:

```rust
/// Zoom levels the buttons and keys step through.
pub const ZOOM_STEPS: [f32; 14] =
    [0.1, 0.25, 0.33, 0.5, 0.67, 0.75, 1.0, 1.25, 1.5, 2.0, 3.0, 4.0, 6.0, 8.0];
pub const ZOOM_MIN: f32 = 0.1;
pub const ZOOM_MAX: f32 = 8.0;
/// Zoom factor per wheel line.
pub const WHEEL_STEP: f32 = 1.1;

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

    pub fn zoom_out(&mut self, image: (f32, f32), area: (f32, f32)) {
        let now = self.scale(image, area);
        let next = ZOOM_STEPS.iter().rev().copied().find(|step| *step < now * 0.999);
        self.set(next.unwrap_or(ZOOM_MIN), image, area);
    }

    /// Fit <-> 100 %, centred.
    pub fn toggle_fit(&mut self) {
        *self = if self.is_fit() {
            View { zoom: Some(1.0), pan: (0.0, 0.0) }
        } else {
            View::default()
        };
    }

    /// `lines` up (positive) zooms in around `at` (area coordinates): that point of the image
    /// stays under the pointer.
    pub fn wheel(&mut self, lines: f32, at: (f32, f32), image: (f32, f32), area: (f32, f32)) {
        let old = self.scale(image, area);
        let new = (old * WHEEL_STEP.powf(lines)).clamp(ZOOM_MIN, ZOOM_MAX);
        let centre = (area.0 / 2.0, area.1 / 2.0);
        let point = (
            (at.0 - centre.0 - self.pan.0) / old,
            (at.1 - centre.1 - self.pan.1) / old,
        );
        self.zoom = Some(new);
        self.pan = (at.0 - centre.0 - point.0 * new, at.1 - centre.1 - point.1 * new);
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
        ((area.0 - w) / 2.0 + self.pan.0, (area.1 - h) / 2.0 + self.pan.1, w, h)
    }

    fn set(&mut self, zoom: f32, image: (f32, f32), area: (f32, f32)) {
        self.zoom = Some(zoom.clamp(ZOOM_MIN, ZOOM_MAX));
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
    let next = if forward { at.checked_add(1)? } else { at.checked_sub(1)? };
    media.get(next).map(|path| (*path).to_owned())
}

/// A file leaf draws the media view: an image always, an SVG unless its leaf is in source
/// mode ("Edit source", ADR 0122).
pub fn shows_media(path: &str, md: Option<MdMode>) -> bool {
    match Kind::of(path) {
        Some(Kind::Image) => true,
        Some(Kind::Svg) => md != Some(MdMode::Source),
        None => false,
    }
}
```

`files_view.rs`, after `root` (:115):

```rust
    /// The listed children of folder `dir` (`""` = the root), in tree order.
    pub fn siblings(&self, dir: &str) -> Option<&[FsEntry]> {
        match self.dirs.get(dir)? {
            Listing::Loaded(entries) => Some(entries),
            Listing::Loading | Listing::Failed(_) => None,
        }
    }
```

- [ ] **Step 4: Run the tests**

Run: `cargo test -p mkrew-ui --lib media:: -j 2` and `cargo test -p mkrew-ui --lib files_view -j 2`
Expected: PASS.

- [ ] **Step 5: Commit**

```bash
git add crates/mkrew-ui/src/media.rs crates/mkrew-ui/src/files_view.rs
git -c user.email=tungnv975@gmail.com commit -m "feat(ui): media zoom and pan model and folder stepping"
```

---

### Task 4: load media in the shell and draw it in a tab's pane

**Files:**
- Create: `crates/mkrew-ui/src/shell/media_load.rs` (reading and decoding)
- Create: `crates/mkrew-ui/src/shell/media_pane.rs` (`MediaSlot`, `MediaPane`, `render_media_pane`)
- Modify: `crates/mkrew-ui/src/shell.rs` (`mod media_load;` and `pub(crate) mod media_pane;` in the Files group after `mod files_preview;`)
- Modify: `crates/mkrew-ui/src/main.rs` (Shell fields after `doc_views` :814)
- Modify: `crates/mkrew-ui/src/shell/connection.rs` (init next to `doc_views: HashMap::new()` :435; the reconnect `doc_views.retain` :958)
- Modify: `crates/mkrew-ui/src/shell/focus.rs` (`sync_documents` :270-294; `focus_pane` :425-432)
- Modify: `crates/mkrew-ui/src/shell/files.rs` (`files_event` :279-311)
- Modify: `crates/mkrew-ui/src/shell/hosts.rs` (`focused_doc` :291-297, `focused_file` :309-311)
- Modify: `crates/mkrew-ui/src/shell/places.rs` (`open_document` :24-41, `focus_file_pane` :158-167)
- Modify: `crates/mkrew-ui/src/shell/pane_render.rs` (content match :674, key context :698-701)
- Modify: `crates/mkrew-ui/src/shell/file_pane.rs` (move the breadcrumb column out, :90-189)
- Modify: `crates/mkrew-ui/src/shell/navigation.rs:355` (palette `file_pane`)
- Modify: `crates/mkrew-ui/src/keymap.rs` (`MEDIA_CONTEXT` next to `EDITOR_CONTEXT`, :265-295)
- Modify: `crates/mkrew-ui/src/theme.rs` (checker tokens)

**Interfaces:**
- Consumes: Tasks 1-3.
- Produces:
  - `pub(crate) struct MediaSlot { pub(crate) project_id: Ulid, pub(crate) file: FileKey, pub(crate) floating: bool }` (`Debug, Clone, PartialEq, Eq, Hash`), `MediaSlot::key(&self) -> media::Key`
  - `pub(crate) struct MediaPane { focus: FocusHandle, view: media::View, area: Rc<Cell<Bounds<Pixels>>>, panning: Option<Point<Pixels>>, size: Option<(u32, u32)>, svg: Option<(f32, Arc<RenderImage>)>, svg_pending: bool, stale_svg: bool }` (all `pub(crate)`), `MediaPane::new(cx: &App)`, `MediaPane::area_size(&self) -> (f32, f32)`
  - Shell fields `media: media::Cache<Arc<RenderImage>>`, `media_panes: HashMap<MediaSlot, MediaPane>`
  - `Shell::want_media(&mut self, project_id: Ulid, file: &FileKey, window, cx)`, `Shell::retry_media(&mut self, project_id: Ulid, file: &FileKey, window, cx)`, `Shell::media_shown(&self) -> Vec<media::Key>`, `Shell::free_images(&mut self, impl IntoIterator<Item = Arc<RenderImage>>, window, cx)`, `Shell::drop_media_pane(&mut self, slot: &MediaSlot, window, cx)`
  - `Shell::leaf_md(&self, project_id: Ulid, file: &FileKey) -> Option<MdMode>`, `Shell::is_media_leaf(&self, project_id: Ulid, file: &FileKey) -> bool`, `Shell::focused_media(&self, window: &Window) -> Option<MediaSlot>`, `Shell::close_media(&mut self, slot: &MediaSlot, window, cx)`
  - `Shell::render_media_pane(&self, project_id: Ulid, file: &FileKey, floating: bool, window: &Window, theme: &Theme, cx: &mut Context<'_, Self>) -> gpui::AnyElement`
  - `Shell::file_title(&self, project_id: Ulid, path: &FileKey, theme: &Theme) -> gpui::Div` (the breadcrumb column moved out of `render_file_pane`)
  - `pub(crate) fn failure_sentence(failure: &media::Failure) -> String` (Task 8's hover card uses it)
  - `keymap::MEDIA_CONTEXT: &str = "Media"`; theme fields `media_checker_a: u32`, `media_checker_b: u32`; const `theme::MEDIA_CHECKER: f32 = 8.0`

- [ ] **Step 1: Write the failing theme test**

In the `theme.rs` tests, next to `the_scrim_is_black_in_dark_and_a_milky_page_veil_in_light` (:3601):

```rust
    #[test]
    fn the_media_checkerboard_is_two_close_shades_in_both_themes() {
        for theme in [Theme::dark(), Theme::light()] {
            assert_ne!(theme.media_checker_a, theme.media_checker_b);
            let red = |c: u32| ((c >> 16) & 0xFF) as i32;
            assert!((red(theme.media_checker_a) - red(theme.media_checker_b)).abs() <= 24);
        }
    }
```

- [ ] **Step 2: Run it to see it fail**

Run: `cargo test -p mkrew-ui --lib the_media_checkerboard -j 2`
Expected: compile error.

- [ ] **Step 3: Theme tokens and the key context**

`theme.rs`, fields on `Theme` next to `scrim` (:1121):

```rust
    /// The two squares behind a transparent media image (SPEC §12A, ADR 0122).
    pub media_checker_a: u32,
    pub media_checker_b: u32,
```

Values: `dark()` (:1335) `media_checker_a: 0x1E1E22, media_checker_b: 0x2A2A30,`; `light()` (:1445) `media_checker_a: 0xFFFFFF, media_checker_b: 0xEDEDEA,`.
If `shared()` lists every field, add both there like `scrim: 0`; `from_palette` (:1985) starts from `dark()` or `light()`, so the other built-in themes inherit them.
Constant near the pane constants (:302-310):

```rust
/// Side of one square of the media checkerboard.
pub const MEDIA_CHECKER: f32 = 8.0;
```

`keymap.rs`, after `EDITOR_CONTEXT` (:270):

```rust
/// Key context of a media view (an image or SVG pane, or the floating preview, ADR 0122).
pub const MEDIA_CONTEXT: &str = "Media";
```

Run: `cargo test -p mkrew-ui --lib theme -j 2`. Expected: PASS.

- [ ] **Step 4: Shell state and loading (`media_load.rs`)**

`main.rs`, after `doc_views` (:814):

```rust
    /// Decoded media files of every workspace (SPEC §12A, ADR 0122).
    pub(crate) media: mkrew_ui::media::Cache<Arc<gpui::RenderImage>>,
    /// The zoom, pan and focus of each media view (a tab's pane, or the floating one).
    pub(crate) media_panes: HashMap<shell::media_pane::MediaSlot, shell::media_pane::MediaPane>,
```

`connection.rs:435`: add `media: mkrew_ui::media::Cache::new(mkrew_ui::media::CACHE_BUDGET),` and `media_panes: HashMap::new(),`.
At `connection.rs:958` (the reconnect `doc_views.retain`), drop the media of unknown workspaces the same way, freeing their images:

```rust
        for image in self.media.retain(|(id, _)| known(id)) {
            cx.drop_image(image, None);
        }
        self.media_panes.retain(|slot, _| known(&slot.project_id));
```

(use the closure name that line uses for `known`.)

Create `crates/mkrew-ui/src/shell/media_load.rs`:

```rust
//! Reading media files over `fs.read_bytes` and decoding them off the UI thread (SPEC §12A,
//! ADR 0122). A read goes on only while someone shows the file.

use crate::*;
use gpui::RenderImage;
use mkrew_protocol::{FsBytes, FsReadBytesParams};
use mkrew_ui::media::{self, Failure, Kind, Read, Ready, Step, Want};

impl Shell {
    /// `file` is shown or about to be: read it when missing, check it when its folder changed.
    pub(crate) fn want_media(
        &mut self,
        project_id: Ulid,
        file: &FileKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = (project_id, file.clone());
        match self.media.want(&key) {
            Want::Nothing => {}
            Want::Read => self.read_media(key, Read::default(), Read::FIRST, window, cx),
            Want::Check => self.check_media(key, window, cx),
        }
    }

    /// The Retry button of a view whose read failed.
    pub(crate) fn retry_media(
        &mut self,
        project_id: Ulid,
        file: &FileKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.media.retry(&(project_id, file.clone()));
        self.want_media(project_id, file, window, cx);
        cx.notify();
    }

    /// The media drawn now: the media leaves of the visible tabs (Tasks 6 and 8 add the
    /// floating preview and the hovered tree row).
    pub(crate) fn media_shown(&self) -> Vec<media::Key> {
        (self.visible_files().into_iter())
            .filter(|(_, file, md)| media::shows_media(&file.path, *md))
            .map(|(project, file, _)| (project, file))
            .collect()
    }

    pub(crate) fn free_images(
        &mut self,
        images: impl IntoIterator<Item = Arc<RenderImage>>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        for image in images {
            cx.drop_image(image, Some(window));
        }
    }

    fn bytes_params(key: &media::Key, (offset, len): (u64, u32)) -> FsReadBytesParams {
        FsReadBytesParams {
            project_id: key.0,
            worktree_task_id: key.1.task,
            path: key.1.path.clone(),
            offset,
            len,
        }
    }

    fn read_media(
        &mut self,
        key: media::Key,
        mut read: Read,
        at: (u64, u32),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return self.media_failed(key, Failure::Read("Not connected.".into()), window, cx);
        };
        let call =
            connection.call::<FsBytes>(Request::FsReadBytes(Self::bytes_params(&key, at)));
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let step = match got {
                    Ok(got) => read.chunk(got),
                    Err(error) => Step::Failed(Failure::of_error(error)),
                };
                match step {
                    Step::Next { offset, len } if shell.media_shown().contains(&key) => {
                        shell.read_media(key, read, (offset, len), window, cx);
                    }
                    // Nobody shows it any more: the next want reads it from the start.
                    Step::Next { .. } => shell.media.abandon(&key),
                    Step::Done { bytes, version } => {
                        shell.decode_media(key, bytes, version, window, cx);
                    }
                    Step::Failed(failure) => shell.media_failed(key, failure, window, cx),
                }
            });
        })
        .detach();
    }

    /// Only the version (`len` 0): an unchanged file keeps its image.
    fn check_media(&mut self, key: media::Key, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return self.media.abandon(&key);
        };
        let call =
            connection.call::<FsBytes>(Request::FsReadBytes(Self::bytes_params(&key, (0, 0))));
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| match got {
                Ok(got) => {
                    if shell.media.checked(&key, &got.version) == Want::Read {
                        shell.read_media(key, Read::default(), Read::FIRST, window, cx);
                    }
                }
                Err(error) => shell.media_failed(key, Failure::of_error(error), window, cx),
            });
        })
        .detach();
    }

    /// Sniffs, checks the size and decodes on the background executor.
    fn decode_media(
        &mut self,
        key: media::Key,
        bytes: Vec<u8>,
        version: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(kind) = Kind::of(&key.1.path) else {
            return;
        };
        let svg = cx.svg_renderer();
        let task = cx.background_executor().spawn(async move {
            let format = media::format(&bytes, kind)?;
            let size = media::check_size(&bytes, kind)?;
            let bytes: Arc<[u8]> = bytes.into();
            let image = gpui::Image::from_bytes(format, bytes.to_vec())
                .to_image_data(svg)
                .map_err(|error| Failure::Decode(format!("{error:#}")))?;
            Ok::<_, Failure>((format, size, bytes, image))
        });
        cx.spawn_in(window, async move |this, cx| {
            let decoded = task.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| match decoded {
                Ok((format, size, bytes, image)) => {
                    let frame = image.size(0);
                    let side = |pixels: gpui::DevicePixels| u32::try_from(pixels.0).unwrap_or(0);
                    // An SVG has no header size: gpui drew it at twice its own size.
                    let (width, height) = size
                        .unwrap_or_else(|| (side(frame.width) / 2, side(frame.height) / 2));
                    let pixels: u64 = (0..image.frame_count())
                        .map(|i| image.as_bytes(i).map_or(0, |b| b.len() as u64))
                        .sum();
                    let cost = pixels + bytes.len() as u64;
                    let ready = Ready { image, bytes, format, version, width, height, cost };
                    let keep = shell.media_shown();
                    let freed = shell.media.ready(key.clone(), ready, &keep);
                    shell.free_images(freed, window, cx);
                    shell.media_resized(&key, (width, height));
                    cx.notify();
                }
                Err(failure) => shell.media_failed(key, failure, window, cx),
            });
        })
        .detach();
    }

    fn media_failed(
        &mut self,
        key: media::Key,
        failure: Failure,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Failure::Read(error) = &failure {
            tracing::warn!(project_id = %key.0, path = %key.1.path, "fs.read_bytes failed: {error}");
        }
        let freed = self.media.failed(key, failure);
        self.free_images(freed, window, cx);
        cx.notify();
    }

    /// A new decode of `key`: views whose image changed size start at fit (same size: they
    /// keep zoom and pan); a sharper SVG render is redone on the next zoom.
    fn media_resized(&mut self, key: &media::Key, size: (u32, u32)) {
        for (slot, pane) in &mut self.media_panes {
            if slot.project_id == key.0 && slot.file == key.1 {
                if pane.size != Some(size) {
                    pane.view = media::View::default();
                    pane.size = Some(size);
                }
                pane.stale_svg = pane.svg.is_some();
            }
        }
    }
}
```

Match `connection.call`'s exact name and error type to `files.rs:181-193`, and check `RenderImage::size`, `frame_count`, `as_bytes` and `DevicePixels`' field in `gpui-pre-0.3.7/src/assets.rs` (about :45-110).

- [ ] **Step 5: The media view (`media_pane.rs`)**

First move the breadcrumb column out of `render_file_pane` (`file_pane.rs:90-189`: the `flex_1().min_w(px(theme::FILE_NAME_MIN_WIDTH))` column with folders, name and worktree label) into the fn below, and call it from `render_file_pane` in its place. This is a pure move: the file pane draws exactly as before.

```rust
    /// The header's left column: folders, file name, and the worktree's task title.
    pub(crate) fn file_title(&self, project_id: Ulid, path: &FileKey, theme: &Theme) -> gpui::Div {
        // the moved code, unchanged
    }
```

Create `crates/mkrew-ui/src/shell/media_pane.rs`:

```rust
//! The media view (SPEC §12A, ADR 0122): an image or SVG in a tab's pane or in the floating
//! preview, with its header, states, zoom and pan.

use crate::*;
use gpui::{ImageSource, RenderImage, img};
use mkrew_core::settings::MdMode;
use mkrew_ui::media::{self, Failure, State};

/// Which media view: a tab's pane of `file`, or the floating preview.
#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub(crate) struct MediaSlot {
    pub(crate) project_id: Ulid,
    pub(crate) file: FileKey,
    pub(crate) floating: bool,
}

impl MediaSlot {
    pub(crate) fn key(&self) -> media::Key {
        (self.project_id, self.file.clone())
    }
}

/// The gpui state of one media view.
pub(crate) struct MediaPane {
    pub(crate) focus: FocusHandle,
    pub(crate) view: media::View,
    /// The image area as last laid out (fit, zoom and the wheel need its size).
    pub(crate) area: Rc<Cell<Bounds<Pixels>>>,
    /// Where a pan drag was last seen.
    pub(crate) panning: Option<Point<Pixels>>,
    /// The natural size the view state is for.
    pub(crate) size: Option<(u32, u32)>,
    /// An SVG rendered sharper than gpui's 2x, with its scale (Task 5).
    pub(crate) svg: Option<(f32, Arc<RenderImage>)>,
    pub(crate) svg_pending: bool,
    pub(crate) stale_svg: bool,
}

impl MediaPane {
    pub(crate) fn new(cx: &App) -> Self {
        MediaPane {
            focus: cx.focus_handle(),
            view: media::View::default(),
            area: Rc::default(),
            panning: None,
            size: None,
            svg: None,
            svg_pending: false,
            stale_svg: false,
        }
    }

    pub(crate) fn area_size(&self) -> (f32, f32) {
        let area = self.area.get();
        (f32::from(area.size.width), f32::from(area.size.height))
    }
}

/// What a view says instead of its image.
pub(crate) fn failure_sentence(failure: &Failure) -> String {
    match failure {
        Failure::Read(_) => "Cannot read this file.".into(),
        Failure::Removed => "This file was removed.".into(),
        Failure::TooLarge(size) => format!("Too large to preview ({}).", size_label(*size)),
        Failure::TooManyPixels { width, height } => {
            format!("Too large to preview ({width}×{height}).")
        }
        Failure::Decode(_) => "Cannot show this image.".into(),
    }
}

impl Shell {
    /// The leaf mode (`md`) of `file`'s leaf in any tab of the workspace.
    pub(crate) fn leaf_md(&self, project_id: Ulid, file: &FileKey) -> Option<MdMode> {
        let key = PaneKey::File(file.clone());
        (self.tabs.get(&project_id)?.tabs().iter()).find_map(|tab| {
            match tab.layout()?.leaf_of(&key) {
                Some(Leaf::File { md, .. }) => *md,
                _ => None,
            }
        })
    }

    pub(crate) fn is_media_leaf(&self, project_id: Ulid, file: &FileKey) -> bool {
        media::shows_media(&file.path, self.leaf_md(project_id, file))
    }

    /// The media view that has the keyboard: the focused pane when it shows media.
    pub(crate) fn focused_media(&self, window: &Window) -> Option<MediaSlot> {
        let (project, tab_id) = self.tab_scope(window)?;
        match self.tabs.get(&project)?.tab(tab_id)?.focused()? {
            PaneKey::File(file) if self.is_media_leaf(project, file) => Some(MediaSlot {
                project_id: project,
                file: file.clone(),
                floating: false,
            }),
            _ => None,
        }
    }

    /// Forgets a view's state, freeing its sharper SVG render.
    pub(crate) fn drop_media_pane(
        &mut self,
        slot: &MediaSlot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(pane) = self.media_panes.remove(slot) {
            self.free_images(pane.svg.map(|(_, image)| image), window, cx);
        }
    }

    /// The ✕ of a media view: a tab's pane closes like a file pane (Task 6 adds the floating
    /// preview).
    pub(crate) fn close_media(
        &mut self,
        slot: &MediaSlot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !slot.floating {
            self.close_file_pane(slot.project_id, slot.file.clone(), window, cx);
        }
    }

    pub(crate) fn render_media_pane(
        &self,
        project_id: Ulid,
        file: &FileKey,
        floating: bool,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let slot = MediaSlot { project_id, file: file.clone(), floating };
        let pane = self.media_panes.get(&slot);
        let state = self.media.state(&slot.key());
        let ready = match state {
            Some(State::Ready(ready)) => Some(ready),
            _ => None,
        };
        let body = match state {
            None | Some(State::Loading) => message(theme, None, "Loading…".into(), None)
                .flex_1()
                .into_any_element(),
            Some(State::Ready(ready)) => self.media_canvas(&slot, ready, pane, theme, cx),
            Some(State::Failed(failure)) => self.media_failure(&slot, failure, theme, cx),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .overflow_hidden()
            .font_family(theme.ui_font_family.clone())
            .bg(rgb(theme.surface))
            .when_some(pane, |el, pane| el.track_focus(&pane.focus))
            .child(self.media_header(&slot, ready, pane, window, theme, cx))
            .child(body)
            .into_any_element()
    }

    /// Breadcrumb, `w×h · size`, then (Tasks 5-7) zoom and actions, then ✕.
    fn media_header(
        &self,
        slot: &MediaSlot,
        ready: Option<&media::Ready<Arc<RenderImage>>>,
        _pane: Option<&MediaPane>,
        _window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let facts = ready.map(|ready| {
            let size = size_label(ready.bytes.len() as u64);
            format!("{}×{} · {size}", ready.width, ready.height)
        });
        let close = icon_button(SharedString::from(format!("media-close-{}", slot.floating)), Icon::X, theme)
            .tooltip(tooltip(theme, "Close", self.keymap.label(Command::CloseFileTab)))
            .on_click({
                let slot = slot.clone();
                cx.listener(move |shell, _, window, cx| shell.close_media(&slot, window, cx))
            });
        div()
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::S))
            .px(px(space::L))
            .py(px(space::S))
            .child(self.file_title(slot.project_id, &slot.file, theme))
            .children(facts.map(|facts| {
                div()
                    .flex_none()
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_subtle))
                    .child(facts)
            }))
            .child(div().flex().items_center().justify_end().gap(px(space::XS)).child(close))
            .into_any_element()
    }

    fn media_failure(
        &self,
        slot: &MediaSlot,
        failure: &Failure,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let detail = match failure {
            Failure::Read(error) | Failure::Decode(error) => Some(SharedString::from(error.clone())),
            _ => None,
        };
        let shown = message(theme, None, failure_sentence(failure).into(), detail).flex_1();
        let (project_id, file) = (slot.project_id, slot.file.clone());
        let action = match failure {
            Failure::Removed => button("media-removed-close", "Close", theme, true).on_click({
                let slot = slot.clone();
                cx.listener(move |shell, _, window, cx| shell.close_media(&slot, window, cx))
            }),
            Failure::Read(_) => button("media-retry", "Retry", theme, true).on_click(cx.listener(
                move |shell, _, window, cx| shell.retry_media(project_id, &file, window, cx),
            )),
            Failure::TooLarge(_) | Failure::TooManyPixels { .. } | Failure::Decode(_) => button(
                "media-zed",
                icon_text(Icon::ExternalLink, "Open in Zed", button_fg(theme, true)),
                theme,
                true,
            )
            .flex_none()
            .on_click(cx.listener(move |shell, _, _, cx| {
                shell.open_file_in_zed(project_id, &file, cx);
            })),
        };
        shown.child(action).into_any_element()
    }

    /// The image where the view says, over a checkerboard when it may be transparent.
    fn media_canvas(
        &self,
        slot: &MediaSlot,
        ready: &media::Ready<Arc<RenderImage>>,
        pane: Option<&MediaPane>,
        theme: &Theme,
        _cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let image = (pane.and_then(|pane| pane.svg.as_ref()))
            .map_or_else(|| Arc::clone(&ready.image), |(_, image)| Arc::clone(image));
        let natural = (ready.width as f32, ready.height as f32);
        let (area, view) = pane.map_or_else(
            || (Rc::default(), media::View::default()),
            |pane| (Rc::clone(&pane.area), pane.view),
        );
        let size = {
            let bounds = area.get();
            (f32::from(bounds.size.width), f32::from(bounds.size.height))
        };
        let (x, y, w, h) = view.rect(natural, size);
        let checker = !matches!(ready.format, gpui::ImageFormat::Jpeg | gpui::ImageFormat::Bmp);
        let (a, b) = (theme.media_checker_a, theme.media_checker_b);
        let id = SharedString::from(format!("media-{}-{}", slot.floating, slot.file.path));
        div()
            .id(id.clone())
            .relative()
            .flex_1()
            .min_h_0()
            .m(px(space::L))
            .overflow_hidden()
            .child(
                // The area's size for fit, zoom and the wheel; a new size lays out again.
                canvas(
                    move |bounds, window, _| {
                        if area.get() != bounds {
                            area.set(bounds);
                            window.refresh();
                        }
                    },
                    |_, (), _, _| {},
                )
                .absolute()
                .size_full(),
            )
            .when(size.0 > 0.0, |el| {
                el.child(
                    div()
                        .absolute()
                        .left(px(x))
                        .top(px(y))
                        .w(px(w))
                        .h(px(h))
                        .when(checker, |el| el.child(checkerboard(a, b).absolute().size_full()))
                        // `.id` makes an animated GIF play (gpui animates stateful images only).
                        .child(img(ImageSource::Render(image)).id(id).absolute().size_full()),
                )
            })
            .into_any_element()
    }
}

/// Two-colour squares of `MEDIA_CHECKER` px behind the image.
/// ponytail: one quad per dark square of the image rect (thousands on a big zoom); limit the
/// loop to the content mask if it ever shows in a profile.
fn checkerboard(a: u32, b: u32) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            window.paint_quad(gpui::fill(bounds, rgb(a)));
            let side = theme::MEDIA_CHECKER;
            let (w, h) = (f32::from(bounds.size.width), f32::from(bounds.size.height));
            let (cols, rows) = ((w / side).ceil() as usize, (h / side).ceil() as usize);
            for row in 0..rows {
                for col in (row % 2..cols).step_by(2) {
                    let origin =
                        bounds.origin + point(px(col as f32 * side), px(row as f32 * side));
                    let cell = Bounds::new(origin, size(px(side), px(side)));
                    window.paint_quad(gpui::fill(cell.intersect(&bounds), rgb(b)));
                }
            }
        },
    )
}
```

`button`, `icon_button`, `icon_text`, `button_fg`, `message`, `tooltip`, `size_label`, `Icon`, `Command`, `Leaf`, `PaneKey` come through `use crate::*`; fix any import the compiler names.

- [ ] **Step 6: Route media leaves to the media view**

`pane_render.rs:674`, before the `PaneKey::File(path) =>` arm:

```rust
            PaneKey::File(path) if self.is_media_leaf(project_id, path) => {
                self.render_media_pane(project_id, path, false, window, theme, cx)
            }
```

`pane_render.rs:698-701`, the key context knows media:

```rust
            // A file pane's own keys (Ctrl+S, Ctrl+F, ...) or a media view's (zoom, copy).
            .when_some(
                match &key {
                    PaneKey::File(file) if self.is_media_leaf(project_id, file) => {
                        Some(MEDIA_CONTEXT)
                    }
                    PaneKey::File(_) => Some(EDITOR_CONTEXT),
                    _ => None,
                },
                |el, context| el.key_context(context),
            )
```

`focus.rs` `sync_documents` (:286-291): a media leaf gets a view state and a read instead of a doc, and the views of closed leaves go:

```rust
        for (project, file, md) in self.visible_files() {
            if media::shows_media(&file.path, md) {
                let slot = MediaSlot { project_id: project, file: file.clone(), floating: false };
                self.media_panes.entry(slot).or_insert_with(|| MediaPane::new(cx));
                self.want_media(project, &file, window, cx);
                continue;
            }
            self.ensure_doc(project, &file, md, cx);
            if (self.doc_mut(project, &file)).is_some_and(documents::Doc::take_read) {
                self.read_file(project, file, window, cx);
            }
        }
        let tabs = &self.tabs;
        let gone: Vec<MediaSlot> = (self.media_panes.keys())
            .filter(|slot| {
                !slot.floating
                    && !(tabs.get(&slot.project_id))
                        .is_some_and(|tabs| documents::open_files(tabs).contains(&slot.file))
            })
            .cloned()
            .collect();
        for slot in gone {
            self.drop_media_pane(&slot, window, cx);
        }
```

(`documents::open_files(tabs: &Tabs) -> HashSet<FileKey>` is at documents.rs:992.)

`focus.rs` `focus_pane`, before "A file pane keeps the keyboard in its editor." (:425):

```rust
        // A media view keeps the keyboard on its view (zoom, copy).
        if let Some(slot) = self.focused_media(window) {
            match self.media_panes.get(&slot) {
                Some(pane) => window.focus(&pane.focus, cx),
                None => window.focus(&self.focus_handle, cx),
            }
            return;
        }
```

`hosts.rs` `focused_doc` (:291-297): a media leaf is not a doc:

```rust
            PaneKey::File(file) if !self.is_media_leaf(project, file) => {
                Some((project, file.clone()))
            }
```

`hosts.rs` `focused_file` (:309-311) still means "any file pane" (prompt variables, the composer):

```rust
    pub(crate) fn focused_file(&self, window: &Window) -> Option<FileKey> {
        let (project, tab_id) = self.tab_scope(window)?;
        match self.tabs.get(&project)?.tab(tab_id)?.focused()? {
            PaneKey::File(file) => Some(file.clone()),
            _ => None,
        }
    }
```

Before this edit run `lsp references` on `focused_file` and check each caller: one that edits or reads text must use `focused_doc` instead.
`navigation.rs:355`: `file_pane: self.focused_doc(window).is_some(),` (the editor commands are not offered on a media pane).

`places.rs` `open_document` (:24-41): no doc for a media file:

```rust
        let preview = place == documents::Place::Preview;
        let media = media::Kind::of(&file.path).is_some();
        if !media {
            self.ensure_doc(project_id, &file, None, cx);
            if let Some(doc) = self.doc_mut(project_id, &file) {
                doc.set_line(line);
            }
        }
```

and around the end:

```rust
        self.place_leaf(project_id, leaf, place, window, cx);
        if !media {
            // Shown already: the line applies now; otherwise after the read.
            self.show_pending_line(project_id, &file);
        }
        self.focus_file_pane(project_id, &file, window, cx);
```

(an SVG switched to source mode gets its doc from `sync_documents`, Task 7.)
`places.rs` `focus_file_pane` (:158-167):

```rust
        self.focus_pane_key(project_id, &PaneKey::File(file.clone()));
        if self.is_media_leaf(project_id, file) {
            self.focus_pane(window, cx);
        } else {
            self.focus_doc(project_id, file, DocFocus::Editor, window, cx);
        }
```

`files.rs` `files_event`, after the `shown` list (:295): a changed folder checks its media:

```rust
        self.media.mark_stale(project_id, changed.worktree_task_id);
        for (project, file) in self.media_shown() {
            if project == project_id && file.task == changed.worktree_task_id {
                self.want_media(project, &file, window, cx);
            }
        }
```

Add `mod media_load;` and `pub(crate) mod media_pane;` to `shell.rs`, and the `use mkrew_ui::media;` / `use crate::shell::media_pane::{MediaPane, MediaSlot};` imports the compiler asks for.

- [ ] **Step 7: Build, test and look**

Run: `cargo build -p mkrew-ui -p mkrew-daemon -p mkrew-cli -p mkrew-fakeagent --bins -j 2`, then `cargo test -p mkrew-ui --lib -j 2`
Expected: builds; tests PASS.
Smoke (Windows): `powershell -File scripts/smoke.ps1 start -Theme dark`; copy into the sandbox workspace "api" (`start` prints its folder) a PNG with transparency, a JPEG and a 16x16 ICO/PNG; open Files (`smoke.ps1 keys -Keys "^+3"`), drag a PNG row onto the pane (`smoke.ps1 drag -Phase down|move|up`), `smoke.ps1 shot -Out .worktrees/media-preview/target/smoke-media-tab.png` and read it: the image is centred and fitted, the checkerboard shows behind the transparent one, the 16x16 image keeps its own size, the header shows `w×h · size`.
Delete the PNG on disk: "This file was removed." with Close. `smoke.ps1 stop`.

- [ ] **Step 8: Commit**

```bash
git add crates/mkrew-ui/src
git -c user.email=tungnv975@gmail.com commit -m "feat(ui): media panes show images and SVGs in tabs"
```

---

### Task 5: zoom, pan, copy, sharper SVG, media commands

**Files:**
- Modify: `crates/mkrew-ui/src/keymap.rs` (`Command` :142-155, `all()` :303/:370-375, `name()` :430/:491-496, `from_name` :549 if it lists names, `mac_keys` :572/:628, `pc_keys` :733, `context()` :801/:819-825; tests :1473-1886)
- Modify: `crates/mkrew-ui/src/palette.rs` (`Context` :34-44, `title` :616/:687, `available` :745/:842-847); `crates/mkrew-ui/src/palette/tests.rs` (:1435-1457 and the `context(View)` helper)
- Modify: `crates/mkrew-ui/src/shell/navigation.rs` (fill `media_pane` after :355)
- Modify: `crates/mkrew-ui/src/shell/sessions.rs` (`run` match near :574)
- Modify: `crates/mkrew-ui/src/shell/media_pane.rs`
- Modify: `crates/mkrew-ui/src/icons.rs` (`icons!` block :39-140); Create: `icon/lucide/zoom-in.svg`, `icon/lucide/zoom-out.svg`
- Modify: `.claude/skills/mkrew-ui-design/SKILL.md` (rule 11 exempt list)
- Modify: `docs/SPEC.md` §13 if `spec_defaults` compares with it

**Interfaces:**
- Consumes: Task 4's `MediaSlot`, `MediaPane`, `focused_media`, `render_media_pane`.
- Produces: `Command::{MediaZoomIn, MediaZoomOut, MediaFitToggle, MediaCopy}` (names `media_zoom_in`, `media_zoom_out`, `media_fit_toggle`, `media_copy`; context `MEDIA_CONTEXT`); `palette::Context.media_pane: bool`; `pub(crate) enum MediaZoom { In, Out, Fit }`; `Shell::zoom_media(&mut self, slot: &MediaSlot, zoom: MediaZoom, window, cx)`, `Shell::copy_media(&mut self, slot: &MediaSlot, cx)`; `Icon::{ZoomIn, ZoomOut}`.

- [ ] **Step 1: Write the failing keymap and palette tests**

`keymap.rs` tests, next to `ctrl_w_closes_a_file_tab_in_the_editor_only` (:1878):

```rust
    #[test]
    fn media_keys_work_in_a_media_view_only() {
        let keymap = Keymap::defaults();
        for (keys, command) in [
            ("ctrl-=", Command::MediaZoomIn),
            ("ctrl--", Command::MediaZoomOut),
            ("0", Command::MediaFitToggle),
        ] {
            assert_eq!(keymap.command_for(&keystroke(keys)), Some(command), "{keys}");
            assert_eq!(command.context(), Some(MEDIA_CONTEXT));
        }
        assert_eq!(Command::MediaCopy.context(), Some(MEDIA_CONTEXT));
        assert_eq!(keymap.label(Command::MediaCopy), "Ctrl+C");
    }
```

`palette/tests.rs`, next to `the_file_commands_need_a_focused_file_pane`:

```rust
#[test]
fn the_media_commands_need_a_focused_media_view() {
    let mut on_media = context(View::Terminals);
    on_media.media_pane = true;
    let offered = commands(&on_media);
    for command in [
        Command::MediaZoomIn,
        Command::MediaZoomOut,
        Command::MediaFitToggle,
        Command::MediaCopy,
    ] {
        assert!(offered.contains(&command), "{command:?} acts on the focused media view");
    }
    assert!(!offered.contains(&Command::SaveFile));
    assert!(!commands(&context(View::Terminals)).contains(&Command::MediaZoomIn));
}
```

- [ ] **Step 2: Run them to see them fail**

Run: `cargo test -p mkrew-ui --lib media_keys_work -j 2` and `cargo test -p mkrew-ui --lib palette -j 2`
Expected: compile errors.

- [ ] **Step 3: Add the commands**

`keymap.rs` `Command`, after `ToggleFileSplit` (:155):

```rust
    /// Media view only: zoom in one step (Ctrl+=, ADR 0122).
    MediaZoomIn,
    /// Media view only: zoom out one step (Ctrl+-).
    MediaZoomOut,
    /// Media view only: fit the view, or actual size (0).
    MediaFitToggle,
    /// Media view only: copy the image (Ctrl+C).
    MediaCopy,
```

Add each to every exhaustive match the compiler flags:
- `all()`: the four after `Command::ToggleFileSplit,`.
- `name()`: `Command::MediaZoomIn => "media_zoom_in".into(),`, then `"media_zoom_out"`, `"media_fit_toggle"`, `"media_copy"`.
- `mac_keys`: `"cmd-="`, `"cmd--"`, `"0"`, `"cmd-c"`.
- `pc_keys`: `"ctrl-="`, `"ctrl--"`, `"0"`, `"ctrl-c"`.
- `context()`: `Command::MediaZoomIn | Command::MediaZoomOut | Command::MediaFitToggle | Command::MediaCopy => Some(MEDIA_CONTEXT),`.

`palette.rs` `Context`, after `file_pane` (:44):

```rust
    /// A media view had the keyboard (zoom, copy act on it).
    pub media_pane: bool,
```

`title`: `"Media: Zoom in"`, `"Media: Zoom out"`, `"Media: Fit or actual size"`, `"Media: Copy image"`.
`available`: `Command::MediaZoomIn | Command::MediaZoomOut | Command::MediaFitToggle | Command::MediaCopy => context.media_pane,`.
Set `media_pane: false` in the tests' `context(View)` helper and in any other `Context { .. }` literal.
`navigation.rs`, after `file_pane` (:355): `media_pane: self.focused_media(window).is_some(),`.

Run: `cargo test -p mkrew-ui --lib keymap -j 2` and `cargo test -p mkrew-ui --lib palette -j 2`.
Expected: PASS, including `every_default_parses_and_is_unique`, `every_mac_default_parses_and_is_unique`, `mac_defaults_are_keys_a_macbook_presses_without_typing`, `spec_defaults` and `an_open_menu_keeps_the_single_keys_of_every_view_for_itself`.
If `spec_defaults` compares with `docs/SPEC.md` §13, add the four rows there in the table's format and run again.

- [ ] **Step 4: Icons**

The repo's Lucide icons are `lucide-static v1.55.0` (header of `icon/lucide/copy.svg`):

```bash
curl -sSfL https://unpkg.com/lucide-static@1.55.0/icons/zoom-in.svg -o icon/lucide/zoom-in.svg
curl -sSfL https://unpkg.com/lucide-static@1.55.0/icons/zoom-out.svg -o icon/lucide/zoom-out.svg
```

Add `ZoomIn => "zoom-in",` and `ZoomOut => "zoom-out",` to the `icons!` block in alphabetical order.
Run: `cargo test -p mkrew-ui --lib icons -j 2` (`every_icon_is_served_and_is_a_lucide_svg`). Expected: PASS.

- [ ] **Step 5: Actions on the view**

Append to `media_pane.rs`:

```rust
/// A zoom from a key, a button or the palette.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum MediaZoom {
    In,
    Out,
    Fit,
}

impl Shell {
    /// The natural size of `slot`'s decoded image.
    fn media_natural(&self, slot: &MediaSlot) -> Option<(f32, f32)> {
        match self.media.state(&slot.key())? {
            State::Ready(ready) => Some((ready.width as f32, ready.height as f32)),
            _ => None,
        }
    }

    pub(crate) fn zoom_media(
        &mut self,
        slot: &MediaSlot,
        zoom: MediaZoom,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(natural) = self.media_natural(slot) else {
            return;
        };
        let Some(pane) = self.media_panes.get_mut(slot) else {
            return;
        };
        let area = pane.area_size();
        match zoom {
            MediaZoom::In => pane.view.zoom_in(natural, area),
            MediaZoom::Out => pane.view.zoom_out(natural, area),
            MediaZoom::Fit => pane.view.toggle_fit(),
        }
        self.sharpen_svg(slot, window, cx);
        cx.notify();
    }

    /// Ctrl+wheel over the image: zoom around the pointer.
    fn wheel_media(
        &mut self,
        slot: &MediaSlot,
        event: &ScrollWheelEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(natural) = self.media_natural(slot) else {
            return;
        };
        let Some(pane) = self.media_panes.get_mut(slot) else {
            return;
        };
        let lines = match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            // A touchpad: about one line per 20 px.
            ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / 20.0,
        };
        let origin = pane.area.get().origin;
        let at = (
            f32::from(event.position.x - origin.x),
            f32::from(event.position.y - origin.y),
        );
        pane.view.wheel(lines, at, natural, pane.area_size());
        self.sharpen_svg(slot, window, cx);
        cx.notify();
    }

    fn pan_media(&mut self, slot: &MediaSlot, to: Point<Pixels>, cx: &mut Context<'_, Self>) {
        let Some(natural) = self.media_natural(slot) else {
            return;
        };
        let Some(pane) = self.media_panes.get_mut(slot) else {
            return;
        };
        if let Some(from) = pane.panning.replace(to) {
            let delta = (f32::from(to.x - from.x), f32::from(to.y - from.y));
            pane.view.pan_by(delta, natural, pane.area_size());
            cx.notify();
        }
    }

    pub(crate) fn copy_media(&mut self, slot: &MediaSlot, cx: &mut Context<'_, Self>) {
        let Some(State::Ready(ready)) = self.media.state(&slot.key()) else {
            return;
        };
        let image = gpui::Image::from_bytes(ready.format, ready.bytes.to_vec());
        cx.write_to_clipboard(ClipboardItem::new_image(&image));
        self.toast_info("Copied", cx);
    }

    /// gpui drew the SVG once at 2x its size: above that it is drawn again at the scale shown.
    fn sharpen_svg(&mut self, slot: &MediaSlot, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(State::Ready(ready)) = self.media.state(&slot.key()) else {
            return;
        };
        if ready.format != gpui::ImageFormat::Svg {
            return;
        }
        let natural = (ready.width as f32, ready.height as f32);
        let bytes = Arc::clone(&ready.bytes);
        let Some(pane) = self.media_panes.get_mut(slot) else {
            return;
        };
        let shown = pane.view.scale(natural, pane.area_size()) * window.scale_factor();
        let have = match &pane.svg {
            Some((scale, _)) if !pane.stale_svg => *scale,
            _ => 2.0,
        };
        if shown <= have || pane.svg_pending {
            return;
        }
        let want = shown.ceil();
        pane.svg_pending = true;
        let renderer = cx.svg_renderer();
        // `render_single_frame` doubles the scale it is given.
        let task = cx
            .background_executor()
            .spawn(async move { renderer.render_single_frame(&bytes, want / 2.0) });
        let slot = slot.clone();
        cx.spawn_in(window, async move |this, cx| {
            let rendered = task.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let Some(pane) = shell.media_panes.get_mut(&slot) else {
                    if let Ok(image) = rendered {
                        cx.drop_image(image, Some(window));
                    }
                    return;
                };
                pane.svg_pending = false;
                match rendered {
                    Ok(image) => {
                        pane.stale_svg = false;
                        if let Some((_, old)) = pane.svg.replace((want, image)) {
                            cx.drop_image(old, Some(window));
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        tracing::warn!(path = %slot.file.path, "svg render failed: {error:#}");
                    }
                }
            });
        })
        .detach();
    }
}
```

Check `SvgRenderer::render_single_frame` in `gpui-pre-0.3.7/src/svg_renderer.rs:222` (bytes, scale, result type) and adapt the call.

In `media_canvas`, rename `_cx` to `cx` and wire input on the outer `div` after `.overflow_hidden()`; the pan surface has no hover look (rule 11 exemption added below):

```rust
            .when(!view.is_fit(), |el| el.cursor(CursorStyle::OpenHand))
            .on_scroll_wheel({
                let slot = slot.clone();
                cx.listener(move |shell, event: &ScrollWheelEvent, window, cx| {
                    if event.modifiers.control || event.modifiers.platform {
                        cx.stop_propagation();
                        shell.wheel_media(&slot, event, window, cx);
                    }
                })
            })
            .on_mouse_down(MouseButton::Left, {
                let slot = slot.clone();
                cx.listener(move |shell, event: &MouseDownEvent, window, cx| {
                    if event.click_count == 2 {
                        shell.zoom_media(&slot, MediaZoom::Fit, window, cx);
                    } else if let Some(pane) = shell.media_panes.get_mut(&slot) {
                        pane.panning = Some(event.position);
                    }
                })
            })
            .on_mouse_move({
                let slot = slot.clone();
                cx.listener(move |shell, event: &MouseMoveEvent, _, cx| {
                    if event.pressed_button == Some(MouseButton::Left) {
                        shell.pan_media(&slot, event.position, cx);
                    }
                })
            })
            .on_mouse_up(MouseButton::Left, {
                let slot = slot.clone();
                cx.listener(move |shell, _, _, _| {
                    if let Some(pane) = shell.media_panes.get_mut(&slot) {
                        pane.panning = None;
                    }
                })
            })
```

In `media_header`, between the facts and ✕, add (each an `icon_button` with `tooltip(theme, <text>, self.keymap.label(Command::...))`, ids carrying `slot.floating` so a floating preview and a tab pane of the same file never share a click state):
- `media-zoom-out-{floating}`, `Icon::ZoomOut`, "Zoom out" -> `zoom_media(&slot, MediaZoom::Out, ..)`
- a META `text_subtle` label `format!("{}%", (scale * 100.0).round())` with `scale = pane.view.scale(natural, pane.area_size())` (only with a pane and a ready image)
- `media-zoom-in-{floating}`, `Icon::ZoomIn`, "Zoom in" -> `MediaZoom::In`
- `media-fit-{floating}`, `if view.is_fit() { Icon::Maximize2 } else { Icon::Minimize2 }`, "Actual size" or "Fit" -> `MediaZoom::Fit`
- `media-copy-{floating}`, `Icon::Copy`, "Copy image" -> `copy_media`
(rename `_pane` / `_window` to use them.)

`sessions.rs` `run`, after the `SaveFile` arm (:574-579):

```rust
            Command::MediaZoomIn | Command::MediaZoomOut | Command::MediaFitToggle => {
                // Only bound in a media view (`MEDIA_CONTEXT`).
                if let Some(slot) = self.focused_media(window) {
                    let zoom = match *command {
                        Command::MediaZoomIn => MediaZoom::In,
                        Command::MediaZoomOut => MediaZoom::Out,
                        _ => MediaZoom::Fit,
                    };
                    self.zoom_media(&slot, zoom, window, cx);
                }
            }
            Command::MediaCopy => {
                if let Some(slot) = self.focused_media(window) {
                    self.copy_media(&slot, cx);
                }
            }
```

`.claude/skills/mkrew-ui-design/SKILL.md` rule 11: the exempt list becomes "Exempt, no hover: resize grips (`grip_hover`), the terminal, drop zones, the scrim, text fields, text-selection surfaces, the media view's pan surface (ADR 0122)."

- [ ] **Step 6: Build, test and look**

Run: `cargo test -p mkrew-ui --lib -j 2`, then the bins build from Task 4.
Expected: PASS and builds.
Smoke: a large PNG and an SVG in tab panes; `smoke.ps1 keys -Keys "^{=}"` three times, `shot`: zoomed, the header shows the percent; `smoke.ps1 drag` on the image pans and stops at the image's edges; `keys "0"` fits again; the SVG at 400 % is sharp in the shot; `keys "^c"` shows the "Copied" toast.

- [ ] **Step 7: Commit**

```bash
git add crates/mkrew-ui/src icon/lucide/zoom-in.svg icon/lucide/zoom-out.svg .claude/skills/mkrew-ui-design/SKILL.md docs/SPEC.md
git -c user.email=tungnv975@gmail.com commit -m "feat(ui): zoom, pan and copy in media views"
```

---

### Task 6: the floating preview

**Files:**
- Create: `crates/mkrew-ui/src/shell/media_float.rs`; Modify: `crates/mkrew-ui/src/shell.rs` (`pub(crate) mod media_float;`)
- Modify: `crates/mkrew-ui/src/main.rs` (field `floating`, near `diagram_dialog` :886), `crates/mkrew-ui/src/shell/connection.rs` (`floating: None`)
- Modify: `crates/mkrew-ui/src/shell/space_render.rs:173` (draw it after `inert_layer`)
- Modify: `crates/mkrew-ui/src/shell/files.rs` (`click_file` :315-343)
- Modify: `crates/mkrew-ui/src/shell/media_load.rs` (`media_shown`), `crates/mkrew-ui/src/shell/media_pane.rs` (`focused_media`, `close_media`, header ⇲)
- Modify: `crates/mkrew-ui/src/shell/pane_render.rs` (grip parts out of `pane_edge` :918-990), `crates/mkrew-ui/src/shell/pane_drop.rs` (`drop_leaf` :466)
- Modify: `crates/mkrew-ui/src/keymap.rs`, `palette.rs`, `palette/tests.rs`, `shell/sessions.rs`, `shell/navigation.rs` (`MediaOpenAsPane`)
- Modify: `crates/mkrew-ui/src/theme.rs` (`FLOATING_PANE_FRACTION`); `crates/mkrew-ui/src/icons.rs`; Create: `icon/lucide/app-window.svg`

**Interfaces:**
- Consumes: Tasks 3-5 (`media::step`, `media::parent`, `FilesView::siblings`, `render_media_pane`, `MediaSlot`, `MediaPane`, `drop_media_pane`, `want_media`).
- Produces: `pub(crate) struct Floating { host: HostId, project_id: Ulid, file: FileKey, dragging: bool, back: Option<FocusHandle> }` (fields `pub(crate)`), `Floating::slot(&self) -> MediaSlot`; Shell field `floating: Option<Floating>`; `Shell::open_floating(&mut self, project_id: Ulid, file: FileKey, window, cx)`, `Shell::close_floating(&mut self, window, cx)`, `Shell::floating_to_pane(&mut self, window, cx)`, `Shell::render_floating(&self, host: HostId, theme: &Theme, window: &Window, cx) -> Option<gpui::AnyElement>`; `Command::MediaOpenAsPane` (`media_open_as_pane`, Ctrl+Enter / Cmd+Enter, `MEDIA_CONTEXT`); `palette::Context.media_floating: bool`; `pub(crate) fn grip_parts(bar_group: SharedString, handle_group: SharedString, theme: &Theme) -> (gpui::Div, gpui::Div)`; `Icon::AppWindow`.

- [ ] **Step 1: Write the failing tests**

`keymap.rs` tests:

```rust
    #[test]
    fn ctrl_enter_opens_the_floating_preview_as_a_pane() {
        let keymap = Keymap::defaults();
        assert_eq!(
            keymap.command_for(&keystroke("ctrl-enter")),
            Some(Command::MediaOpenAsPane)
        );
        assert_eq!(Command::MediaOpenAsPane.context(), Some(MEDIA_CONTEXT));
    }
```

`palette/tests.rs`:

```rust
#[test]
fn open_as_pane_needs_the_floating_preview() {
    let mut on_media = context(View::Terminals);
    on_media.media_pane = true;
    assert!(!commands(&on_media).contains(&Command::MediaOpenAsPane));
    on_media.media_floating = true;
    assert!(commands(&on_media).contains(&Command::MediaOpenAsPane));
}
```

Run: `cargo test -p mkrew-ui --lib ctrl_enter_opens -j 2`. Expected: compile errors.

- [ ] **Step 2: The command**

As in Task 5 Step 3: `MediaOpenAsPane` with doc "Floating media preview only: open it as a pane (Ctrl+Enter).", name `media_open_as_pane`, mac `cmd-enter`, pc `ctrl-enter`, context `MEDIA_CONTEXT`, title "Media: Open as a pane", `available` => `context.media_floating`.
`palette::Context`: `/// The floating media preview had the keyboard. pub media_floating: bool,` (false in the tests' helper).
`navigation.rs`: `media_floating: self.focused_media(window).is_some_and(|slot| slot.floating),`.
`sessions.rs`:

```rust
            Command::MediaOpenAsPane => {
                if self.focused_media(window).is_some_and(|slot| slot.floating) {
                    self.floating_to_pane(window, cx);
                }
            }
```

If `every_default_parses_and_is_unique` reports `ctrl-enter` taken in a context that shares with `MEDIA_CONTEXT`, use `ctrl-shift-enter` / `cmd-shift-enter` and update both tests.

- [ ] **Step 3: Grip parts shared with `pane_edge`**

In `pane_render.rs` `pane_edge` (:918-990), move the `bar` and `chip` builders into this free fn and call it from `pane_edge` (`let (bar, chip) = grip_parts(pane_hover_group(key), group.clone(), theme);`); the pane grip draws as before:

```rust
/// A pane grip's slim bar (shown while the pointer is over `bar_group`) and its chip (shown
/// while over `handle_group`), ADR 0110.
pub(crate) fn grip_parts(
    bar_group: SharedString,
    handle_group: SharedString,
    theme: &Theme,
) -> (gpui::Div, gpui::Div) {
    let bar = div()
        .mt(px(space::XS))
        .w(px(theme::PANE_GRIP_BAR_WIDTH))
        .h(px(theme::PANE_GRIP_BAR_HEIGHT))
        .rounded_full()
        .bg(rgb(theme.text_muted))
        .opacity(opacity::HIDDEN)
        .group_hover(bar_group, |style| style.opacity(opacity::DIMMED));
    let chip = div()
        .absolute()
        .inset_0()
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(radius::SMALL))
        .border(px(theme::BORDER_WIDTH))
        .border_color(rgb(theme.border))
        .bg(rgb(theme.surface_raised))
        .opacity(opacity::HIDDEN)
        .group_hover(handle_group, |style| style.opacity(opacity::FULL))
        .child(icon_svg(Icon::GripHorizontal, theme::ICON_SIZE_SMALL, theme.text_muted));
    (bar, chip)
}
```

- [ ] **Step 4: The floating preview (`media_float.rs`)**

`main.rs` field near `diagram_dialog` (:886): `/// The floating media preview (SPEC §12A, ADR 0122). pub(crate) floating: Option<shell::media_float::Floating>,`; `connection.rs`: `floating: None,`.
`theme.rs`, next to `HISTORY_DIALOG_FRACTION` (:696):

```rust
/// Share of the window's width and height the floating media preview takes (ADR 0122).
pub const FLOATING_PANE_FRACTION: f32 = 0.8;
```

Icon: `curl -sSfL https://unpkg.com/lucide-static@1.55.0/icons/app-window.svg -o icon/lucide/app-window.svg` and `AppWindow => "app-window",` in `icons!`.

Create `crates/mkrew-ui/src/shell/media_float.rs`:

```rust
//! The floating media preview (SPEC §12A, ADR 0122): a click on an image in the Files tree
//! shows it in a pane-like panel over the workspace. Not a modal: its drag strip drops the
//! file on a pane or the tab strip, and `modal_open()` would refuse those drops.

use crate::*;
use crate::shell::media_pane::{MediaPane, MediaSlot};
use crate::shell::pane_render::grip_parts;
use mkrew_ui::media;

/// The floating preview of one Space window.
pub(crate) struct Floating {
    pub(crate) host: HostId,
    pub(crate) project_id: Ulid,
    pub(crate) file: FileKey,
    /// Its drag strip is being dragged: it steps aside until the drag ends.
    pub(crate) dragging: bool,
    /// Where the keyboard goes back when it closes.
    pub(crate) back: Option<FocusHandle>,
}

impl Floating {
    pub(crate) fn slot(&self) -> MediaSlot {
        MediaSlot { project_id: self.project_id, file: self.file.clone(), floating: true }
    }
}

impl Shell {
    /// Shows `file` in the floating preview of this Space window (another file replaces it);
    /// it takes the keyboard.
    pub(crate) fn open_floating(
        &mut self,
        project_id: Ulid,
        file: FileKey,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.host_of(window).space().is_none() {
            return self.in_window(self.primary_host(), cx, move |shell, window, cx| {
                window.activate_window();
                shell.open_floating(project_id, file, window, cx);
            });
        }
        if self.modal_open() {
            return;
        }
        self.close_menus();
        let back = match self.floating.take() {
            Some(old) => {
                self.drop_media_pane(&old.slot(), window, cx);
                old.back
            }
            None => window.focused(cx),
        };
        let host = self.space_host(window);
        let floating = Floating { host, project_id, file, dragging: false, back };
        let slot = floating.slot();
        self.floating = Some(floating);
        let pane = (self.media_panes.entry(slot.clone())).or_insert_with(|| MediaPane::new(cx));
        window.focus(&pane.focus, cx);
        self.want_media(project_id, &slot.file, window, cx);
        cx.notify();
    }

    pub(crate) fn close_floating(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(floating) = self.floating.take() else {
            return;
        };
        self.drop_media_pane(&floating.slot(), window, cx);
        match floating.back {
            Some(back) => window.focus(&back, cx),
            None => self.focus_pane(window, cx),
        }
        cx.notify();
    }

    /// ⇲ / Ctrl+Enter: a kept tab right after the active one.
    pub(crate) fn floating_to_pane(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(floating) = &self.floating else {
            return;
        };
        let (project_id, file) = (floating.project_id, floating.file.clone());
        self.close_floating(window, cx);
        self.open_document(project_id, file.clone(), None, documents::Place::NewTab, window, cx);
        self.keep_leaf(project_id, &file, window, cx);
    }

    /// ← / →: the previous or next media file of its folder as the tree lists it (the tree
    /// must show that folder: the project's, or the same worktree).
    fn step_floating(&mut self, forward: bool, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(floating) = &self.floating else {
            return;
        };
        let (project_id, file) = (floating.project_id, floating.file.clone());
        let Some(view) = self.files.get(&project_id) else {
            return;
        };
        if view.worktree_task_id != file.task {
            return;
        }
        let next = (view.siblings(media::parent(&file.path)))
            .and_then(|siblings| media::step(siblings, &file.path, forward));
        if let Some(next) = next {
            self.open_floating(project_id, FileKey::new(next, file.task), window, cx);
        }
    }

    fn floating_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if event.keystroke.modifiers.modified() {
            return;
        }
        match event.keystroke.key.as_str() {
            "escape" => self.close_floating(window, cx),
            "left" => self.step_floating(false, window, cx),
            "right" => self.step_floating(true, window, cx),
            _ => return,
        }
        cx.stop_propagation();
    }

    /// Over the workspace and under the dialogs; gone while its own drag is on.
    pub(crate) fn render_floating(
        &self,
        host: HostId,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        let floating = self.floating.as_ref().filter(|floating| floating.host == host)?;
        if floating.dragging && cx.has_active_drag() {
            return None;
        }
        let slot = floating.slot();
        let body = self.render_media_pane(slot.project_id, &slot.file, true, window, theme, cx);
        let panel = div()
            .id("media-floating")
            .relative()
            .w(relative(theme::FLOATING_PANE_FRACTION))
            .h(relative(theme::FLOATING_PANE_FRACTION))
            .flex()
            .flex_col()
            .rounded(px(radius::PANEL))
            .overflow_hidden()
            .border(px(theme::BORDER_WIDTH))
            .border_color(rgb(theme.border))
            .bg(rgb(theme.terminal_bg))
            .shadow(theme::shadow_modal(theme))
            .group("media-floating")
            .key_context(MEDIA_CONTEXT)
            .on_key_down(cx.listener(Self::floating_key_down))
            .on_mouse_down_out(cx.listener(|shell, _, window, cx| shell.close_floating(window, cx)))
            .child(body)
            // The focused pane's stripe, as every pane draws it.
            .child(
                div()
                    .absolute()
                    .top_0()
                    .left_0()
                    .right_0()
                    .h(px(theme::PANE_ACCENT_WIDTH))
                    .bg(rgb(theme.accent)),
            )
            .child(self.floating_grip(&slot, theme, cx));
        Some(
            div()
                .id("media-floating-shade")
                .absolute()
                .inset_0()
                .flex()
                .items_center()
                .justify_center()
                .bg(gpui::rgba(theme.scrim))
                .occlude()
                .child(appear("media-floating-appear", panel, false))
                .into_any_element(),
        )
    }

    /// The pane's drag strip, carrying the Files tree's payload: it drops on a pane or the
    /// tab strip like a tree row.
    fn floating_grip(
        &self,
        slot: &MediaSlot,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let name = slot.file.path.rsplit('/').next().unwrap_or(&slot.file.path).to_owned();
        let dragged = DraggedPath {
            project_id: slot.project_id,
            path: slot.file.path.clone(),
            task: slot.file.task,
            is_dir: false,
            name: name.into(),
        };
        let (style, accent) = (PopupStyle::of(theme), theme.accent);
        let shell = cx.entity().downgrade();
        let (bar, chip) = grip_parts("media-floating".into(), "media-floating-grip".into(), theme);
        let handle = div()
            .id("media-floating-grip")
            .relative()
            .w(px(theme::PANE_GRIP_WIDTH))
            .h_full()
            .flex()
            .justify_center()
            .group("media-floating-grip")
            .on_drag(dragged, move |dragged, offset, _, cx| {
                // Steps aside so the panes under it take the drop; back on a release that lands
                // nowhere (`render_floating`).
                let _ = shell.update(cx, |shell, cx| {
                    if let Some(floating) = &mut shell.floating {
                        floating.dragging = true;
                    }
                    cx.notify();
                });
                let (style, title) = (style.clone(), dragged.name.clone());
                cx.new(|_| DragChip { style, accent, title, offset })
            })
            .block_mouse_except_scroll()
            .cursor(CursorStyle::OpenHand)
            .child(bar)
            .child(chip);
        div()
            .absolute()
            .top(px(theme::PANE_ACCENT_WIDTH))
            .left_0()
            .right_0()
            .h(px(theme::PANE_GRIP_HEIGHT))
            .flex()
            .justify_center()
            .child(handle)
            .into_any_element()
    }
}
```

If `shell.update` inside the `on_drag` constructor panics with "already leased", set the flag through `cx.defer` instead.

Wire it:
- `space_render.rs:173`, after `.children(self.reconnecting().then(inert_layer))`: `.children(self.render_floating(host, &theme, window, cx))`.
- `media_load.rs` `media_shown`: collect into `let mut shown`, then `shown.extend(self.floating.as_ref().map(|f| (f.project_id, f.file.clone())));` and return it.
- `media_pane.rs` `focused_media`: first the floating preview:

```rust
        if let Some(floating) = &self.floating {
            let slot = floating.slot();
            if (self.media_panes.get(&slot)).is_some_and(|pane| pane.focus.is_focused(window)) {
                return Some(slot);
            }
        }
```

- `media_pane.rs` `close_media`: `if slot.floating { self.close_floating(window, cx); } else { self.close_file_pane(..) }`.
- `media_header`: when `slot.floating`, an `icon_button("media-open-pane", Icon::AppWindow, theme)` before ✕, tooltip "Open as a pane" with `self.keymap.label(Command::MediaOpenAsPane)`, `on_click` -> `floating_to_pane`.
- `files.rs` `click_file` (:328-339): a single click (or Enter) on media opens the floating preview, which takes the keyboard:

```rust
        if is_file {
            let file = FileKey::new(path, target);
            if !double && media::Kind::of(path).is_some() {
                return self.open_floating(project_id, file, window, cx);
            }
            let place = if double {
                documents::Place::NewTab
            } else {
                documents::Place::Preview
            };
            self.open_document(project_id, file.clone(), None, place, window, cx);
            if double {
                self.keep_leaf(project_id, &file, window, cx);
            }
        }
```

- `pane_drop.rs` `drop_leaf` (:466), first: the floating preview's own file landed, so it closes:

```rust
        if let PaneKey::File(file) = leaf.key()
            && (self.floating.as_ref()).is_some_and(|floating| {
                floating.dragging && floating.project_id == project_id && floating.file == file
            })
        {
            self.close_floating(window, cx);
        }
```

- [ ] **Step 5: Build, test and look**

Run: `cargo test -p mkrew-ui --lib -j 2`, then the bins build.
Expected: PASS.
Smoke, dark theme:
- Click a PNG row (`smoke.ps1 click`), `shot`: the preview over the dimmed workspace, accent stripe, header with ⇲ and ✕.
- `keys "{RIGHT}"`: the next image of the folder; at the last one nothing changes.
- `keys "{ESC}"`: closed; the tree has the keyboard (an arrow key moves its cursor).
- Click again; `smoke.ps1 drag -Phase down` on the strip (top centre of the preview), `-Phase move` over the right half of a pane, `shot`: the preview is gone and the right half lights up; `-Phase up`: the image is a split pane there and no preview remains.
- Click again; drag the strip and release over the empty part of the title bar: the preview comes back.
- Click again; `keys "^{ENTER}"`: a new kept tab with the image.
- Double click a PNG row: a kept tab directly, no preview.

- [ ] **Step 6: Commit**

```bash
git add crates/mkrew-ui/src icon/lucide/app-window.svg
git -c user.email=tungnv975@gmail.com commit -m "feat(ui): floating media preview with drag strip and stepping"
```

---

### Task 7: SVG "Edit source" and back

**Files:**
- Modify: `crates/mkrew-ui/src/shell/media_pane.rs` (`svg_source`, header button)
- Modify: `crates/mkrew-ui/src/shell/files_split.rs` (`toggle_file_preview` :79-94)
- Modify: `crates/mkrew-ui/src/shell/file_pane.rs` (header button for an `.svg` in source mode)
- Modify: `crates/mkrew-ui/src/documents.rs` tests (or `documents/tests.rs`)

**Interfaces:**
- Consumes: `media::shows_media`, `Shell::leaf_md`, `Shell::is_media_leaf`, `documents::set_leaf_mode(leaf: &mut Leaf, mode: MdMode)` (documents.rs:1054), `Tabs::update_leaf`, `save_layout`, `sync_panes`.
- Produces: `Shell::svg_source(&mut self, project_id: Ulid, file: &FileKey, source: bool, window, cx)`.

- [ ] **Step 1: Write the failing test**

In `crates/mkrew-ui/src/documents/tests.rs` (where `MdMode::Source` is already used, :110), add:

```rust
#[test]
fn an_svg_leaf_in_source_mode_is_text_and_back() {
    let mut leaf = Leaf::of_file(FileKey::new("icons/a.svg", None));
    let md = |leaf: &Leaf| match leaf {
        Leaf::File { md, .. } => *md,
        _ => None,
    };
    assert!(crate::media::shows_media("icons/a.svg", md(&leaf)));
    set_leaf_mode(&mut leaf, MdMode::Source);
    assert!(!crate::media::shows_media("icons/a.svg", md(&leaf)));
    set_leaf_mode(&mut leaf, MdMode::Preview);
    assert!(crate::media::shows_media("icons/a.svg", md(&leaf)));
}
```

- [ ] **Step 2: Run it**

Run: `cargo test -p mkrew-ui --lib an_svg_leaf_in_source_mode -j 2`
Expected: PASS already if `set_leaf_mode` stores `Some(mode)` for any file; if it only acts on Markdown files, FAIL, then make `set_leaf_mode` store the mode for `.svg` leaves too (keep Markdown behaviour) and run again until PASS.

- [ ] **Step 3: Implement**

`media_pane.rs`:

```rust
    /// "Edit source" (or "Show preview") of an SVG leaf: the mode is saved with the layout; in
    /// source mode `sync_documents` gives the file a doc and reads its text.
    pub(crate) fn svg_source(
        &mut self,
        project_id: Ulid,
        file: &FileKey,
        source: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = PaneKey::File(file.clone());
        let mode = if source { MdMode::Source } else { MdMode::Preview };
        let write = (self.tabs.get_mut(&project_id))
            .and_then(|tabs| tabs.update_leaf(&key, |leaf| documents::set_leaf_mode(leaf, mode)));
        if let Some(write) = write {
            self.save_layout(project_id, write, window, cx);
        }
        self.sync_panes(window, cx);
        self.focus_file_pane(project_id, file, window, cx);
        cx.notify();
    }
```

Header button, SVG only (`media::Kind::of(&slot.file.path) == Some(media::Kind::Svg)`): `icon_button("media-edit-source-{floating}", Icon::FileCode, theme)`, tooltip "Edit source" with `self.keymap.label(Command::ToggleFilePreview)`:
- a tab pane: `shell.svg_source(project_id, &file, true, window, cx)`;
- the floating preview:

```rust
                    let (project_id, file) = (slot.project_id, slot.file.clone());
                    shell.close_floating(window, cx);
                    shell.open_document(project_id, file.clone(), None, documents::Place::NewTab, window, cx);
                    shell.keep_leaf(project_id, &file, window, cx);
                    shell.svg_source(project_id, &file, true, window, cx);
```

The way back from the editor:
- `files_split.rs` `toggle_file_preview` (:79), first lines: `if media::Kind::of(&path.path) == Some(media::Kind::Svg) { return self.svg_source(project_id, path, false, window, cx); }` (Ctrl+Shift+V in an SVG's editor shows the image again).
- `file_pane.rs` header, for an `.svg` file: `icon_button("file-svg-preview", Icon::Eye, theme)` with tooltip "Show preview" and `self.keymap.label(Command::ToggleFilePreview)`, `on_click` -> `svg_source(.., false, ..)`.

- [ ] **Step 4: Test and look**

Run: `cargo test -p mkrew-ui --lib -j 2`. Expected: PASS.
Smoke: click an SVG, press "Edit source": a kept tab with its text in the editor; Ctrl+Shift+V (`keys "^+v"`): the image again; switch to another tab and back: the mode stays.

- [ ] **Step 5: Commit**

```bash
git add crates/mkrew-ui/src
git -c user.email=tungnv975@gmail.com commit -m "feat(ui): edit an SVG's source from its preview and back"
```

---

### Task 8: the hover card in the Files tree

**Files:**
- Create: `crates/mkrew-ui/src/shell/media_tip.rs`; Modify: `crates/mkrew-ui/src/shell.rs` (`pub(crate) mod media_tip;`)
- Modify: `crates/mkrew-ui/src/shell/files_render.rs` (`file_row` :337-507, the name element :432-447)
- Modify: `crates/mkrew-ui/src/main.rs` (field `media_hover`), `crates/mkrew-ui/src/shell/connection.rs` (`media_hover: None`), `crates/mkrew-ui/src/shell/media_load.rs` (`media_shown`)
- Modify: `crates/mkrew-ui/src/theme.rs` (`MEDIA_THUMB_SIZE`, `MEDIA_HOVER_DELAY`)

**Interfaces:**
- Consumes: `Shell::want_media`, `media::Cache::state`, `failure_sentence` (Task 4), `pop_surface(theme: &Theme, radius: f32) -> gpui::Div` (widgets.rs:1235).
- Produces: Shell field `media_hover: Option<media::Key>`; `Shell::hover_media(&mut self, project_id: Ulid, file: FileKey, hovered: bool, window, cx)`; `pub(crate) fn media_tip(shell: Entity<Shell>, key: media::Key, git: Option<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static`; `theme::MEDIA_THUMB_SIZE: f32 = 240.0`, `theme::MEDIA_HOVER_DELAY: Duration = 400 ms`.

- [ ] **Step 1: Write the failing test**

`theme.rs` tests:

```rust
    #[test]
    fn the_media_hover_card_fits_a_tooltip() {
        assert!(MEDIA_THUMB_SIZE + 2.0 * space::L <= TOOLTIP_MAX_WIDTH);
        assert!(
            MEDIA_HOVER_DELAY < std::time::Duration::from_millis(500),
            "read before gpui shows the tooltip"
        );
    }
```

Run: `cargo test -p mkrew-ui --lib the_media_hover_card -j 2`. Expected: compile error.

- [ ] **Step 2: Constants**

`theme.rs`, next to `TOOLTIP_MAX_WIDTH` (:351):

```rust
/// Longest side of the image in a media file's hover card (ADR 0122).
pub const MEDIA_THUMB_SIZE: f32 = 240.0;
/// A hovered media row is read after this (gpui shows tooltips after 500 ms).
pub const MEDIA_HOVER_DELAY: Duration = Duration::from_millis(400);
```

Run the test again: PASS.

- [ ] **Step 3: Hover reads and the card**

`main.rs` field: `/// The media row of the Files tree under the pointer (its hover card). pub(crate) media_hover: Option<mkrew_ui::media::Key>,`; `connection.rs`: `media_hover: None,`.
`media_load.rs` `media_shown`: also `shown.extend(self.media_hover.clone());`.
Create `crates/mkrew-ui/src/shell/media_tip.rs`:

```rust
//! A media file's hover card in the Files tree (SPEC §12A, ADR 0122): the image at most
//! `MEDIA_THUMB_SIZE` px, its size, and the row's git status.

use crate::*;
use crate::shell::media_pane::failure_sentence;
use gpui::{ImageSource, img};
use mkrew_ui::media::{self, State};

impl Shell {
    /// The pointer enters or leaves a media row: it is read only if still hovered after
    /// `MEDIA_HOVER_DELAY`; a read in flight stops after its chunk once it leaves.
    pub(crate) fn hover_media(
        &mut self,
        project_id: Ulid,
        file: FileKey,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let key = (project_id, file);
        if !hovered {
            if self.media_hover.as_ref() == Some(&key) {
                self.media_hover = None;
            }
            return;
        }
        self.media_hover = Some(key.clone());
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(theme::MEDIA_HOVER_DELAY).await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if shell.media_hover.as_ref() == Some(&key) {
                    shell.want_media(key.0, &key.1, window, cx);
                }
            });
        })
        .detach();
    }
}

/// The tooltip builder of a media row.
pub(crate) fn media_tip(
    shell: Entity<Shell>,
    key: media::Key,
    git: Option<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |_, cx| {
        let (shell, key, git) = (shell.clone(), key.clone(), git.clone());
        cx.new(|cx| {
            // Repaints when the read lands.
            cx.observe(&shell, |_, _, cx| cx.notify()).detach();
            MediaTip { shell: shell.downgrade(), key, git }
        })
        .into()
    }
}

struct MediaTip {
    shell: WeakEntity<Shell>,
    key: media::Key,
    git: Option<SharedString>,
}

impl Render for MediaTip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let state = (self.shell.upgrade())
            .and_then(|shell| shell.read(cx).media.state(&self.key).cloned());
        let name = (self.key.1.path.rsplit('/').next())
            .unwrap_or(&self.key.1.path)
            .to_owned();
        let side = theme::MEDIA_THUMB_SIZE;
        let meta = |text: String| {
            div()
                .text_size(font_size::META)
                .text_color(rgb(theme.text_subtle))
                .child(text)
        };
        let (picture, line) = match state {
            Some(State::Ready(ready)) => {
                let longest = ready.width.max(ready.height).max(1) as f32;
                let scale = (side / longest).min(1.0);
                let picture = img(ImageSource::Render(ready.image))
                    .w(px(ready.width as f32 * scale))
                    .h(px(ready.height as f32 * scale))
                    .into_any_element();
                let size = size_label(ready.bytes.len() as u64);
                (Some(picture), meta(format!("{}×{} · {size}", ready.width, ready.height)))
            }
            Some(State::Failed(failure)) => (None, meta(failure_sentence(&failure))),
            None | Some(State::Loading) => {
                let placeholder = div()
                    .w(px(side))
                    .h(px(side * 0.75))
                    .rounded(px(radius::SMALL))
                    .bg(rgb(theme.surface))
                    .into_any_element();
                (Some(placeholder), meta("Loading…".into()))
            }
        };
        pop_surface(&theme, radius::MEDIUM)
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .max_w(px(theme::TOOLTIP_MAX_WIDTH))
            .p(px(space::L))
            .text_size(font_size::META)
            .text_color(rgb(theme.text))
            .child(name)
            .children(picture)
            .child(line)
            .children(self.git.clone().map(|git| meta(git.to_string())))
    }
}
```

(check how `Tooltip::render` gets its theme, widgets.rs:2028-2050, and do the same instead of `cx.theme()` if it differs.)

- [ ] **Step 4: Hook the row**

`files_render.rs` `file_row`: for a media file the hover card replaces the name's git tooltip (the card's last line says the git status) and hovering asks for the read:

```rust
    let media_key = (!entry.is_dir && media::Kind::of(&entry.path).is_some())
        .then(|| (project_id, FileKey::new(entry.path.clone(), state.task)));
```

and on the `file-name-{path}` div (:432-447), in place of its `.when_some(marker, ..)`:

```rust
                .when_some(marker, |el, (color, what)| {
                    let el = el.text_color(rgb(color));
                    if media_key.is_some() { el } else { el.tooltip(tooltip(theme, what, "")) }
                })
                .when_some(media_key.clone(), |el, key| {
                    let git = marker.map(|(_, what)| SharedString::from(what.to_string()));
                    el.tooltip(media_tip(cx.entity(), key.clone(), git)).on_hover(cx.listener(
                        move |shell, hovered: &bool, window, cx| {
                            shell.hover_media(key.0, key.1.clone(), *hovered, window, cx);
                        },
                    ))
                })
```

- [ ] **Step 5: Build, test and look**

Run: `cargo test -p mkrew-ui --lib -j 2`, then the bins build. Expected: PASS.
Smoke: point at a PNG row (`smoke.ps1 drag -Phase move -FromX .. -FromY ..` moves the pointer without pressing; if it presses, use `click` on an empty area first and then a `move`), wait 1 s, `shot`: the card with the image (longest side 240) and `w×h · size`; on a modified file the git status line.
Sweep over 10 image rows quickly (several `move`s 50 ms apart), then check the sandbox daemon log (under the sandbox's data folder printed by `start`, `logs/`): only the last hovered row was read.

- [ ] **Step 6: Commit**

```bash
git add crates/mkrew-ui/src
git -c user.email=tungnv975@gmail.com commit -m "feat(ui): hover card with the image of a media file in the Files tree"
```

---

### Task 9: SPEC, human checks, screenshots, full verify

**Files:**
- Modify: `docs/SPEC.md` (§12A Files :1414-1529; §13 shortcuts; §14 tokens)
- Modify: `docs/HUMAN_CHECKS.md` ("To verify" at :19, newest first at :24)
- Create: `docs/screenshots/m7-media-floating-dark.png`, `m7-media-floating-light.png`, `m7-media-pane-dark.png`, `m7-media-pane-light.png`, `m7-media-hover-dark.png`, `m7-media-hover-light.png`
- Modify: `docs/superpowers/specs/2026-12-01-files-media-preview-design.md` (Status: implemented)

- [ ] **Step 1: SPEC §12A, §13, §14**

After the "Markdown Split view" bullet of §12A, add a **Media preview** bullet (ADR 0122), one sentence per line, in user terms:
- Images (`png jpg jpeg webp gif bmp tif tiff ico`) and SVGs preview in Mkrew.
- Hovering a media row of the tree shows a card with the image (at most 240 px), its size in pixels and bytes, and its git status.
- A single click or Enter opens the floating preview over the workspace (80 % of the window, the scrim behind); it takes the keyboard; Esc, ✕ or a click outside closes it; ← / → step through the media files of its folder in tree order and stop at both ends.
- A double click or Alt+Enter opens a kept tab, as for any file.
- A media pane (in a tab, or floating) shows the image fitted (never enlarged), zooms 10-800 % (Ctrl+= / Ctrl+-, Ctrl+wheel around the pointer, the − % + buttons), toggles fit and actual size (0, a double click, ⤢), pans by dragging, and copies the image (Ctrl+C, ⧉).
- Transparent images show over a checkerboard.
- The floating preview's top strip drags like a pane's: the preview steps aside, a drop on a pane or the tab strip opens the file there and closes the preview, a release elsewhere brings it back; ⇲ or Ctrl+Enter opens it as a kept tab.
- An SVG offers "Edit source" (its text in the editor; Ctrl+Shift+V or "Show preview" goes back), kept with the tab layout.
- Over 64 MB, 100 megapixels or 16 384 px on a side: "Too large to preview" with Open in Zed; a broken file: "Cannot show this image."; a read error: "Cannot read this file." with Retry; a deleted file: "This file was removed." with Close.
- A file changed on disk is shown again; the old image stays until the new one is ready, and the zoom stays when the size is the same.
- It works in machine windows (the bytes come from that computer's daemon).
Change the "Files > 2 MB or binary" sentence of the Editor bullet (:1439-1440) to say that images and SVGs open in the media view.
§13: the five `media_*` rows (if Task 5 did not add them). §14: `media_checker_a` / `media_checker_b`, `MEDIA_CHECKER`, `FLOATING_PANE_FRACTION`, `MEDIA_THUMB_SIZE`, `MEDIA_HOVER_DELAY`, where the section lists tokens.

- [ ] **Step 2: Screenshots**

`powershell -File scripts/smoke.ps1 start -Theme dark`; prepare the images as in Task 4; take the floating preview (zoomed to 200 %), a media pane split next to a terminal, and the hover card: `smoke.ps1 shot -Out docs/screenshots/m7-media-<view>-dark.png`; `stop`; repeat with `-Theme light`.
Read every PNG and fix anything that looks off (alignment, contrast, a clipped header, a loud checkerboard) before going on.

- [ ] **Step 3: HUMAN_CHECKS**

At the top of "To verify":

```
### To verify - 2026-12-01 media preview in Files (ADR 0122)

Screenshots: docs/screenshots/m7-media-floating-dark.png, m7-media-floating-light.png, m7-media-pane-*.png, m7-media-hover-*.png

- [ ] Hover a PNG, a JPEG, a GIF and an SVG in the Files tree: the card shows each image, sharp and at most 240 px (dark and light).
- [ ] Click an image: the floating preview opens; Ctrl+=, Ctrl+wheel, dragging to pan, 0, ← / → and Esc behave; an animated GIF moves.
- [ ] Drag the preview's top strip onto the right half of a pane: the image opens there and the preview is gone; release it over the title bar instead: the preview comes back.
- [ ] Ctrl+C in the preview, then paste into Paint or a chat app: the image arrives.
- [ ] In a machine window, preview an image of the other computer.
- [ ] Ask an agent to overwrite a shown image: the new one appears without "Loading…".
```

- [ ] **Step 4: Full verify**

Run (omp shell): `sh scripts/verify.sh`
Expected: fmt check, clippy `-D warnings` and `cargo test --workspace` all green.
Fix every warning and failure, also unrelated flaky ones (AGENTS.md), and run again until green.
grep the branch diff for hex colors or pixel literals outside `theme.rs` and for `.hover(`, `.active(`, `.cursor_pointer()` outside `widgets.rs` / `pressable.rs` (mkrew-ui-design checklist); fix any hit.

- [ ] **Step 5: Commit**

```bash
git add docs/SPEC.md docs/HUMAN_CHECKS.md docs/screenshots/m7-media-*.png docs/superpowers/specs/2026-12-01-files-media-preview-design.md
git -c user.email=tungnv975@gmail.com commit -m "docs: media preview in SPEC, human checks and screenshots"
```
