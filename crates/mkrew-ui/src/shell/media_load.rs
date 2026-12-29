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
        if Kind::of(&file.path) == Some(Kind::Page) {
            return;
        }
        let key = (project_id, file.clone());
        match self.media.want(&key) {
            Want::Nothing => {}
            Want::Read => self.start_read(key, window, cx),
            Want::Check => self.check_media(key, window, cx),
        }
    }

    /// The first chunk of a whole read: 1 MiB in a machine window, else 8 MiB.
    fn start_read(&mut self, key: media::Key, window: &mut Window, cx: &mut Context<'_, Self>) {
        let read = Read::new(media::chunk_len(self.machine_name().is_some()));
        let first = read.first();
        self.read_media(key, read, first, window, cx);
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

    /// The media drawn now: the media leaves of the visible tabs, the floating preview and
    /// the hovered tree row (its card) when it is media (a text card reads on its own).
    pub(crate) fn media_shown(&self) -> Vec<media::Key> {
        let mut shown: Vec<_> = (self.visible_files().into_iter())
            .filter(|(_, file, md)| media::shows_media(&file.path, *md))
            .map(|(project, file, _)| (project, file))
            .collect();
        shown.extend(
            (self.floating.as_ref()).map(|floating| (floating.project_id, floating.file.clone())),
        );
        shown.extend(self.e2e_shots_shown());
        shown.extend((self.media_hover_shown()).filter(|(_, file)| Kind::of(&file.path).is_some()));
        shown
    }

    /// The hovered tree row, while its tree is on screen (a row scrolled out or a panel
    /// closed never gets its hover end).
    pub(crate) fn media_hover_shown(&self) -> Option<media::Key> {
        (self.media_hover.clone()).filter(|(project, _)| {
            (self.space_of(*project))
                .is_some_and(|space| self.file_tree_shown(HostId::Space(space)))
        })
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

    pub(crate) fn bytes_params(key: &media::Key, (offset, len): (u64, u32)) -> FsReadBytesParams {
        FsReadBytesParams {
            project_id: key.0,
            worktree_task_id: key.1.task,
            path: key.1.path.clone(),
            offset,
            len,
        }
    }

    /// The request for a part of `key`: a file of the workspace, or a screenshot of an E2E run.
    fn bytes_request(key: &media::Key, (offset, len): (u64, u32)) -> Request {
        match mkrew_ui::e2e_view::shot_of(&key.1) {
            Some((run, path)) => Request::E2eFile(mkrew_protocol::E2eFileParams {
                target: mkrew_protocol::E2eTarget {
                    project_id: key.0,
                    worktree_task_id: key.1.task,
                },
                run: run.to_owned(),
                path: path.to_owned(),
                offset,
                len,
            }),
            None => Request::FsReadBytes(Self::bytes_params(key, (offset, len))),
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
        let call = connection.call::<FsBytes>(Self::bytes_request(&key, at));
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
        let call = connection.call::<FsBytes>(Self::bytes_request(&key, (0, 0)));
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| match got {
                Ok(got) => {
                    if shell.media.checked(&key, &got.version) == Want::Read {
                        shell.start_read(key, window, cx);
                    } else {
                        shell.reask_media(key, window, cx);
                    }
                }
                // Only a file that is gone replaces the image; any other error keeps it and
                // it is checked again after the next change or connection.
                Err(error) => match Failure::of_error(error) {
                    Failure::Removed => shell.media_failed(key, Failure::Removed, window, cx),
                    _ => shell.media.check_failed(&key),
                },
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
            let size = media::check_size(&bytes, kind, media::MAX_PIXELS)?;
            let source = gpui::Image::from_bytes(format, bytes);
            let image = source
                .to_image_data(svg)
                .map_err(|error| Failure::Decode(format!("{error:#}")))?;
            let bytes: Arc<[u8]> = source.bytes.into();
            Ok::<_, Failure>((format, size, bytes, image))
        });
        cx.spawn_in(window, async move |this, cx| {
            let decoded = task.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| match decoded {
                Ok((format, size, bytes, image)) => {
                    let frame = image.size(0);
                    let side = |pixels: gpui::DevicePixels| u32::try_from(pixels.0).unwrap_or(0);
                    // An SVG has no header size: gpui drew it at twice its own size.
                    // ponytail: gpui caps that raster at 8192 px, so an SVG over 4096 px is
                    // sized wrong; the parsed tree has the exact size, but `ParsedSvg` hides it
                    // and reading it needs a direct `usvg` dependency.
                    let (width, height) =
                        size.unwrap_or_else(|| (side(frame.width) / 2, side(frame.height) / 2));
                    let pixels: u64 = (0..image.frame_count())
                        .map(|i| image.as_bytes(i).map_or(0, |b| b.len() as u64))
                        .sum();
                    let cost = pixels + bytes.len() as u64;
                    let ready = Ready {
                        image,
                        bytes,
                        format,
                        version,
                        width,
                        height,
                        cost,
                    };
                    let keep = shell.media_shown();
                    let freed = shell.media.ready(key.clone(), ready, &keep);
                    shell.free_images(freed, window, cx);
                    shell.media_resized(&key, (width, height), window, cx);
                    cx.notify();
                    shell.reask_media(key, window, cx);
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
        let freed = self.media.failed(key.clone(), failure);
        self.free_images(freed, window, cx);
        cx.notify();
        self.reask_media(key, window, cx);
    }

    /// A change that landed while `key` was read or checked is recorded, not acted on:
    /// ask again when it is still shown (`want` says nothing when nothing is due, so this
    /// ends).
    fn reask_media(&mut self, key: media::Key, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.media_shown().contains(&key) {
            self.want_media(key.0, &key.1, window, cx);
        }
    }

    /// A new decode of `key`: views whose image changed size start at fit (same size: they
    /// keep zoom and pan); a sharper SVG render is made again for the new bytes.
    fn media_resized(
        &mut self,
        key: &media::Key,
        size: (u32, u32),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let slots: Vec<_> = (self.media_panes.keys())
            .filter(|slot| slot.project_id == key.0 && slot.file == key.1)
            .cloned()
            .collect();
        for slot in slots {
            if let Some(pane) = self.media_panes.get_mut(&slot) {
                if pane.size != Some(size) {
                    pane.view = media::View::default();
                    pane.size = Some(size);
                }
                // The sharper render is of the old bytes.
                if let Some((_, old)) = pane.svg.take() {
                    cx.drop_image(old, Some(window));
                }
            }
            self.sharpen_svg(&slot, window, cx);
        }
    }
}
