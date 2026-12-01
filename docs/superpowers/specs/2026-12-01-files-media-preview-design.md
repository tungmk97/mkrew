# Files media preview (part 1: foundation and images) - Design

- Date: 2026-12-01
- Status: implemented (2026-12-02); approved by the user (2026-12-01) and corrected from the plan's code survey (sections 4, 5 and 10) and from review. Plan: `docs/superpowers/plans/2026-12-01-files-media-preview.md`.
- ADR: next free number when the plan starts (0122 at the time of writing; re-check `docs/decisions/` first).
- Protocol: 64 -> 65 (`fs.read_bytes`). Migration: none.
- SPEC sections to update with the implementation: §12A (Files), §7 (protocol), §14 (new theme tokens), §13 (new commands).

## 1. Problem

The Files tree opens every file in the text editor.
An image shows "This is a binary file." and can only be opened in Zed.
The user wants media files previewed inside Mkrew:

- Hover a file in the tree: a small preview.
- Click it: a floating preview over the current workspace, styled like a pane, not a new OS window.
- The floating preview closes, zooms and offers other basic actions.
- It has the pane's top drag strip: hovering shows the grip, dragging it drops the file onto a pane or the tab strip like dragging a pane today.

The user wants images, PDF, audio (mp3) and video (mp4).

## 2. Decomposition

The work is four parts, each with its own spec, plan and branch.
Order (chosen by the user): 1, then 3, then 2.

| Part | Scope | Status |
|---|---|---|
| 1 | Foundation and images: `fs.read_bytes`, `MediaCache`, floating pane, hover card, media pane in a tab, image and SVG viewer | This spec |
| 3 | Audio and video with `alhazen-core` (section 8 holds the spike's findings) | Spike done; spec later |
| 2 | PDF with `pdfium-render` and a bundled Pdfium library | Spec later |

Part 1 builds every shared piece; parts 2 and 3 add a `media::Kind` and a renderer to the same floating pane, media pane, cache and drag strip.

## 3. Evidence

- `gpui-pre 0.3.7` `ImageFormat`: Png, Jpeg, Webp, Gif, Svg, Bmp, Tiff, Ico, Pnm; `img()` draws them all.
- `fs.read` returns text up to 2 MB; binary files come with `content: None` (`mkrew-protocol/src/files.rs` `FsContent`).
- Bytes already travel as base64 through `message.rs` `base64_bytes` (`attachment.save` carries up to 10 MiB); a frame is capped at `MAX_FRAME_LEN` = 16 MiB.
- Machine windows (ADR 0089) speak §7 over `ssh <host> mk proxy`; `local_only()` refuses reads of this computer's disk there, so media must come through the daemon.
- A tree row already drags as `DraggedPath`, which panes and the tab strip accept (`shell/pane_drop.rs`).
- The pane frame, header and drag strip live in `shell/pane_render.rs`; `PANE_GRIP_*` tokens size the strip.
- `diagram_dialog.rs` shows an image in a modal with `modal_shade`; the floating pane follows its focus and Esc handling but draws a pane frame instead of a dialog.

## 4. Behavior (part 1)

### 4.1 Kinds

`media::Kind::of(path)` by extension, case-insensitive:

- `Image`: `png jpg jpeg webp gif bmp tif tiff ico`.
  An animated GIF plays as gpui's `img()` draws it.
- `Svg`: `svg`.
- `Pdf`, `Audio`, `Video` exist for parts 2 and 3 and are off in part 1 (those files keep today's behavior).
- Anything else is not media and keeps today's behavior.

### 4.2 Files tree

| Action | Result |
|---|---|
| Hover a media row about 0.5 s | A tooltip with the image (longest side 240 px) and a META line `w×h · size`; a 240 px placeholder while loading; on failure the file name and one line saying why |
| Single click or Enter | Opens the floating pane, which takes the keyboard (Esc gives it back to the tree); no preview tab is opened or replaced |
| Double click or Alt+Enter | Opens a kept media pane like any file (a file already open focuses its pane) |
| Drag the row onto a pane | Opens a media pane at that edge, as today |

### 4.3 Floating pane

- At most one per Space window; opening another media file replaces its content.
- It is drawn in the Space window over the workspace, 0.8 of the window (`FLOATING_PANE_FRACTION`), over the existing `scrim`.
- It is not a modal: `modal_open()` refuses every drop on panes and the tab strip, which would break its drag strip.
- It uses the pane frame of `pane_render.rs`: the file pane's breadcrumb header and the top drag strip (`PANE_GRIP_*`).
- It takes the keyboard when it opens and gives it back where it was when it closes.
- A click on a file that already has a pane in a tab still opens the floating pane.

| Input | Result |
|---|---|
| `Esc`, ✕, click outside | Closes |
| `media_zoom_in` / `media_zoom_out` (Ctrl+= / Ctrl+-; Cmd on macOS), Ctrl+wheel | Zoom in steps between 10 % and 800 %; the wheel zooms around the pointer |
| `media_fit_toggle` (`0`), double click on the image | Fit to the view, or 100 % |
| Drag on the image | Pans while the image is larger than the view; the pan is clamped to the image |
| `←` / `→` | The previous or next media file of the same folder in tree order; stops at both ends (no wrap); the zoom resets to fit |
| `media_copy` (Ctrl+C), ⧉ | Copies the image to the clipboard; toast "Copied" |
| `media_open_as_pane` (Shift+Enter; Ctrl/Cmd+Enter is RunTask), ⇲ | Opens a kept media pane right after the active tab and closes the floating pane |
| "Edit source" (SVG only) | Closes the floating pane and opens the SVG in a kept tab in the editor (its leaf mode `md` becomes `source`); Ctrl+Shift+V or "Show preview" in the editor goes back to the image |
| Drag the top strip | The floating pane hides; a drop on a pane or the tab strip opens the file there and closes it; a release anywhere else shows it again |

The `media_*` names are `Command`s in the keymap with a media context (like the "File pane only" commands), so they are remappable and listed in the palette while a media view has the keyboard.
`←` / `→`, `Esc`, pan and Ctrl+wheel are handled inside the view, like the editor's own keys.

### 4.4 Media pane in a tab

- A media file dropped or opened as a pane is a normal file leaf (`{"file": "..."}` in the tab layout); the viewer is chosen when it is drawn: an image always, an SVG unless its leaf mode `md` is `source`, so the layout format does not change.
- It has the same header and the same zoom, fit, pan and copy actions as the floating pane, without `←` / `→` and without "Open as pane".
- It restores after a restart like any file pane.

## 5. Data flow

### 5.1 Daemon: `fs.read_bytes`

- Params: `{project_id, worktree_task_id, path, offset: u64, len: u32}`.
- Result: `{data (base64), size: u64, version: String}`.
- `version` is the file's size and modification time: cheaper than hashing the file and enough to notice a change between chunks.
- Path checks are `file_target()`, shared with `fs.read` and `fs.write` (project or worktree relative, not in `.git`, the absolute notes folder allowed).
- The read runs in `spawn_blocking`.
- `len` above 8 MiB is refused with `InvalidRequest` (the code for malformed params; 8 MiB is about 10.7 MiB of base64, under the 16 MiB frame cap).
- `offset + len` past the end returns the shorter tail; `offset == size` returns empty `data`.

### 5.2 UI: `MediaCache`

- Pure logic in the `mkrew-ui` library (`media.rs`), tested without gpui.
- Key: `(project_id, FileKey)`; value: the decoded `Arc<RenderImage>`, the file bytes, `version`, `w×h`.
- The UI decodes images itself (`Image::to_image_data` on the background executor) instead of gpui's `img(Arc<Image>)` asset path, because gpui's asset cache never frees an `Image`; an evicted or replaced image is freed with `drop_image`.
- LRU with a 256 MiB budget of decoded pixels plus file bytes; shown entries are never evicted; the hover card and the floating pane share entries, so a click after a hover reads nothing.
- Reading: chunks of 8 MiB from offset 0; when `version` changes between chunks the read starts over, and fails after 3 tries.
- Limits, checked before decoding:
  - A file over 64 MiB stops after the first chunk (it carries `size`).
  - An image over 100 megapixels or with a side over 16 384 px is not decoded (decoding would take gigabytes).
  - Both show "Too large to preview (<size>)." with "Open in Zed".
- `w×h` comes from `image::ImageReader::with_guessed_format().into_dimensions()` (header only) on the background executor.
  The `image` dependency declares the jpeg, webp, gif, tiff, ico and pnm features; gpui 0.3.7 already enables them, so the build does not grow.
- An SVG is rasterized by gpui once at twice its size; a zoom above that renders it again at the shown scale with `svg_renderer().render_single_frame` and frees the previous render.
- A hover read starts after the hover delay and stops after the chunk in flight when the pointer leaves the row.

### 5.3 Changes on disk

- `git.changed` of a folder marks its cached files stale; a shown one is checked with a `len` 0 read (version only) and read again only when the version changed, keeping the old image until the new one is decoded, and zoom and pan when its size in pixels is unchanged.
- A removed file shows "This file was removed." with Close, as the file pane does.

## 6. States and look

| State | Shown |
|---|---|
| Loading | "Loading…" (the file pane's `message`) |
| Read failed (connection lost, worktree gone) | "Cannot read this file." with Retry |
| Removed | "This file was removed." with Close |
| Too large | "Too large to preview (<size>)." with "Open in Zed" |
| Decode failed (broken file, wrong extension) | "Cannot show this image." with "Open in Zed" |

- Header: the file pane's breadcrumb, then META `text_subtle` `w×h · size`, then `− <zoom %> +`, then icon buttons ⤢, ⧉, "Edit source" (SVG only), ⇲ (floating only), ✕.
  Every button is a `widgets.rs` widget with a tooltip naming its keys and a focus ring.
- View: the sunken `surface`, the image centered with a 16 px inset.
  A transparent image draws over an 8 px checkerboard of two new theme tokens with dark and light values.
- The floating pane enters with the shared `appear` fade and rise over `motion::FAST`; none with reduce-motion.
- Hover card: 240 px image plus 16 px padding per side fits `TOOLTIP_MAX_WIDTH` (280 px).
- "Open in Zed" in a machine window shows the existing `local_only` toast.

## 7. Tests

The repo has no gpui UI test harness, so logic sits in pure modules with unit tests and the UI is checked in the smoke sandbox.
No test touches the network or a real agent.

| Layer | Where | Checks |
|---|---|---|
| Protocol | `mkrew-protocol/src/message/tests.rs` | `fs.read_bytes` `data` is base64 on the wire; `PROTOCOL_VERSION` is 65 |
| Daemon read | `mkrew-daemon/src/files.rs` | Chunk bounds (short tail, empty at `size`); `version` changes when the file changes |
| Daemon end to end | `mkrew-daemon/tests/daemon/` | A real image read in several chunks equals the file; refuses `len` over 8 MiB, a path outside the project and a path in `.git`; a worktree file and an absolute notes file read |
| Kinds | `mkrew-ui/src/media.rs` | `Kind::of` for upper and lower case, no extension, `.md` |
| Cache | same | LRU eviction at the budget; restart on a `version` change and failure after 3; stop after the first chunk over 64 MiB; the pixel and side limits with small PNG and JPEG images made in the test |
| Zoom and pan | same | Clamped to 10-800 %; fit/100 % toggle; wheel zoom keeps the point under the pointer; pan clamped |
| Folder stepping | same | Tree order, non-media skipped, stops at both ends |
| Keymap and palette | `keymap.rs`, `palette/tests.rs` | The `media_*` commands have default keys without conflicts and are listed only while a media view has the keyboard |
| UI | `scripts/smoke.ps1` | Hover, click, zoom, drag into a tab, SVG and "Edit source", a removed image; screenshots of the floating pane, the media pane and the hover card in dark and light into `docs/screenshots/` |

Before each commit: `cargo fmt --check`, clippy with `-D warnings`, `cargo test --workspace -j 2`.

## 8. Spike findings for part 3 (audio and video)

Throwaway spike in `.worktrees/spike-av/` (2026-12-01): `alhazen-core` 0.7.3 in a `gpui-pre 0.3.7` window, Windows 11, release build.

| Measure | Result |
|---|---|
| Frames shown (1080p H.264 30 fps + AAC) | 30 per second; 3 dropped, all in the first second |
| Paint average / worst | 0.2-0.6 ms / 1-3.6 ms |
| Memory at 5 s and 60 s | 328 -> 322 MB and 384 -> 383 MB; 1700 images built, 1699 freed |
| Decoder | Media Foundation, GPU conversion |
| Seek to playing again | 140-370 ms |
| mp3 | 74 MB; the position follows the audio clock at 1.00 s per second; the cover shows |
| Exe size | +18.3 MB (27.6 MB against a 9.3 MB gpui-only binary, no LTO or strip) |

Facts and constraints part 3 must design for:

- `alhazen-gpui` targets gpui 0.2.2 and cannot be used; a custom element of about 100 lines works.
- Per frame: `RenderImage::new(vec![image::Frame::new(RgbaImage::from_raw(w, h, bgra))])` (gpui keeps BGRA in its nominally RGBA buffer, no swizzle), drawn with `window.paint_image` in a `canvas`, the previous frame freed with `window.drop_image`.
- `Player::open` must run on a worker thread: on the main thread its `CoInitializeEx(MTA)` makes gpui's `OleInitialize` fail with `0x80010106`; open also takes 100-590 ms.
- Repaint on `PlayerEvent::FrameReady` while paused; throttle an audio-only view to about 4 Hz (100 Hz re-renders cost 6-15 % of a core).
- `img(..).size_full()` stretches a cover; `.h_full()` in a centering div keeps its ratio.
- `native` (MP4 demuxer, MP3 reader) pulls `rav1d`, which needs `nasm` on `PATH` on x86-64 for every build machine, CI and release workflow included (installed on this machine with scoop on 2026-12-01).
- One unexplained dip to about 25 fps after a seek in the first run did not recur; part 3 re-measures it.
- Audio output was confirmed by the output's frame counter, not by ear.
- Machine windows: local files play from disk; a machine window copies the file to a temporary folder through `fs.read_bytes` (with progress, up to about 200 MB), larger files say to open them on that computer.

## 9. Not in part 1

- PDF, audio and video (parts 2 and 3).
- Previews outside the Files tree (chat path pills, terminal links, Search hits).
- Rotate, flip, crop, slideshow, EXIF.

## 10. Checks done while planning

- gpui shows a tooltip after 500 ms and its builder returns an `AnyView`, so the hover card is a view; the row is read after 400 ms.
- gpui never re-rasterizes an SVG (2x, capped at 8192 px): handled in section 5.2.
- gpui has no drag-end callback: the floating pane is skipped while its own drag is active (`cx.has_active_drag()`), so a release that lands nowhere shows it again; a drop that lands closes it in `drop_leaf`.
- The extra `image` features are already compiled in through gpui.
