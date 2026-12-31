//! The right panel of a Space window as a child view, embedded `cached`: a pane printing or the
//! running arc turning does not lay it out again. Like `SidebarView` it renders again whenever
//! the `Shell` notifies, the window refreshes, its width changes or something inside it scrolls.

use gpui::WeakEntity;

use crate::*;
use shell::cached_view;

pub(crate) struct RightPanelView {
    shell: WeakEntity<Shell>,
}

impl RightPanelView {
    pub(crate) fn new(shell: WeakEntity<Shell>, cx: &mut Context<'_, Self>) -> Self {
        if let Some(entity) = shell.upgrade() {
            cx.observe(&entity, |_, _, cx| cx.notify()).detach();
        }
        cached_view::track(cx);
        Self { shell }
    }
}

impl Render for RightPanelView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let view = cx.entity_id();
        // It records its own menu anchors (the Shell frame start keeps them: this view is cached).
        cx.global::<MenuAnchors>()
            .clear_panel(window.window_handle().window_id());
        let theme = cx.theme().clone();
        let now = status::now_ms();
        self.shell
            .update(cx, |shell, cx| {
                shell.forget_typing_of(view);
                (shell.workspace_in(window))
                    .map(|project| shell.render_right_panel(project, now, &theme, window, cx))
            })
            .ok()
            .flatten()
            .unwrap_or_else(|| gpui::Empty.into_any_element())
    }
}
