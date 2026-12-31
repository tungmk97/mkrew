//! The new / edit schedule dialog (SPEC §10, ADR 0127).

use chrono::{Local, TimeZone as _, Weekday};
use mkrew_protocol::{Schedule, ScheduleAction, ScheduleTarget};
use mkrew_ui::client::answer_lost;
use mkrew_ui::schedule_dialog::{Field as ScheduleField, Repeat, ScheduleDialog};

use crate::shell::task_dialog::agent_chips;
use crate::*;

impl Shell {
    /// Opens the dialog for workspace `project_id`: `Some(schedule)` edits it.
    pub(crate) fn open_schedule_dialog(
        &mut self,
        project_id: Ulid,
        editing: Option<Schedule>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Dialogs are drawn by the primary Space window only.
        if self.host_of(window) != self.primary_host() {
            return self.in_window(self.primary_host(), cx, move |shell, window, cx| {
                window.activate_window();
                shell.open_schedule_dialog(project_id, editing, window, cx);
            });
        }
        if self.connected_or_toast(cx).is_none() {
            return;
        }
        let now = status::now_ms();
        let mut dialog = match editing {
            Some(schedule) => ScheduleDialog::edit(&schedule, &Local),
            None => ScheduleDialog::new(project_id, now, &Local),
        };
        dialog.refresh(now, &Local);
        dialog.from_list = self.schedules_focus.is_focused(window);
        self.close_menus();
        self.schedule_dialog = Some(dialog);
        self.dialog_serial += 1;
        window.focus(&self.dialog_focus, cx);
        cx.notify();
        self.load_schedule_choices(project_id, window, cx);
    }

    /// `git.repos` and `agent.profiles` for the open dialog.
    pub(crate) fn load_schedule_choices(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let serial = self.dialog_serial;
        let repos = connection.call::<Vec<String>>(Request::GitRepos(ProjectRef { project_id }));
        cx.spawn_in(window, async move |this, cx| {
            // No answer: the worktree choice stays open and the daemon decides when it runs.
            let Ok(repos) = repos.await else {
                return;
            };
            let _ = this.update(cx, |shell, cx| {
                if shell.dialog_serial == serial
                    && let Some(dialog) = shell.schedule_dialog.as_mut()
                {
                    // `""` = the workspace folder itself (ADR 0029).
                    dialog.git = repos.iter().any(String::is_empty);
                    cx.notify();
                }
            });
        })
        .detach();
        let listed = connection.call::<AgentProfilesResult>(Request::AgentProfiles);
        cx.spawn_in(window, async move |this, cx| {
            let agents = match listed.await {
                Ok(listed) => Agents::Loaded(listed.profiles),
                Err(error) => Agents::Failed(format!("{error:#}")),
            };
            let _ = this.update(cx, |shell, cx| {
                if shell.dialog_serial == serial
                    && let Some(dialog) = shell.schedule_dialog.as_mut()
                {
                    dialog.agents = agents;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    pub(crate) fn close_schedule_dialog(
        &mut self,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let from_list = (self.schedule_dialog.take()).is_some_and(|dialog| dialog.from_list);
        self.schedule_repeat_menu = false;
        self.focus_pane(window, cx);
        if from_list && self.schedules_shown(self.space_host(window)) {
            self.focus_unless_dialog(&self.schedules_focus, window, cx);
        }
        cx.notify();
    }

    /// Changes the open dialog, then brings its stored preview up to date.
    fn schedule_dialog_do(
        &mut self,
        cx: &mut Context<'_, Self>,
        change: impl FnOnce(&mut ScheduleDialog),
    ) {
        if let Some(dialog) = self.schedule_dialog.as_mut() {
            change(dialog);
            dialog.touched = true;
            dialog.error = None;
            dialog.refresh(status::now_ms(), &Local);
            cx.notify();
        }
    }

    /// Keys of the dialog: Tab moves between fields and buttons, Enter (not in the prompt) and
    /// Ctrl+Enter save, Esc closes; the rest edits the focused field.
    pub(crate) fn schedule_dialog_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let edge = (self.schedule_dialog.as_ref())
            .is_some_and(|dialog| dialog.at_edge(!event.keystroke.modifiers.shift));
        if self.dialog_nav(event, edge, window, cx, |shell, forward| {
            if let Some(dialog) = shell.schedule_dialog.as_mut() {
                dialog.enter(forward);
            }
        }) {
            return;
        }
        cx.stop_propagation();
        let Some(key) = task_dialog::dialog_key(&event.keystroke) else {
            return;
        };
        // A control has the keyboard: the fields take nothing but Esc / Ctrl+Enter.
        if self.dialog_control_focused(window)
            && !matches!(key, DialogKey::Cancel | DialogKey::Save)
        {
            return;
        }
        let paste = (key == DialogKey::Paste)
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let Some(dialog) = self.schedule_dialog.as_mut() else {
            return;
        };
        let focus = dialog.focus;
        let before = dialog.input(focus).as_str().to_owned();
        match key {
            // The held Enter that opened the dialog must not go on to save it.
            DialogKey::Save if event.is_held => {}
            DialogKey::Enter if event.is_held && focus != ScheduleField::Prompt => {}
            DialogKey::Cancel => return self.close_schedule_dialog(window, cx),
            DialogKey::Save => return self.save_schedule_dialog(window, cx),
            DialogKey::Enter if focus != ScheduleField::Prompt => {
                return self.save_schedule_dialog(window, cx);
            }
            DialogKey::Enter => dialog.new_line(),
            DialogKey::SwitchField => dialog.step(!event.keystroke.modifiers.shift),
            DialogKey::Paste => {
                if let Some(text) = paste {
                    dialog.insert(&text);
                }
            }
            DialogKey::Insert(text) => dialog.insert(&text),
            other => {
                copy_selection(&other, dialog.input(focus), cx);
                dialog.input_mut(focus).edit(&other);
            }
        }
        if dialog.input(focus).as_str() != before {
            dialog.touched = true;
            dialog.error = None;
        }
        // Typing at the end of a long prompt stays in sight.
        let prompt = dialog.input(ScheduleField::Prompt);
        if focus == ScheduleField::Prompt && prompt.cursor() == prompt.len() {
            self.schedule_prompt_scroll.scroll_to_bottom();
        }
        dialog.refresh(status::now_ms(), &Local);
        cx.notify();
    }

    /// `schedule.create` / `schedule.update`; the dialog closes once saved and shows the error
    /// otherwise.
    pub(crate) fn save_schedule_dialog(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let Some(dialog) = self.schedule_dialog.as_mut() else {
            return;
        };
        // The foot already says why (Enter reaches here with the button disabled).
        if dialog.problem().is_some() {
            dialog.touched = true;
            cx.notify();
            return;
        }
        // The time may have passed since the last change.
        let built = match dialog.build(status::now_ms(), &Local) {
            Ok(built) => built,
            Err(error) => {
                dialog.error = Some(error);
                cx.notify();
                return;
            }
        };
        if !dialog.begin() {
            return;
        }
        let project_id = dialog.project_id;
        let request = match dialog.editing {
            None => Request::ScheduleCreate(ScheduleDialog::create_params(built)),
            Some(_) => Request::ScheduleUpdate(dialog.update_request(built)),
        };
        let serial = self.dialog_serial;
        let call = connection.call::<Schedule>(request);
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let saved = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let open = shell.dialog_serial == serial && shell.schedule_dialog.is_some();
                match saved {
                    Ok(_) => {
                        if open {
                            shell.close_schedule_dialog(window, cx);
                        }
                        shell.refresh_schedules(project_id, window, cx);
                    }
                    Err(error) => match shell.schedule_dialog.as_mut() {
                        Some(dialog) if open => {
                            dialog.failed(error);
                            cx.notify();
                        }
                        // Kept over a reconnect, the dialog already says the answer was lost.
                        Some(_) if answer_lost(&error) => {}
                        _ => shell.toast_error(format!("Cannot save the schedule: {error}"), cx),
                    },
                }
            });
        })
        .detach();
    }

    /// The rows of the "Repeat" dropdown.
    pub(crate) fn schedule_repeat_rows(&self) -> Rows {
        let picked = self.schedule_dialog.as_ref().map(|dialog| dialog.repeat);
        Repeat::REPEATING
            .into_iter()
            .map(|repeat| {
                MenuItem::new(
                    repeat.label(),
                    act(move |shell, _, cx| {
                        shell.schedule_dialog_do(cx, |dialog| dialog.repeat = repeat);
                    }),
                )
                .checked(picked == Some(repeat))
                .row()
            })
            .collect()
    }

    /// A segmented choice of the dialog.
    fn schedule_choice<T: Copy + PartialEq + 'static>(
        id: &'static str,
        options: &[(T, &'static str)],
        picked: T,
        set: fn(&mut ScheduleDialog, T),
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        let mut bar = segmented(theme);
        for (index, (value, label)) in options.iter().copied().enumerate() {
            bar = bar.child(
                segment((id, index), value == picked, theme)
                    .child(label)
                    .focusable_bordered(theme)
                    .chip_arrows(index, options.len())
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.schedule_dialog_do(cx, |dialog| set(dialog, value));
                    })),
            );
        }
        // In a column the bar keeps its own width.
        div().flex().child(bar)
    }

    pub(crate) fn render_schedule_dialog(
        &self,
        dialog: &ScheduleDialog,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let text_focused = self.dialog_focus.is_focused(window);
        let caption = |text: &'static str| {
            div()
                .text_size(font_size::META)
                .font_weight(FontWeight(weight::MEDIUM))
                .text_color(rgb(theme.text_dim))
                .child(text)
        };
        let group = |text: &'static str| {
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(caption(text))
        };
        let input = |id: &'static str,
                     which: ScheduleField,
                     placeholder: &'static str,
                     cx: &mut Context<'_, Self>| {
            let (text, caret) = (dialog.input(which), dialog.focus == which && text_focused);
            let on_caret = move |shell: &mut Shell, caret: Caret| {
                if let Some(dialog) = shell.schedule_dialog.as_mut() {
                    dialog.click(which, caret.at, caret.extend, caret.clicks);
                }
            };
            if which == ScheduleField::Prompt {
                caret_area(
                    &cx.entity(),
                    id,
                    text,
                    placeholder,
                    caret,
                    Some(&self.schedule_prompt_scroll),
                    theme,
                    on_caret,
                )
            } else {
                caret_field(id, text, placeholder, caret, theme, cx, on_caret)
            }
        };

        let name = group("Name").child(input(
            "schedule-name",
            ScheduleField::Name,
            "Morning triage",
            cx,
        ));
        let action = group("Do").child(Self::schedule_choice(
            "schedule-action",
            &[
                (ScheduleAction::Agent, "Agent"),
                (ScheduleAction::Command, "Command"),
            ],
            dialog.action,
            |dialog, action| dialog.action = action,
            theme,
            cx,
        ));
        let what: Vec<gpui::Div> = match dialog.action {
            ScheduleAction::Agent => {
                let default_agent = (self.sidebar.projects().iter())
                    .find(|project| project.id == dialog.project_id)
                    .and_then(|project| project.default_agent.as_deref());
                let agents = match &dialog.agents {
                    Agents::Loading => vec![caption("Loading agents…").into_any_element()],
                    Agents::Failed(error) => vec![
                        error_note(format!("Cannot list the agents: {error}"), theme)
                            .into_any_element(),
                    ],
                    Agents::Loaded(profiles) => agent_chips(
                        task_dialog::agent_rows(dialog.agent.as_deref(), profiles, default_agent),
                        "schedule-agent",
                        |shell, id| {
                            if let Some(dialog) = shell.schedule_dialog.as_mut() {
                                dialog.agent = (!id.is_empty()).then(|| id.to_owned());
                            }
                        },
                        theme,
                        cx,
                    ),
                };
                let task = dialog.target == ScheduleTarget::Task;
                let can = task && dialog.git;
                let worktree = div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .text_size(font_size::BODY)
                    .text_color(rgb(if can { theme.text } else { theme.text_muted }))
                    .child(
                        toggle("schedule-worktree", can && dialog.worktree, can, theme)
                            .tooltip(tooltip(
                                theme,
                                if !dialog.git {
                                    "This workspace is not a git repository"
                                } else if task {
                                    "The agent works on its own branch"
                                } else {
                                    "A worktree needs Run as Task"
                                },
                                "",
                            ))
                            .when(can, |el| el.focusable_bordered(theme))
                            .on_press(
                                can,
                                cx.listener(|shell, _, _, cx| {
                                    shell.schedule_dialog_do(cx, |dialog| {
                                        dialog.worktree = !dialog.worktree;
                                    });
                                }),
                            ),
                    )
                    .child("Worktree");
                vec![
                    group("Agent")
                        .child(div().flex().flex_wrap().gap(px(space::XS)).children(agents)),
                    group("Prompt").child(
                        input(
                            "schedule-prompt",
                            ScheduleField::Prompt,
                            "Sent to the agent when the schedule runs.",
                            cx,
                        )
                        .h(px(theme::PROMPT_FIELD_HEIGHT))
                        .py(px(space::S)),
                    ),
                    group("Run as").child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::L))
                            .child(Self::schedule_choice(
                                "schedule-target",
                                &[
                                    (ScheduleTarget::Session, "Session"),
                                    (ScheduleTarget::Task, "Task"),
                                ],
                                dialog.target,
                                |dialog, target| dialog.target = target,
                                theme,
                                cx,
                            ))
                            .child(worktree),
                    ),
                ]
            }
            ScheduleAction::Command => vec![group("Command").child(input(
                "schedule-command",
                ScheduleField::Command,
                "cargo test",
                cx,
            ))],
        };

        let repeating = dialog.repeat != Repeat::Once;
        let mut when = group("When").child(Self::schedule_choice(
            "schedule-repeating",
            &[(false, "Once"), (true, "Repeat")],
            repeating,
            ScheduleDialog::set_repeating,
            theme,
            cx,
        ));
        let time =
            |cx: &mut Context<'_, Self>| input("schedule-time", ScheduleField::Time, "HH:MM", cx);
        if repeating {
            let open = self.schedule_repeat_menu;
            let kind = div()
                .flex_1()
                .min_w_0()
                .child(
                    dropdown_trigger("schedule-repeat", dialog.repeat.label(), open, true, theme)
                        .focusable_bordered(theme)
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.begin_menu(window, cx);
                            shell.schedule_repeat_menu = true;
                            shell.finish_menu(window.last_input_was_keyboard(), window, cx);
                        })),
                )
                .when(open, |el| {
                    el.child(render_menu(
                        self.menu_state(),
                        "schedule-repeat-menu",
                        self.schedule_repeat_rows(),
                        None,
                        Place::Dropdown,
                        theme,
                        cx,
                    ))
                });
            when = when.child(
                div()
                    .flex()
                    .gap(px(space::M))
                    .child(kind)
                    .when(dialog.repeat != Repeat::Custom, |el| {
                        el.child(div().flex_1().min_w_0().child(time(cx)))
                    }),
            );
            match dialog.repeat {
                Repeat::Preset(mkrew_core::schedule::Preset::Weekly) => {
                    when = when.child(Self::schedule_choice(
                        "schedule-day",
                        &[
                            (Weekday::Mon, "Mon"),
                            (Weekday::Tue, "Tue"),
                            (Weekday::Wed, "Wed"),
                            (Weekday::Thu, "Thu"),
                            (Weekday::Fri, "Fri"),
                            (Weekday::Sat, "Sat"),
                            (Weekday::Sun, "Sun"),
                        ],
                        dialog.day,
                        |dialog, day| dialog.day = day,
                        theme,
                        cx,
                    ));
                }
                Repeat::Custom => {
                    when = when.child(input(
                        "schedule-cron",
                        ScheduleField::Cron,
                        "minute hour day month weekday",
                        cx,
                    ));
                }
                _ => {}
            }
        } else {
            when = when.child(
                div()
                    .flex()
                    .gap(px(space::M))
                    .child(div().flex_1().min_w_0().child(input(
                        "schedule-date",
                        ScheduleField::Date,
                        "YYYY-MM-DD",
                        cx,
                    )))
                    .child(div().flex_1().min_w_0().child(time(cx))),
            );
        }
        let next = dialog.preview().map(|preview| match preview {
            Ok(runs) => {
                let runs: Vec<String> = runs
                    .iter()
                    .filter_map(|at| Local.timestamp_millis_opt(*at).single())
                    .map(|at| at.format("%a %d/%m %H:%M").to_string())
                    .collect();
                meta_line(theme, format!("Next: {}", runs.join(" · ")).into())
            }
            Err(error) => meta_line(theme, error.clone().into()).text_color(rgb(theme.danger_text)),
        });
        let when = when.children(next);

        let advanced = div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(space::XS))
            .child(
                div()
                    .id("schedule-advanced")
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .py(px(space::XS))
                    .rounded(px(radius::SMALL))
                    .text_size(font_size::META)
                    .text_color(rgb(theme.text_muted))
                    .pressable(Look::Row, true, theme)
                    .focus_stop(theme)
                    .child(icon_svg(
                        if dialog.advanced {
                            Icon::ChevronDown
                        } else {
                            Icon::ChevronRight
                        },
                        theme::ICON_SIZE_SMALL,
                        theme.text_muted,
                    ))
                    .child("Advanced")
                    .on_press(
                        true,
                        cx.listener(|shell, _, _, cx| {
                            shell.schedule_dialog_do(cx, |dialog| {
                                dialog.advanced = !dialog.advanced;
                            });
                        }),
                    ),
            )
            .when(dialog.advanced, |el| {
                el.child(caption("Grace (minutes late a run may still start)"))
                    .child(div().w_full().child(input(
                        "schedule-grace",
                        ScheduleField::Grace,
                        "60",
                        cx,
                    )))
            });

        // Taller than the window: the body scrolls, the head and the foot stay.
        let max_height = (window.viewport_size().height - px(space::XXL * 2.0)).max(px(0.0));
        let fields = div()
            .id("schedule-dialog-body")
            .flex()
            .flex_col()
            .gap(px(space::L))
            .min_h_0()
            // Room for the scroll bar over the right edge.
            .pr(px(theme::SCROLLBAR_WIDTH))
            .overflow_y_scroll()
            .track_scroll(&self.schedule_dialog_scroll)
            .child(name)
            .child(action)
            .children(what)
            .child(when)
            .child(advanced)
            .children(dialog.error.clone().map(|error| error_note(error, theme)));
        let body = dialog_body().child(
            div()
                .relative()
                .flex()
                .flex_col()
                .min_h_0()
                .child(fields)
                .child(scrollbar::bar(
                    scrollbar::Source::Handle(self.schedule_dialog_scroll.clone()),
                    Rc::clone(&self.schedule_dialog_drag),
                    theme,
                )),
        );
        let editing = dialog.editing.is_some();
        let save = if editing { "Save" } else { "Create" };
        let foot = dialog_foot(theme)
            // Why Create / Save is disabled; in the foot, so it never scrolls away.
            .children(
                dialog
                    .problem()
                    .filter(|_| dialog.touched || dialog.editing.is_some())
                    .map(|why| {
                        dialog_hint(why.to_owned(), theme).text_color(rgb(theme.danger_text))
                    }),
            )
            .child(
                secondary_button("schedule-cancel", "Cancel", theme)
                    .focusable_bordered(theme)
                    .tooltip(tooltip(theme, "Discard changes", "Esc"))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.close_schedule_dialog(window, cx);
                    })),
            )
            .child(if dialog.busy || dialog.problem().is_some() {
                disabled_button("schedule-save", save, theme, true)
            } else {
                primary_button("schedule-save", save, Some("↵".to_owned()), theme)
                    .focus_stop_filled(theme)
                    .tooltip(tooltip(theme, save, mkrew_ui::os_text!("Ctrl+Enter", "⌘↩")))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.save_schedule_dialog(window, cx);
                    }))
            });
        let project = (self.sidebar.projects().iter())
            .find(|p| p.id == dialog.project_id)
            .map(|p| p.name.clone());
        let panel = dialog_frame(
            floating_panel("schedule-dialog", theme)
                .w(px(theme::DIALOG_WIDTH))
                .max_h(max_height)
                .dialog_root(
                    &self.dialog_focus,
                    true,
                    cx.listener(Self::dialog_guard),
                    cx.listener(Self::schedule_dialog_key_down),
                )
                .relative()
                .child(self.typing(&self.dialog_focus, Self::schedule_dialog_key_down, cx)),
            DialogHead {
                wrap: false,
                icon: Icon::Clock,
                tone: DialogTone::Normal,
                title: if editing {
                    "Edit schedule".into()
                } else {
                    "New schedule".into()
                },
                sub: project.map(Into::into),
            },
            Some(
                dialog_close("schedule-dialog-close", theme).on_click(cx.listener(
                    |shell, _, window, cx| {
                        shell.close_schedule_dialog(window, cx);
                    },
                )),
            ),
            Some(body),
            Some(foot),
            theme,
        );
        Self::modal_shade("schedule-dialog-shade", panel, cx)
    }
}
