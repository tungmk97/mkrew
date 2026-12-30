//! "Fix with agent" (SPEC §20Q, ADR 0145): the bar under the list, the dialog and its requests.

use mkrew_core::security::prompt::reads_secret;
use mkrew_protocol::security::{Finding, Fix, FixCheck, FixCheckParams, FixStarted};
use mkrew_ui::fix_dialog::{FixDialog, few};
use mkrew_ui::security_view;

use super::security::severity_look;
use super::task_dialog::agent_chips;
use super::widgets::DialogControl;
use crate::*;

/// The label of a button that opens the dialog.
pub(crate) fn agent_label(theme: &Theme) -> gpui::Div {
    icon_text(Icon::Bot, "Fix with agent", button_fg(theme, true))
}

/// A part of the dialog under its name.
fn group(name: &'static str, theme: &Theme) -> gpui::Div {
    div()
        .flex()
        .flex_col()
        .gap(px(space::S))
        .child(section_title(name, theme))
}

impl Shell {
    /// The palette command: the picked findings, else the selected one.
    pub(crate) fn fix_command(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(project_id) = self.workspace_in(window) else {
            return;
        };
        self.show_security_panel(window, cx);
        self.fix_picked(project_id, window, cx);
    }

    fn fix_picked(&mut self, project_id: Ulid, window: &mut Window, cx: &mut Context<'_, Self>) {
        let found = (self.security.get(&project_id)).map_or_else(Vec::new, |ui| ui.view.to_fix());
        self.open_fix(project_id, found, window, cx);
    }

    /// Opens the dialog and asks Git whether a worktree would hold the code.
    pub(crate) fn open_fix(
        &mut self,
        project_id: Ulid,
        findings: Vec<Finding>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if findings.is_empty() {
            return self.toast_info("Pick an open finding first", cx);
        }
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let finding_ids = findings.iter().map(|f| f.id).collect();
        self.workspace_menu = None;
        let secret = (self.security.get(&project_id))
            .and_then(|ui| ui.view.found())
            .is_some_and(|list| reads_secret(&findings, &list.findings));
        self.fix_dialog = Some(FixDialog::new(project_id, findings, secret));
        self.dialog_serial += 1;
        let serial = self.dialog_serial;
        window.focus(&self.dialog_focus, cx);
        cx.notify();
        let call = connection.call::<FixCheck>(Request::SecurityFixCheck(FixCheckParams {
            project_id,
            finding_ids,
        }));
        cx.spawn_in(window, async move |this, cx| {
            let check = call.await.map_err(|error| format!("{error:#}"));
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                // Another dialog was opened meanwhile.
                if shell.dialog_serial == serial
                    && let Some(dialog) = shell.fix_dialog.as_mut()
                {
                    dialog.checked(check);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    fn close_fix(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.fix_dialog = None;
        self.focus_pane(window, cx);
        cx.notify();
    }

    fn start_fix(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let serial = self.dialog_serial;
        let Some(dialog) = self.fix_dialog.as_mut() else {
            return;
        };
        let Some(params) = dialog.params() else {
            return;
        };
        dialog.busy = true;
        dialog.error = None;
        cx.notify();
        let project_id = params.project_id;
        let sent = params.finding_ids.clone();
        let call = connection.call::<FixStarted>(Request::SecurityFix(params));
        cx.spawn_in(window, async move |this, cx| {
            let started = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let open = shell.dialog_serial == serial && shell.fix_dialog.is_some();
                match started {
                    Ok(started) => {
                        // Other picks stay: this one may come from the Finding pane.
                        if let Some(ui) = shell.security.get_mut(&project_id) {
                            ui.view.marked.retain(|id| !sent.contains(id));
                        }
                        // Closed with Esc meanwhile: the agent runs, but takes no keyboard.
                        if open {
                            shell.fix_dialog = None;
                            shell.open_session_of(project_id, started.session_id, window, cx);
                        }
                    }
                    Err(error) => {
                        let error = format!("{error:#}");
                        if open && let Some(dialog) = shell.fix_dialog.as_mut() {
                            dialog.busy = false;
                            dialog.error = Some(error);
                        } else {
                            shell.toast_error(format!("Cannot start the fix: {error}"), cx);
                        }
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Esc closes, Enter starts; Tab and Space work the controls.
    fn fix_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.dialog_nav(event, true, window, cx, |_, _| {}) {
            return;
        }
        cx.stop_propagation();
        let plain = !event.keystroke.modifiers.modified();
        match event.keystroke.key.as_str() {
            "escape" => self.close_fix(window, cx),
            // Not the held Enter that opened the dialog from the palette.
            "enter" if plain && !event.is_held => self.start_fix(window, cx),
            _ => {}
        }
    }

    /// The agent of `fix` works or asks something.
    pub(crate) fn fix_runs(&self, fix: &Fix) -> bool {
        self.sidebar.sessions().iter().any(|s| {
            s.task_id == Some(fix.task_id)
                && matches!(
                    s.state,
                    SessionState::Starting | SessionState::Working | SessionState::NeedsInput
                )
        })
    }

    /// Under the list while findings are picked: how many, Clear and Fix with agent.
    pub(crate) fn pick_bar(
        &self,
        project_id: Ulid,
        picked: usize,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::Div> {
        if picked == 0 {
            return None;
        }
        Some(
            div()
                .flex_none()
                .flex()
                .flex_wrap()
                .items_center()
                .gap(px(space::S))
                .px(px(space::M))
                .py(px(space::S))
                .border_t(px(theme::BORDER_WIDTH))
                .border_color(rgb(theme.divider))
                .child(
                    div()
                        .flex_1()
                        .whitespace_nowrap()
                        .child(meta_line(theme, format!("{picked} picked").into())),
                )
                .child(
                    button("security-unpick", "Clear", theme, false)
                        .focus_stop(theme)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            if let Some(ui) = shell.security.get_mut(&project_id) {
                                ui.view.marked.clear();
                            }
                            cx.notify();
                        })),
                )
                .child(
                    button("security-fix", agent_label(theme), theme, true)
                        .focus_stop_filled(theme)
                        .tooltip(tooltip(
                            theme,
                            "One agent fixes all picked findings in one turn",
                            self.keymap.label(Command::SecurityFix),
                        ))
                        .on_click(cx.listener(move |shell, _, window, cx| {
                            shell.fix_picked(project_id, window, cx);
                        })),
                ),
        )
    }

    /// A switch of the dialog with its label.
    fn fix_switch(
        id: &'static str,
        label: &'static str,
        on: bool,
        enabled: bool,
        set: fn(&mut FixDialog, bool),
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Div {
        div()
            .flex()
            .items_center()
            .gap(px(space::S))
            .text_color(rgb(if enabled {
                theme.text
            } else {
                theme.text_muted
            }))
            .child(
                toggle(id, on, enabled, theme)
                    .when(enabled, |el| el.focusable_bordered(theme))
                    .on_press(
                        enabled,
                        cx.listener(move |shell, _, _, cx| {
                            if let Some(dialog) = shell.fix_dialog.as_mut() {
                                set(dialog, !on);
                            }
                            cx.notify();
                        }),
                    ),
            )
            .child(label)
    }

    pub(crate) fn render_fix(
        &self,
        dialog: &FixDialog,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let default_agent = (self.sidebar.projects().iter())
            .find(|project| project.id == dialog.project_id)
            .and_then(|project| project.default_agent.as_deref());
        let agents = agent_chips(
            task_dialog::agent_rows(dialog.agent.as_deref(), &self.agent_profiles, default_agent),
            "fix-agent",
            |shell, id| {
                if let Some(dialog) = shell.fix_dialog.as_mut() {
                    dialog.agent = (!id.is_empty()).then(|| id.to_owned());
                }
            },
            theme,
            cx,
        );
        let findings: Vec<gpui::Div> = (dialog.findings.iter())
            .map(|f| {
                let (icon, color) = severity_look(f, theme);
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S))
                    .child(icon_svg(icon, theme::ICON_SIZE_SMALL, color))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .child(security_view::explain(f).title),
                    )
                    .child(
                        meta_line(theme, security_view::place_label(f).into())
                            .flex_none()
                            .max_w(relative(0.4))
                            .truncate(),
                    )
            })
            .collect();
        let can = dialog.can_worktree();
        let place = match &dialog.check {
            None if dialog.error.is_some() => "Git could not be read.".to_owned(),
            None => "Reading the Git state…".to_owned(),
            Some(check) if !check.worktree => {
                "This workspace has no Git commit, so the agent changes your files directly."
                    .to_owned()
            }
            Some(check) if !check.missing.is_empty() => format!(
                "Not committed, or in a repo of its own: {}. The agent changes your files directly.",
                few(&check.missing)
            ),
            Some(_) if dialog.worktree => {
                "Your files stay as they are until you merge the task.".to_owned()
            }
            Some(_) => "The agent changes your files directly.".to_owned(),
        };
        let risky: Vec<String> = dialog.risky().map(security_view::place_label).collect();
        let body = dialog_body()
            .text_size(font_size::BODY)
            .child(
                group("Findings", theme).child(
                    div()
                        .id("fix-findings")
                        .max_h(px(theme::SEND_SESSIONS_HEIGHT))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(space::XS))
                        .children(findings),
                ),
            )
            .child(
                group("Agent", theme)
                    .child(div().flex().flex_wrap().gap(px(space::XS)).children(agents)),
            )
            .child(
                group("Where", theme)
                    .child(Self::fix_switch(
                        "fix-worktree",
                        "Work in a separate worktree",
                        dialog.worktree && can,
                        can && !dialog.busy,
                        |dialog, on| dialog.worktree = on,
                        theme,
                        cx,
                    ))
                    .child(meta_line(theme, place.into())),
            )
            .when(!risky.is_empty(), |el| {
                let text = format!("These fixes may break much: {}", few(&risky));
                el.child(
                    div()
                        .flex()
                        .items_start()
                        .gap(px(space::S))
                        .p(px(space::M))
                        .rounded(px(radius::MEDIUM))
                        .bg(rgb(theme.warning_bg))
                        .child(icon_svg(
                            Icon::TriangleAlert,
                            theme::ICON_SIZE_SMALL,
                            theme.status_needs_input,
                        ))
                        .child(meta_line(theme, text.into()).flex_1().min_w_0()),
                )
            })
            .when(dialog.secret, |el| {
                let why = "The agent's provider then sees it. Revoke this key in any case: it stays \
                           in the Git history.";
                el.child(
                    group("Secret", theme)
                        .child(Self::fix_switch(
                            "fix-secrets",
                            "Let the agent read the file with the secret",
                            dialog.allow_secrets,
                            !dialog.busy,
                            |dialog, on| dialog.allow_secrets = on,
                            theme,
                            cx,
                        ))
                        .child(meta_line(theme, why.into())),
                )
            })
            .children(dialog.error.clone().map(|error| error_note(error, theme)));
        let blocked = dialog.blocked();
        let start = if blocked.is_some() {
            let label = if dialog.busy { "Starting…" } else { "Start" };
            disabled_button("fix-start", label, theme, true)
        } else {
            primary_button("fix-start", "Start", Some("↵".to_owned()), theme)
                .focus_stop_filled(theme)
                .on_click(cx.listener(|shell, _, window, cx| shell.start_fix(window, cx)))
        };
        let foot = dialog_foot(theme)
            .child(dialog_hint(
                blocked.unwrap_or("Mkrew scans again when the agent is done"),
                theme,
            ))
            .child(
                button("fix-cancel", "Cancel", theme, false)
                    .focus_stop(theme)
                    .on_click(cx.listener(|shell, _, window, cx| shell.close_fix(window, cx))),
            )
            .child(start);
        let title = match dialog.findings.len() {
            1 => "Fix 1 finding with an agent".to_owned(),
            n => format!("Fix {n} findings with one agent"),
        };
        let panel = floating_panel("fix-dialog", theme)
            .w(px(theme::DIALOG_WIDTH))
            .dialog_root(
                &self.dialog_focus,
                false,
                cx.listener(Self::dialog_guard),
                cx.listener(Self::fix_key_down),
            );
        let panel = dialog_frame(
            panel,
            DialogHead {
                wrap: false,
                icon: Icon::ShieldCheck,
                tone: DialogTone::Normal,
                title: title.into(),
                sub: None,
            },
            Some(
                dialog_close("fix-close", theme)
                    .on_click(cx.listener(|shell, _, window, cx| shell.close_fix(window, cx))),
            ),
            Some(body),
            Some(foot),
            theme,
        );
        Self::modal_shade("fix-dialog-shade", panel, cx)
    }
}
