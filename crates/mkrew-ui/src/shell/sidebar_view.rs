//! The sidebar as a child view of the [`Shell`], embedded `cached`: GPUI re-renders a view
//! whose child notified (a terminal pane printing), so without this every output frame laid
//! out the whole sidebar again. It renders again only when the Shell notifies (its state
//! changed), the status tick turns its running arcs (`ChromeTick`) or the window refreshes
//! (focus, theme, resize).

use gpui::WeakEntity;

use crate::*;
use shell::cached_view;
use shell::chrome_tick::ChromeTick;

pub(crate) struct SidebarView {
    shell: WeakEntity<Shell>,
}

impl SidebarView {
    pub(crate) fn new(
        shell: WeakEntity<Shell>,
        chrome: &Entity<ChromeTick>,
        cx: &mut Context<'_, Self>,
    ) -> Self {
        if let Some(entity) = shell.upgrade() {
            cx.observe(&entity, |_, _, cx| cx.notify()).detach();
        }
        cx.observe(chrome, |_, _, cx| cx.notify()).detach();
        cached_view::track(cx);
        Self { shell }
    }
}

impl Render for SidebarView {
    fn render(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        let theme = cx.theme().clone();
        let now = status::now_ms();
        // It records its own menu anchors (the Shell frame start keeps them: this view is cached).
        cx.global::<MenuAnchors>().clear_sidebar();
        let view = cx.entity_id();
        let (id, content) = self
            .shell
            .update(cx, |shell, cx| {
                shell.forget_typing_of(view);
                if shell.sidebar_layout.compact() {
                    let rail = shell.render_compact_sidebar(now, &theme, window, cx);
                    ("sidebar-rail", rail.into_any_element())
                } else {
                    let full = shell.render_sidebar(now, &theme, window, cx);
                    ("sidebar-full", full.into_any_element())
                }
            })
            .unwrap_or_else(|_| ("sidebar-gone", gpui::Empty.into_any_element()));
        // Its width changes in one step (panes resize their terminals); the content enters.
        enter(id, div().size_full().child(content))
    }
}
