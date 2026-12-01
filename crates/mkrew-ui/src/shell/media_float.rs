//! The floating media preview (SPEC §12A, ADR 0122): a click on an image in the Files tree
//! shows it in a pane-like panel over the workspace. Not a modal: its drag strip drops the
//! file on a pane or the tab strip, and `modal_open()` would refuse those drops.

use crate::shell::media_pane::{MediaPane, MediaSlot};
use crate::shell::pane_render::grip_parts;
use crate::*;
use mkrew_ui::media;
use std::time::{Duration, Instant};

/// A second click this soon after the preview opened belongs to the double click that opened it.
const DOUBLE_CLICK_TIME: Duration = Duration::from_millis(500);

/// The floating preview of one Space window.
pub(crate) struct Floating {
    pub(crate) host: HostId,
    pub(crate) project_id: Ulid,
    pub(crate) file: FileKey,
    /// Its drag strip is being dragged: it steps aside until the drag ends.
    pub(crate) dragging: bool,
    /// Where the keyboard goes back when it closes.
    pub(crate) back: Option<FocusHandle>,
    /// When it opened.
    pub(crate) opened: Instant,
}

impl Floating {
    pub(crate) fn slot(&self) -> MediaSlot {
        MediaSlot {
            project_id: self.project_id,
            file: self.file.clone(),
            floating: true,
        }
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
        let floating = Floating {
            host,
            project_id,
            file,
            dragging: false,
            back,
            opened: Instant::now(),
        };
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

    /// The click that opened the preview was the first of a double click: the second lands on
    /// the preview, which covers the tree row, so it asks for a kept tab (SPEC §6.1).
    fn second_click_of_opening(&self, event: &MouseDownEvent) -> bool {
        event.click_count >= 2
            && (self.floating.as_ref())
                .is_some_and(|floating| floating.opened.elapsed() < DOUBLE_CLICK_TIME)
    }

    /// ⇲ / Shift+Enter: a kept tab right after the active one.
    pub(crate) fn floating_to_pane(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(floating) = &self.floating else {
            return;
        };
        let (project_id, file) = (floating.project_id, floating.file.clone());
        self.close_floating(window, cx);
        self.open_document(
            project_id,
            file.clone(),
            None,
            documents::Place::NewTab,
            window,
            cx,
        );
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
        let floating = self
            .floating
            .as_ref()
            .filter(|floating| floating.host == host)?;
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
            .on_mouse_down_out(cx.listener(|shell, event: &MouseDownEvent, window, cx| {
                if shell.second_click_of_opening(event) {
                    shell.floating_to_pane(window, cx);
                } else {
                    shell.close_floating(window, cx);
                }
            }))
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
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(|shell, event: &MouseDownEvent, window, cx| {
                        if shell.second_click_of_opening(event) {
                            shell.floating_to_pane(window, cx);
                        }
                    }),
                )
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
        let name = slot
            .file
            .path
            .rsplit('/')
            .next()
            .unwrap_or(&slot.file.path)
            .to_owned();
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
                cx.new(|_| DragChip {
                    style,
                    accent,
                    title,
                    offset,
                })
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
