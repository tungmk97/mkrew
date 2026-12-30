# 0146 - Audio, video and PDF preview through the web view

- Date: 2026-12-29
- Status: accepted (amends ADR 0122; SPEC §12A)
- Protocol and migration: none.

## Context

ADR 0122 previews images and SVG only.
Its spec planned audio and video with `alhazen-core` and PDF with Pdfium, and neither was built.
The user expects a hover and a click to work on `mp3`, `mp4`, `wav` and `pdf` too.
Browser panes (ADR 0111) already ship the OS web view, which shows all of these.

## Decision

- `media::Kind::Page` marks the files the web view shows from a `file://` URL: `mp3 wav m4a ogg opus flac mp4 m4v webm mkv pdf avif`.
  `mov` and `aac` are left out: Edge downloads them instead.
- The view is the media pane of ADR 0122 with a `NativeView` as its body, owned by `MediaPane`, so closing the view ends the sound.
- The floating preview builds its page after `MEDIA_PLAY_DELAY`, so a double click still opens a tab.
- A tab's page turns `autoplay` off before the file loads; the floating preview plays at once.
- Browser panes and players in tabs hide while the floating preview is open, because a native view paints above GPUI.
- The hover card shows Explorer's thumbnail (`IShellItemImageFactory`), not a player.

## Consequences

- No new dependency and no larger installer.
- Windows only; other systems and machine windows say why, and offer the default app where the file is local.
- The PDF viewer keeps the keyboard after a click inside it and reports nothing, so Esc and Mkrew's shortcuts do not work there until a click outside.

## Rejected

- `alhazen-core`: 18 MB more in the exe and `nasm` on every build machine.
- `pdfium-render`: a second bundled library for what the web view does.
