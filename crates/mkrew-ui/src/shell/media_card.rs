//! A media file's hover card in the Files tree (SPEC §12A, ADR 0122): the image at most
//! `MEDIA_THUMB_SIZE` px, its size, and the row's git status. A Markdown or HTML file's card
//! shows the file's start instead (Markdown rendered, HTML as highlighted source). The shell
//! draws it beside the tree, so it never covers the hovered row or the rows below.

use crate::shell::media_pane::failure_sentence;
use crate::*;
use gpui::{ImageSource, deferred, img};
use mkrew_protocol::FsBytes;
use mkrew_ui::media::{self, Failure, State, TextKind};

/// The start of a hovered Markdown or HTML file, for its card.
pub(crate) struct TextCard {
    key: media::Key,
    peek: Peek,
}

enum Peek {
    Loading,
    /// The file's size and its start, parsed.
    Markdown(u64, Shown),
    Html(u64, Code),
    Failed(Failure),
}

/// The card that shows now: where it hangs and what it says besides the file's state.
pub(crate) struct MediaCard {
    host: HostId,
    key: media::Key,
    git: Option<SharedString>,
    at: Point<Pixels>,
    anchor: gpui::Anchor,
}

/// Where the card hangs: its top at the hovered row's top, its top-right corner `space::S`
/// left of the panel (top-left right of it when the panel is on the left).
fn card_place(
    row_top: Pixels,
    panel: Bounds<Pixels>,
    panel_left: bool,
) -> (Point<Pixels>, gpui::Anchor) {
    let gap = px(space::S);
    if panel_left {
        (point(panel.right() + gap, row_top), gpui::Anchor::TopLeft)
    } else {
        (point(panel.left() - gap, row_top), gpui::Anchor::TopRight)
    }
}

impl Shell {
    /// The pointer enters or leaves a media row: it is read only if still hovered after
    /// `MEDIA_HOVER_DELAY` (a read in flight stops after its chunk once it leaves), and the card
    /// shows after `MEDIA_CARD_DELAY`.
    pub(crate) fn hover_media(
        &mut self,
        host: HostId,
        key: media::Key,
        git: Option<SharedString>,
        hovered: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !hovered {
            if self.media_hover.as_ref() == Some(&key) {
                self.end_media_hover(cx);
            }
            return;
        }
        self.media_hover = Some(key.clone());
        self.media_hover_tick += 1;
        let tick = self.media_hover_tick;
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor()
                .timer(theme::MEDIA_HOVER_DELAY)
                .await;
            let read = key.clone();
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if shell.media_hover_tick == tick
                    && shell.media_hover_shown().as_ref() == Some(&read)
                {
                    match TextKind::of(&read.1.path) {
                        Some(kind) => shell.read_text_card(read, kind, window, cx),
                        None => shell.want_media(read.0, &read.1, window, cx),
                    }
                }
            });
            cx.background_executor()
                .timer(theme::MEDIA_CARD_DELAY - theme::MEDIA_HOVER_DELAY)
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if shell.media_hover_tick == tick {
                    shell.show_media_card(host, key, git, window, cx);
                }
            });
        })
        .detach();
    }

    /// The pointer left the row, or something made the card stale (a scroll, a press, a drag,
    /// the preview, a closed tree): no hover, no card.
    pub(crate) fn end_media_hover(&mut self, cx: &mut Context<'_, Self>) {
        self.media_hover = None;
        self.text_card = None;
        if self.media_card.take().is_some() {
            cx.notify();
        }
    }

    /// Reads the start of a hovered text file and parses it off the UI thread; the answer is
    /// kept only while that file is still the hovered one.
    fn read_text_card(
        &mut self,
        key: media::Key,
        kind: TextKind,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            self.text_card = Some(TextCard {
                key,
                peek: Peek::Failed(Failure::Read("Not connected.".into())),
            });
            return cx.notify();
        };
        let call = connection.call::<FsBytes>(Request::FsReadBytes(Self::bytes_params(
            &key,
            (0, media::TEXT_CARD_BYTES),
        )));
        self.text_card = Some(TextCard {
            key: key.clone(),
            peek: Peek::Loading,
        });
        cx.spawn_in(window, async move |this, cx| {
            let got = call.await.map_err(|error| format!("{error:#}"));
            let peek = cx
                .background_executor()
                .spawn(async move {
                    let got = match got {
                        Ok(got) => got,
                        Err(error) => return Peek::Failed(Failure::of_error(error)),
                    };
                    let whole = got.data.len() as u64 >= got.size;
                    let text = media::text_head(&got.data, whole);
                    match kind {
                        TextKind::Markdown => Peek::Markdown(got.size, Shown::from_text(&text)),
                        TextKind::Html => {
                            let lines = (text.lines()).take(media::TEXT_CARD_LINES);
                            let head = lines.collect::<Vec<_>>().join("\n");
                            Peek::Html(got.size, highlight::fenced(Some("html"), &head))
                        }
                    }
                })
                .await;
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                if let Some(card) = (shell.text_card.as_mut()).filter(|card| card.key == key) {
                    card.peek = peek;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// The body of a text card: the file's start clipped to `TEXT_CARD_HEIGHT`, and its size.
    fn text_card_body(
        &self,
        key: &media::Key,
        theme: &Theme,
    ) -> (Option<gpui::AnyElement>, String) {
        let peek = (self.text_card.as_ref())
            .filter(|card| card.key == *key)
            .map_or(&Peek::Loading, |card| &card.peek);
        let clip = || {
            div()
                .flex()
                .flex_col()
                .max_h(px(theme::TEXT_CARD_HEIGHT))
                .overflow_hidden()
        };
        match peek {
            Peek::Loading => {
                let placeholder = div()
                    .w_full()
                    .h(px(theme::MEDIA_THUMB_LOADING_HEIGHT))
                    .rounded(px(radius::SMALL))
                    .bg(rgb(theme.surface))
                    .into_any_element();
                (Some(placeholder), "Loading…".into())
            }
            Peek::Markdown(size, shown) => {
                let blocks = &shown.blocks[..shown.blocks.len().min(media::TEXT_CARD_BLOCKS)];
                let body = clip().gap(px(space::M)).children(preview::blocks(
                    blocks,
                    shown,
                    preview::Flavor::Doc,
                    theme,
                ));
                (Some(body.into_any_element()), size_label(*size))
            }
            Peek::Html(size, code) => {
                let body = clip()
                    .p(px(space::M))
                    .rounded(px(radius::MEDIUM))
                    .bg(rgb(theme.surface_raised))
                    .whitespace_nowrap()
                    .child(preview::code_view(code, theme));
                (Some(body.into_any_element()), size_label(*size))
            }
            Peek::Failed(failure) => (None, failure_sentence(failure)),
        }
    }

    /// The row of `key` is still among the tree's rows (not deleted, collapsed or hidden).
    fn media_row_listed(&self, key: &media::Key) -> bool {
        self.files.get(&key.0).is_some_and(|view| {
            view.worktree_task_id == key.1.task
                && view.rows().iter().any(|row| {
                    matches!(row, mkrew_ui::files_view::Row::Entry { entry, .. } if entry.path == key.1.path)
                })
        })
    }

    fn show_media_card(
        &mut self,
        host: HostId,
        key: media::Key,
        git: Option<SharedString>,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.media_hover_shown().as_ref() != Some(&key)
            || !self.media_row_listed(&key)
            || self.preview_on(host)
            || cx.has_active_drag()
        {
            return;
        }
        let id = window.window_handle().window_id();
        let anchors = cx.global::<MenuAnchors>();
        let (Some(row), Some(panel)) = (
            anchors.bounds(id, &Anchor::FileRow(key.1.path.clone())),
            anchors.bounds(id, &Anchor::RightPanel),
        ) else {
            return;
        };
        let (at, anchor) = card_place(row.top(), panel, self.panel_side == PanelSide::Left);
        self.media_card = Some(MediaCard {
            host,
            key,
            git,
            at,
            anchor,
        });
        cx.notify();
    }

    /// The card over the workspace of `host`, while its row is hovered and nothing hides it.
    /// It takes no mouse input (no id, no `occlude`): the row keeps its hover.
    pub(crate) fn render_media_card(
        &self,
        host: HostId,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        let card = (self.media_card.as_ref()).filter(|card| {
            card.host == host
                && self.media_hover_shown().as_ref() == Some(&card.key)
                && self.media_row_listed(&card.key)
                && !self.preview_on(host)
                && !cx.has_active_drag()
        })?;
        let name = (card.key.1.path.rsplit('/').next())
            .unwrap_or(&card.key.1.path)
            .to_owned();
        let side = theme::MEDIA_THUMB_SIZE;
        let meta = |text: String| {
            div()
                .text_size(font_size::META)
                .text_color(rgb(theme.text_subtle))
                .child(text)
        };
        let text = TextKind::of(&card.key.1.path).is_some();
        let (picture, line) = match self.media.state(&card.key) {
            _ if text => {
                let (body, line) = self.text_card_body(&card.key, theme);
                (body, meta(line))
            }
            Some(State::Ready(ready)) => {
                let longest = ready.width.max(ready.height).max(1) as f32;
                let scale = (side / longest).min(1.0);
                let picture = img(ImageSource::Render(ready.image.clone()))
                    .w(px(ready.width as f32 * scale))
                    .h(px(ready.height as f32 * scale))
                    .into_any_element();
                let size = size_label(ready.bytes.len() as u64);
                (
                    Some(picture),
                    meta(format!("{}×{} · {size}", ready.width, ready.height)),
                )
            }
            Some(State::Failed(failure)) => (None, meta(failure_sentence(failure))),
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
        let body = pop_surface(theme, radius::MEDIUM)
            .flex()
            .flex_col()
            .gap(px(space::XS))
            .map(|el| {
                if text {
                    el.w(px(theme::TEXT_CARD_WIDTH))
                } else {
                    el.max_w(px(theme::TOOLTIP_MAX_WIDTH))
                }
            })
            .p(px(space::L))
            .text_size(font_size::META)
            .text_color(rgb(theme.text))
            .child(name)
            .children(picture)
            .child(line)
            .children(card.git.clone().map(|git| meta(git.to_string())));
        Some(
            deferred(
                gpui::anchored()
                    .position(card.at)
                    .anchor(card.anchor)
                    .snap_to_window_with_margin(px(space::S))
                    .child(body),
            )
            .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_card_hangs_beside_the_panel_at_the_row_top() {
        let panel = Bounds::new(point(px(800.0), px(40.0)), size(px(300.0), px(600.0)));
        assert_eq!(
            card_place(px(120.0), panel, false),
            (
                point(px(800.0 - space::S), px(120.0)),
                gpui::Anchor::TopRight
            )
        );
        assert_eq!(
            card_place(px(120.0), panel, true),
            (
                point(px(1100.0 + space::S), px(120.0)),
                gpui::Anchor::TopLeft
            )
        );
    }
}
