//! The card of a draft comment: where it was, its text or field, and what can be done with it.

use mkrew_ui::pr_view::draft::{DraftBox, SENDING};
use mkrew_ui::pr_view::pane;

use super::pr_pane::PrPaneUi;
use super::pr_threads::{Field, was_at};
use super::widgets::DialogControl;
use crate::*;

const PLACEHOLDER: &str = "Comment…";
/// The lines of a quote a card shows.
const QUOTE_LINES: usize = 5;

impl Shell {
    /// The card of a draft on a line, as a row of the diff list `width` wide; `lost` when the
    /// diff does not show its line.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pr_draft_row(
        &self,
        id: Ulid,
        draft: Ulid,
        lost: bool,
        width: f32,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        // Inside a box of its own: the list drops the margin of an item itself.
        let left = self.pr_card_left(id);
        let row = div()
            .ml(left)
            .w(px(width.min(theme::PR_TEXT_WIDTH + 2.0 * space::L)))
            .px(px(space::L))
            .py(px(space::S))
            .whitespace_normal();
        let found = self.pr_panes.get(&id).and_then(|ui| {
            let found = self.prs.draft(&ui.model.pr, draft)?;
            Some((ui, found))
        });
        div().child(row.children(
            found.map(|(ui, found)| self.pr_draft_card(id, ui, found, lost, theme, window, cx)),
        ))
    }

    /// A draft as a card with a dashed accent border: where it was when its line is not shown,
    /// its text or field, and what can be done with it.
    #[allow(clippy::too_many_arguments)]
    pub(super) fn pr_draft_card(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        found: &DraftBox,
        lost: bool,
        theme: &Theme,
        window: &Window,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let draft = found.draft();
        let draft_id = draft.id;
        let card = ui.draft_cards.get(&draft_id).filter(|_| found.open);
        let locked = ui.model.locked();
        let label = |text: &'static str, color: u32| {
            div()
                .flex_none()
                .text_size(font_size::META)
                .font_weight(FontWeight(weight::SEMIBOLD))
                .text_color(rgb(color))
                .child(text)
        };
        let at = (draft.anchor.as_ref())
            .filter(|_| lost || draft.outdated)
            .map(|anchor| was_at(anchor, draft.outdated));
        let head = div()
            .flex()
            .items_center()
            .gap(px(space::S))
            .child(label("Draft", theme.accent_text))
            .children(
                (!draft.finished && card.is_none())
                    .then(|| label("Not finished", theme.text_muted)),
            )
            .children(at.map(|at| meta_line(theme, at.into()).min_w_0().truncate()));
        // The quote stands in for the lines that are not above the card.
        let quote = (lost || draft.outdated) && !draft.quote.is_empty();
        let quote = quote.then(|| {
            let mut lines = draft.quote.split('\n');
            let shown: Vec<String> = (lines.by_ref().take(QUOTE_LINES))
                .map(|line| line.replace('\t', mkrew_ui::highlight::TAB))
                .collect();
            div()
                .px(px(space::S))
                .py(px(space::XS))
                .rounded(px(radius::SMALL))
                .bg(rgb(theme.well))
                .font_family(theme.terminal_font_family.clone())
                .text_size(px(theme::DIFF_FONT_SIZE))
                .text_color(rgb(theme.text_dim))
                .children(shown.into_iter().map(|line| div().truncate().child(line)))
                .children(lines.next().map(|_| div().child("…")))
        });
        let text = match card {
            Some(card) => {
                let (pr, reveal) = (ui.model.pr.clone(), Rc::clone(&card.ui.reveal));
                let field = Field {
                    name: "pr-draft-field",
                    placeholder: PLACEHOLDER,
                    text: found.field(),
                    card: &card.ui,
                    theme,
                    off: found.sending() || locked,
                    on_key: Shell::pr_draft_key_down,
                };
                self.pr_field(
                    ui,
                    field,
                    move |shell: &mut Shell, caret| {
                        if let Some(draft) = shell.prs.draft_mut(&pr, draft_id) {
                            draft.edit(|field| field.click(caret.at, caret.extend, caret.clicks));
                            reveal.set(true);
                        }
                    },
                    window,
                    cx,
                )
                .into_any_element()
            }
            None => div()
                .min_w_0()
                .child(found.text().to_owned())
                .into_any_element(),
        };
        let errors = [found.error(), found.send_error()];
        let errors = (errors.into_iter().flatten())
            .map(|error| error_note(error.to_owned(), theme))
            .collect::<Vec<_>>();
        div()
            .id(SharedString::from(format!("pr-draft-{id}-{draft_id}")))
            .w_full()
            .flex()
            .flex_col()
            .gap(px(space::S))
            .p(px(space::M))
            .rounded(px(radius::MEDIUM))
            .border(px(theme::BORDER_WIDTH))
            .border_dashed()
            .border_color(rgb(theme.accent))
            .bg(rgb(theme.surface))
            .child(head)
            .children(quote)
            .children(
                found
                    .moved_by_push()
                    .then(|| meta_line(theme, "New commits moved this comment.".into())),
            )
            .child(
                div()
                    .relative()
                    .child(text)
                    .children(ui.draft_cards.get(&draft_id).map(|card| {
                        let seen = Rc::clone(&card.seen);
                        canvas(
                            move |bounds, window, _| {
                                if window.content_mask().bounds.intersects(&bounds) {
                                    seen.set(true);
                                }
                            },
                            |_, _, _, _| {},
                        )
                        .absolute()
                        .top_0()
                        .left_0()
                        .size_full()
                    })),
            )
            .children(errors)
            .children(locked.then(|| meta_line(theme, pane::LOCKED.into())))
            .child(self.pr_draft_actions(id, ui, found, card.is_some(), theme, cx))
    }

    /// Open: Add to review, Send now, Close. Closed: Continue or Edit. Outdated: also the ways
    /// out. Discard is always last.
    #[allow(clippy::too_many_arguments)]
    fn pr_draft_actions(
        &self,
        id: Ulid,
        ui: &PrPaneUi,
        found: &DraftBox,
        open: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let draft = found.draft();
        let draft_id = draft.id;
        // Nothing is pressed while Send now is on its way, nor while a review is.
        let sending = found.sending().then_some(SENDING);
        let locked = ui.model.locked().then_some(pane::LOCKED).or(sending);
        let off = |name: &'static str, label: &'static str, why: &str, primary: bool| {
            disabled_button(name, label, theme, primary).tooltip(tooltip(theme, why, ""))
        };
        // A button that is off says why.
        let button =
            |name: &'static str,
             label: &'static str,
             why: Option<&str>,
             cx: &mut Context<'_, Self>,
             act: fn(&mut Shell, Ulid, Ulid, &mut Window, &mut Context<'_, Shell>)| {
                match why {
                    Some(why) => off(name, label, why, false),
                    None => secondary_button(name, label, theme)
                        .focusable_bordered(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            act(shell, id, draft_id, window, cx);
                        })),
                }
            };
        let mut buttons = div().flex().flex_wrap().items_center().gap(px(space::S));
        if open {
            let why = self.pr_add_blocked(ui, found);
            buttons = buttons.child(match why {
                Some(why) => off("pr-draft-add", "Add to review", why, true),
                None => {
                    let keys = keymap::keys_label("secondary-enter");
                    primary_button("pr-draft-add", "Add to review", None, theme)
                        .tooltip(tooltip(theme, "Add to review", &keys))
                        .focus_stop_filled(theme)
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.finish_pr_draft(id, draft_id, window, cx);
                        }))
                }
            });
            let label = if found.again() {
                "Send again"
            } else {
                "Send now"
            };
            buttons = buttons.child(if found.sending() {
                disabled_button("pr-draft-send", SENDING, theme, false)
            } else {
                let why = self.pr_send_blocked(ui, found);
                button(
                    "pr-draft-send",
                    label,
                    why.as_deref(),
                    cx,
                    Shell::send_pr_comment,
                )
            });
            buttons = buttons.child(
                quiet_button("pr-draft-close", "Close", theme)
                    .tooltip(tooltip(theme, "Close, keeping the text", "Esc"))
                    .focus_stop(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.close_pr_draft(id, draft_id, window, cx);
                    })),
            );
        } else {
            let label = if draft.finished { "Edit" } else { "Continue" };
            buttons = buttons.child(button(
                "pr-draft-edit",
                label,
                locked,
                cx,
                Shell::open_pr_draft,
            ));
        }
        if draft.outdated {
            buttons = buttons
                .child(button(
                    "pr-draft-place",
                    "Place on a line",
                    locked,
                    cx,
                    Shell::place_pr_draft,
                ))
                .child(button(
                    "pr-draft-general",
                    "Make a general comment",
                    locked,
                    cx,
                    Shell::generalize_pr_draft,
                ));
        }
        buttons.child(match locked {
            Some(why) => off("pr-draft-discard", "Discard", why, false).ml_auto(),
            None => quiet_button("pr-draft-discard", "Discard", theme)
                .ml_auto()
                .text_color(rgb(theme.danger_text))
                .focus_stop(theme)
                .on_click(cx.listener(move |shell, _, window, cx| {
                    shell.discard_pr_draft(id, draft_id, window, cx);
                })),
        })
    }
}
