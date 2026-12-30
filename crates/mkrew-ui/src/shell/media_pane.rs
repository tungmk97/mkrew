//! The media view (SPEC §12A, ADR 0122): an image or SVG in a tab's pane or in the floating
//! preview, with its header, states, zoom and pan. `media_play.rs` has the body of audio,
//! video and PDF.

use crate::shell::media_play::Player;
use crate::*;
use gpui::{
    ClipboardItem, CursorStyle, ImageSource, MouseButton, MouseDownEvent, MouseMoveEvent,
    RenderImage, ScrollDelta, ScrollWheelEvent, img,
};
use mkrew_core::settings::MdMode;
use mkrew_ui::e2e_view::shot_of;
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
    /// The page of an audio, video or PDF file (`prepare_players`).
    pub(crate) player: Option<Player>,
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
            player: None,
        }
    }

    /// The image area's size, `None` until it has been laid out (zoom and pan divide by it).
    pub(crate) fn area_size(&self) -> Option<(f32, f32)> {
        let area = self.area.get();
        let size = (f32::from(area.size.width), f32::from(area.size.height));
        (size.0 > 0.0 && size.1 > 0.0).then_some(size)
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
        Failure::TooManyFrames {
            width,
            height,
            frames,
        } => format!("Too many frames to preview ({width}×{height}, more than {frames} frames)."),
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
        if let Some(floating) = &self.floating {
            let slot = floating.slot();
            if (self.media_panes.get(&slot)).is_some_and(|pane| pane.focus.is_focused(window)) {
                return Some(slot);
            }
        }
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
        if let Some(mut pane) = self.media_panes.remove(slot) {
            if let Some(player) = &mut pane.player {
                player.give_keys_back();
            }
            self.free_images(pane.svg.map(|(_, image)| image), window, cx);
        }
    }

    /// The ✕ of a media view: a tab's pane closes like a file pane, the floating preview
    /// closes itself.
    pub(crate) fn close_media(
        &mut self,
        slot: &MediaSlot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if slot.floating {
            self.close_floating(window, cx);
        } else {
            self.close_file_pane(slot.project_id, slot.file.clone(), window, cx);
        }
    }

    /// "Edit source" of the SVG in a media view: a tab pane switches its leaf, the floating
    /// preview gives way to a kept tab with the text.
    pub(crate) fn edit_svg_source(
        &mut self,
        slot: &MediaSlot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let MediaSlot {
            project_id,
            file,
            floating,
        } = slot.clone();
        if floating {
            self.close_floating(window, cx);
            self.open_document_as(
                project_id,
                file.clone(),
                None,
                documents::Place::NewTab,
                Some(MdMode::Source),
                window,
                cx,
            );
            // These two only matter when the file was already open (`Focus`): a new tab starts in Source.
            self.keep_leaf(project_id, &file, window, cx);
        }
        self.svg_source(project_id, &file, true, window, cx);
    }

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
        let mode = if source {
            MdMode::Source
        } else {
            MdMode::Preview
        };
        let write = (self.tabs.get_mut(&project_id))
            .and_then(|tabs| tabs.update_leaf(&key, |leaf| documents::set_leaf_mode(leaf, mode)));
        if let Some(write) = write {
            self.save_layout(project_id, write, window, cx);
        }
        self.sync_panes(window, cx);
        self.focus_file_pane(project_id, file, window, cx);
        cx.notify();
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
        let slot = MediaSlot {
            project_id,
            file: file.clone(),
            floating,
        };
        let pane = self.media_panes.get(&slot);
        let state = self.media.state(&slot.key());
        let ready = match state {
            Some(State::Ready(ready)) => Some(ready),
            _ => None,
        };
        let body = match state {
            _ if media::Kind::of(&file.path) == Some(media::Kind::Page) => {
                self.render_player(&slot, pane, theme, cx)
            }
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
            // The floating panel is round: its body follows the inside of the border.
            .when(floating, |el| {
                el.rounded(px(radius::PANEL - theme::BORDER_WIDTH))
            })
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
        pane: Option<&MediaPane>,
        _window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let facts = ready.map(|ready| {
            let size = size_label(ready.bytes.len() as u64);
            format!("{}×{} · {size}", ready.width, ready.height)
        });
        let close = icon_button(
            SharedString::from(format!("media-close-{}", slot.floating)),
            Icon::X,
            theme,
        )
        .tooltip(tooltip(
            theme,
            "Close",
            self.keymap.label(Command::CloseFileTab),
        ))
        .on_click({
            let slot = slot.clone();
            cx.listener(move |shell, _, window, cx| shell.close_media(&slot, window, cx))
        });
        div()
            .flex_none()
            .flex()
            // A narrow pane puts the actions on a second row instead of cutting them off.
            .flex_wrap()
            .justify_end()
            .items_center()
            .gap(px(space::S))
            .gap_y(px(space::XS))
            .px(px(space::L))
            .py(px(space::S))
            .child(match shot_of(&slot.file) {
                // A screenshot is named by its file; its run's folder says nothing here.
                Some((_, path)) => div()
                    .flex_1()
                    .min_w_0()
                    .overflow_hidden()
                    .whitespace_nowrap()
                    .text_ellipsis()
                    .text_size(font_size::BODY)
                    .text_color(rgb(theme.text))
                    .child(path.rsplit('/').next().unwrap_or(path).to_owned()),
                None => self.file_title(slot.project_id, &slot.file, theme),
            })
            .children(facts.map(|facts| {
                div()
                    .flex_none()
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_subtle))
                    .child(facts)
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .justify_end()
                    .gap(px(space::XS))
                    .children(ready.map(|ready| {
                        let natural = (ready.width as f32, ready.height as f32);
                        let zoom_button = |id: &str, icon, text: &'static str, command, zoom| {
                            icon_button(
                                SharedString::from(format!("{id}-{}", slot.floating)),
                                icon,
                                theme,
                            )
                            .tooltip(tooltip(theme, text, self.keymap.label(command)))
                            .on_click({
                                let slot = slot.clone();
                                cx.listener(move |shell, _, window, cx| {
                                    shell.zoom_media(&slot, zoom, window, cx);
                                })
                            })
                        };
                        let fit = pane.is_none_or(|pane| pane.view.is_fit());
                        let percent = (pane.and_then(|pane| Some((pane, pane.area_size()?)))).map(
                            |(pane, area)| {
                                format!("{}%", (pane.view.scale(natural, area) * 100.0).round())
                            },
                        );
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::XS))
                            .child(zoom_button(
                                "media-zoom-out",
                                Icon::ZoomOut,
                                "Zoom out",
                                Command::MediaZoomOut,
                                MediaZoom::Out,
                            ))
                            .children(percent.map(|percent| {
                                div()
                                    .flex_none()
                                    .text_size(font_size::META)
                                    .text_color(rgb(theme.text_subtle))
                                    .child(percent)
                            }))
                            .child(zoom_button(
                                "media-zoom-in",
                                Icon::ZoomIn,
                                "Zoom in",
                                Command::MediaZoomIn,
                                MediaZoom::In,
                            ))
                            .child(zoom_button(
                                "media-fit",
                                if fit {
                                    Icon::Maximize2
                                } else {
                                    Icon::Minimize2
                                },
                                if fit { "Actual size" } else { "Fit" },
                                Command::MediaFitToggle,
                                MediaZoom::Fit,
                            ))
                            .child(
                                icon_button(
                                    SharedString::from(format!("media-copy-{}", slot.floating)),
                                    Icon::Copy,
                                    theme,
                                )
                                .tooltip(tooltip(
                                    theme,
                                    "Copy image",
                                    self.keymap.label(Command::MediaCopy),
                                ))
                                .on_click({
                                    let slot = slot.clone();
                                    cx.listener(move |shell, _, window, cx| {
                                        shell.copy_media(&slot, window, cx);
                                    })
                                }),
                            )
                    }))
                    .children(
                        (media::Kind::of(&slot.file.path) == Some(media::Kind::Svg)).then(|| {
                            icon_button(
                                SharedString::from(format!("media-edit-source-{}", slot.floating)),
                                Icon::FileCode,
                                theme,
                            )
                            .tooltip(tooltip(
                                theme,
                                "Edit source",
                                self.keymap.label(Command::ToggleFilePreview),
                            ))
                            .on_click({
                                let slot = slot.clone();
                                cx.listener(move |shell, _, window, cx| {
                                    shell.edit_svg_source(&slot, window, cx);
                                })
                            })
                        }),
                    )
                    .children((slot.floating && shot_of(&slot.file).is_none()).then(|| {
                        icon_button("media-open-pane", Icon::AppWindow, theme)
                            .tooltip(tooltip(
                                theme,
                                "Open as a pane",
                                self.keymap.label(Command::MediaOpenAsPane),
                            ))
                            .on_click(cx.listener(|shell, _, window, cx| {
                                shell.floating_to_pane(window, cx);
                            }))
                    }))
                    .child(close),
            )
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
            Failure::Read(error) | Failure::Decode(error) => {
                Some(SharedString::from(error.clone()))
            }
            _ => None,
        };
        let shown = message(theme, None, failure_sentence(failure).into(), detail).flex_1();
        let (project_id, file) = (slot.project_id, slot.file.clone());
        // Zed opens files of the workspace; a screenshot is none.
        let shot = shot_of(&slot.file).is_some();
        let action = match failure {
            Failure::Removed => button("media-removed-close", "Close", theme, true).on_click({
                let slot = slot.clone();
                cx.listener(move |shell, _, window, cx| shell.close_media(&slot, window, cx))
            }),
            Failure::Read(_) => button("media-retry", "Retry", theme, true).on_click(cx.listener(
                move |shell, _, window, cx| shell.retry_media(project_id, &file, window, cx),
            )),
            Failure::TooLarge(_)
            | Failure::TooManyPixels { .. }
            | Failure::TooManyFrames { .. }
            | Failure::Decode(_)
                if shot =>
            {
                return shown.into_any_element();
            }
            Failure::TooLarge(_)
            | Failure::TooManyPixels { .. }
            | Failure::TooManyFrames { .. }
            | Failure::Decode(_) => button(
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
        cx: &mut Context<'_, Self>,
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
        let checker = !matches!(
            ready.format,
            gpui::ImageFormat::Jpeg | gpui::ImageFormat::Bmp
        );
        let (a, b) = (theme.media_checker_a, theme.media_checker_b);
        let id = SharedString::from(format!("media-{}-{}", slot.floating, slot.file.path));
        div()
            .id(id.clone())
            .relative()
            .flex_1()
            .min_h_0()
            .m(px(space::L))
            .overflow_hidden()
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
            .on_mouse_up_out(MouseButton::Left, {
                let slot = slot.clone();
                cx.listener(move |shell, _, _, _| {
                    if let Some(pane) = shell.media_panes.get_mut(&slot) {
                        pane.panning = None;
                    }
                })
            })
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
                        .when(checker, |el| {
                            el.child(checkerboard(a, b).absolute().size_full())
                        })
                        // `.id` makes an animated GIF play (gpui animates stateful images only).
                        .child(
                            img(ImageSource::Render(image))
                                .id(id)
                                .absolute()
                                .size_full(),
                        ),
                )
            })
            .into_any_element()
    }
}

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
        let Some(area) = pane.area_size() else {
            return;
        };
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
        let Some(area) = pane.area_size() else {
            return;
        };
        let lines = match event.delta {
            ScrollDelta::Lines(lines) => lines.y,
            // A touchpad: pixels per line.
            ScrollDelta::Pixels(pixels) => f32::from(pixels.y) / media::WHEEL_PIXELS_PER_LINE,
        };
        let origin = pane.area.get().origin;
        let at = (
            f32::from(event.position.x - origin.x),
            f32::from(event.position.y - origin.y),
        );
        pane.view.wheel(lines, at, natural, area);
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
        let Some(area) = pane.area_size() else {
            return;
        };
        // Only a press on this element starts a pan; a drag from elsewhere never arms it.
        let Some(from) = pane.panning else {
            return;
        };
        pane.panning = Some(to);
        let delta = (f32::from(to.x - from.x), f32::from(to.y - from.y));
        pane.view.pan_by(delta, natural, area);
        cx.notify();
    }

    pub(crate) fn copy_media(
        &mut self,
        slot: &MediaSlot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(State::Ready(ready)) = self.media.state(&slot.key()) else {
            return;
        };
        if !media::copies_as_png(ready.format) {
            let image = gpui::Image::from_bytes(ready.format, ready.bytes.to_vec());
            cx.write_to_clipboard(ClipboardItem::new_image(&image));
            self.toast_info("Copied", cx);
            return;
        }
        // gpui's clipboard cannot hold this format (it would only be emptied): copy a PNG.
        let format = ready.format;
        let bytes = Arc::clone(&ready.bytes);
        let current = (self.media_panes.get(slot))
            .and_then(|pane| pane.svg.as_ref())
            .map_or_else(|| Arc::clone(&ready.image), |(_, image)| Arc::clone(image));
        let task = cx.background_executor().spawn(async move {
            if format == gpui::ImageFormat::Svg {
                let size = current.size(0);
                let pixels = current.as_bytes(0).unwrap_or_default();
                media::png_of_bgra(size.width.0 as u32, size.height.0 as u32, pixels)
            } else {
                media::png_of_file(&bytes)
            }
        });
        cx.spawn_in(window, async move |this, cx| {
            let png = task.await;
            let _ = Shell::answer(&this, cx, |shell, _, cx| match png {
                Ok(png) => {
                    let image = gpui::Image::from_bytes(gpui::ImageFormat::Png, png);
                    cx.write_to_clipboard(ClipboardItem::new_image(&image));
                    shell.toast_info("Copied", cx);
                }
                Err(error) => shell.toast_error(format!("Could not copy the image: {error}"), cx),
            });
        })
        .detach();
    }

    /// gpui drew the SVG once at 2x its size: above that it is drawn again at the scale shown.
    pub(crate) fn sharpen_svg(
        &mut self,
        slot: &MediaSlot,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(State::Ready(ready)) = self.media.state(&slot.key()) else {
            return;
        };
        if ready.format != gpui::ImageFormat::Svg {
            return;
        }
        let natural = (ready.width as f32, ready.height as f32);
        let source = Arc::clone(&ready.bytes);
        let bytes = Arc::clone(&source);
        let Some(pane) = self.media_panes.get_mut(slot) else {
            return;
        };
        let Some(area) = pane.area_size() else {
            return;
        };
        // Longer side at most `SVG_RENDER_MAX_SIDE`; a scale above that is not asked for again.
        let cap = media::SVG_RENDER_MAX_SIDE / natural.0.max(natural.1).max(1.0);
        let shown = (pane.view.scale(natural, area) * window.scale_factor()).min(cap);
        let have = pane.svg.as_ref().map_or(2.0, |(scale, _)| *scale);
        if shown <= have || pane.svg_pending {
            return;
        }
        let want = shown.ceil().min(cap);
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
                // The file changed while rendering: this render is of old bytes.
                let current = matches!(
                    shell.media.state(&slot.key()),
                    Some(State::Ready(ready)) if Arc::ptr_eq(&ready.bytes, &source)
                );
                let Some(pane) = shell.media_panes.get_mut(&slot) else {
                    if let Ok(image) = rendered {
                        cx.drop_image(image, Some(window));
                    }
                    return;
                };
                pane.svg_pending = false;
                match rendered {
                    Ok(image) if current => {
                        if let Some((_, old)) = pane.svg.replace((want, image)) {
                            cx.drop_image(old, Some(window));
                        }
                        cx.notify();
                    }
                    Ok(image) => cx.drop_image(image, Some(window)),
                    Err(error) => {
                        tracing::warn!(path = %slot.file.path, "svg render failed: {error:#}");
                        return;
                    }
                }
                // Zoomed again while rendering, or reloaded meanwhile: render again if needed.
                shell.sharpen_svg(&slot, window, cx);
            });
        })
        .detach();
    }
}

/// Two-colour squares of `MEDIA_CHECKER` px behind the image: only the squares inside the
/// content mask are painted (the zoomed image may be far larger than the view), counted from
/// the image rect's origin so the pattern stays put while panning.
fn checkerboard(a: u32, b: u32) -> gpui::Canvas<()> {
    canvas(
        |_, _, _| (),
        move |bounds, (), window, _| {
            window.paint_quad(gpui::fill(bounds, rgb(a)));
            let side = theme::MEDIA_CHECKER;
            let shown = window.content_mask().bounds;
            let span = |start: Pixels, len: Pixels, from: Pixels, to: Pixels| {
                media::visible_squares(
                    f32::from(start),
                    f32::from(len),
                    (f32::from(from), f32::from(to)),
                    side,
                )
            };
            let cols = span(
                bounds.origin.x,
                bounds.size.width,
                shown.left(),
                shown.right(),
            );
            let rows = span(
                bounds.origin.y,
                bounds.size.height,
                shown.top(),
                shown.bottom(),
            );
            for row in rows {
                // Squares of the second colour sit where column and row have the same parity.
                let first = cols.start + (cols.start + row) % 2;
                for col in (first..cols.end).step_by(2) {
                    let origin =
                        bounds.origin + point(px(col as f32 * side), px(row as f32 * side));
                    let cell = Bounds::new(origin, size(px(side), px(side)));
                    window.paint_quad(gpui::fill(cell.intersect(&bounds), rgb(b)));
                }
            }
        },
    )
}
