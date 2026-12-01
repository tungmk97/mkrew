# 0122 - Media preview in Files

- Date: 2026-12-01
- Status: accepted (SPEC §7, §12A, §13, §14)
- Protocol: 65 (`fs.read_bytes`). Migration: none.

## Context

The Files view opens text and shows nothing useful for images and SVG.
The user wants to see them in a file leaf and in a floating pane.
The UI may run on another computer than the daemon, so it cannot read the file from its own disk.
The only file read the daemon offers, `fs.read`, returns text up to 2 MB.

## Decision

- **Bytes through the daemon.** `fs.read_bytes {project_id, worktree_task_id, path, offset, len}` returns `{data (base64), size, version}`.
  `len` is at most 8 MiB, else `invalid_request`; `version` is the size and modification time.
  The path rules are those of `fs.read`.
- **UI cache.** The UI decodes media itself into `RenderImage`s (gpui's asset cache never frees `Image` assets), keeps them LRU within 256 MiB (decoded pixels plus file bytes) and frees evicted ones with `drop_image`; shown entries stay.
- **Limits.** Over 64 MiB, 100 megapixels or a 16 384 px side: not decoded.
- **One viewer.** A file leaf shows media when its extension is an image, or an SVG whose leaf mode (`md`) is not `source`; the layout format is unchanged.
- **Floating pane.** It is drawn over the workspace with the scrim but is not a modal (`modal_open()` would refuse the drops of its drag strip); it hides while its strip is dragged and closes when the file lands.
- **SVG sharpness.** gpui rasterizes an SVG once at 2x; a zoom above that renders it again at the shown scale.
- **Floating pane keys.** Shift+Enter or the ⇲ button opens it as a kept tab (Ctrl/Cmd+Enter is Run task).
  Ctrl+W, Ctrl+Shift+W and Ctrl+Shift+X close only the preview; leaving the Terminals view, a reconnect or removing the workspace closes it too.
- **SVG source.** `ToggleFilePreview` (Ctrl+Shift+V) works in the editor and on an SVG image (it opens the source); the palette offers it on an SVG only.
- **Copy.** The clipboard gets a PNG for SVG, ICO and PNM (re-encoded off the UI thread); other formats copy as they are.
- **Motion.** The preview enters with the shared `appear` fade and rise over `motion::FAST`, none with reduce motion.
- **Zoom floor.** Zoom out stops at 10 %, or at the fit scale when that is lower, so it never enlarges an image.
- **Pan surface.** The media view's press-and-drag pan has no hover look (mkrew-ui-design rule 11 exemption, like resize grips).

## Consequences

- A large image costs several round trips of 8 MiB at most (1 MiB in a machine window, to keep the link free), and base64 adds a third to the bytes on the wire.
- An older UI sends no `fs.read_bytes`.
  `hello` requires an exact protocol match (65), so a machine window needs the same Mkrew version on the other computer.
- The UI holds at most 256 MiB of decoded media, plus whatever is shown.

## Rejected

- A binary frame kind: more plumbing for a 33 % saving.
- Reading this computer's disk directly: breaks machine windows and skips the daemon's path checks.
- A `Leaf::Media` variant: it changes the layout format.
