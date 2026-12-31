//! What every view embedded `cached` needs when it is made during a frame.

use crate::*;

/// Renders a view made during a frame once more, so that its own `notify` is heard.
///
/// GPUI marks a window dirty for a view's `notify` only while the window's last frame read that
/// view. A cached view keeps what its render read, less what the frame had read before; `cx.new`
/// counts as a read, so the frame that makes a view leaves the view itself out. The next frame
/// that reuses it (a pane printing, the tab arc) then drops it from the window, and the view
/// stays as painted until the window refreshes (focus, theme, resize) or its bounds change.
pub(crate) fn track<V: 'static>(cx: &mut Context<'_, V>) {
    let view = cx.entity_id();
    // Deferred: after this frame, which reads the view and so hears the notify.
    cx.defer(move |cx| cx.notify(view));
}
