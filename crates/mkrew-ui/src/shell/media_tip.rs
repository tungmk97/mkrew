//! A media file's hover card in the Files tree (SPEC §12A, ADR 0122): the image at most
//! `MEDIA_THUMB_SIZE` px, its size, and the row's git status.

use crate::shell::media_pane::failure_sentence;
use crate::*;
use gpui::{ImageSource, WeakEntity, img};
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
            cx.background_executor()
                .timer(theme::MEDIA_HOVER_DELAY)
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if shell.media_hover_shown().as_ref() == Some(&key) {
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
    host: HostId,
    key: media::Key,
    git: Option<SharedString>,
) -> impl Fn(&mut Window, &mut App) -> AnyView + 'static {
    move |window, cx| {
        let (shell, key, git) = (shell.clone(), key.clone(), git.clone());
        // The card is up, so its row is hovered: heal a hover gpui did not report again
        // (a wheel that leaves the same row under the pointer).
        let (claim, claimed) = (shell.clone(), key.clone());
        window.defer(cx, move |window, cx| {
            claim.update(cx, |shell, cx| {
                // The preview of this window hides the row: no hover, no read.
                if shell.preview_on(host) {
                    return;
                }
                shell.media_hover = Some(claimed.clone());
                shell.want_media(claimed.0, &claimed.1, window, cx);
            });
        });
        cx.new(|cx| {
            // Repaints when the read lands.
            cx.observe(&shell, |_, _, cx| cx.notify()).detach();
            MediaTip {
                shell: shell.downgrade(),
                host,
                key,
                git,
            }
        })
        .into()
    }
}

struct MediaTip {
    shell: WeakEntity<Shell>,
    host: HostId,
    key: media::Key,
    git: Option<SharedString>,
}

impl Render for MediaTip {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<'_, Self>) -> impl IntoElement {
        // A card gpui had already queued (the click came within its delay) must not draw
        // over the preview that the click opened: the preview hides the row, gpui does not know.
        if (self.shell.upgrade()).is_some_and(|shell| shell.read(cx).preview_on(self.host)) {
            return div().into_any_element();
        }
        let theme = cx.theme();
        let state =
            (self.shell.upgrade()).and_then(|shell| shell.read(cx).media.state(&self.key).cloned());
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
                (
                    Some(picture),
                    meta(format!("{}×{} · {size}", ready.width, ready.height)),
                )
            }
            Some(State::Failed(failure)) => (None, meta(failure_sentence(&failure))),
            None | Some(State::Loading) => {
                let placeholder = div()
                    .w(px(side))
                    .h(px(theme::MEDIA_THUMB_LOADING_HEIGHT))
                    .rounded(px(radius::SMALL))
                    .bg(rgb(theme.surface))
                    .into_any_element();
                (Some(placeholder), meta("Loading…".into()))
            }
        };
        pop_surface(theme, radius::MEDIUM)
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
            .into_any_element()
    }
}
