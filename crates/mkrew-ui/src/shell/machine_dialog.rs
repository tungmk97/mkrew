//! "Connect to a computer" and "Edit <name>" (spec 2026-12-30 §4): checks the connection with
//! the ssh command the window will use, then saves `machines.toml` and opens the window.

use crate::*;
use mkrew_ui::connect::connect_machine;
use mkrew_ui::machine_dialog::{Failure, MachineDialog};
use mkrew_ui::machines::Field;

impl Shell {
    /// Opens the dialog, empty or for `editing`. A broken `machines.toml` is shown on the
    /// Machines page instead. From Settings, unsaved prompt text is asked about first.
    pub(crate) fn open_machine_dialog(
        &mut self,
        editing: Option<Machine>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.target.is_machine() {
            return;
        }
        if self.machines.is_err() {
            return self.show_machines_page(window, cx);
        }
        let from_settings = self.settings_dialog.is_some();
        let open = move |shell: &mut Self, window: &mut Window, cx: &mut Context<'_, Self>| {
            if from_settings {
                shell.close_settings_dialog(window, cx);
            }
            shell.close_menus();
            shell.machine_dialog = Some(match &editing {
                Some(machine) => MachineDialog::edit(machine, from_settings),
                None => MachineDialog::connect(from_settings),
            });
            window.focus(&shell.dialog_focus, cx);
            cx.notify();
        };
        if from_settings {
            self.leave_prompt_draft(Box::new(open), window, cx);
        } else {
            open(self, window, cx);
        }
    }

    /// Closes it; a check in flight is dropped by its id.
    pub(crate) fn close_machine_dialog(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let back = (self.machine_dialog.take()).is_some_and(|dialog| dialog.back_to_settings);
        if back {
            self.show_machines_page(window, cx);
        } else {
            self.focus_pane(window, cx);
        }
        cx.notify();
    }

    /// Typing edits the field, Tab walks the fields then the buttons, Enter connects, Esc
    /// closes.
    pub(crate) fn machine_dialog_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let m = event.keystroke.modifiers;
        let edge = (self.machine_dialog.as_ref()).is_none_or(|dialog| dialog.at_edge(!m.shift));
        if self.dialog_nav(event, edge, window, cx, |shell, forward| {
            if let Some(dialog) = shell.machine_dialog.as_mut() {
                dialog.enter(forward);
            }
        }) {
            return;
        }
        cx.stop_propagation();
        let on_control = self.dialog_control_focused(window);
        let Some(key) = base_dialog::key(&event.keystroke) else {
            if event.keystroke.key == "tab"
                && !(m.control || m.alt || m.platform)
                && !on_control
                && let Some(dialog) = self.machine_dialog.as_mut()
            {
                dialog.step(!m.shift);
                cx.notify();
            }
            return;
        };
        if on_control && !matches!(key, base_dialog::Key::Close | base_dialog::Key::Save) {
            return;
        }
        match &key {
            base_dialog::Key::Close => return self.close_machine_dialog(window, cx),
            base_dialog::Key::Save => return self.check_machine(window, cx),
            base_dialog::Key::Paste => {
                let text = cx.read_from_clipboard().and_then(|item| item.text());
                if let (Some(text), Some(dialog)) = (text, self.machine_dialog.as_mut()) {
                    dialog.insert(&text);
                }
            }
            base_dialog::Key::Edit(_) | base_dialog::Key::Insert(_) => {
                if let Some(dialog) = self.machine_dialog.as_mut() {
                    if let base_dialog::Key::Edit(edit) = &key {
                        copy_selection(edit, dialog.input(dialog.field), cx);
                    }
                    dialog.key(&key);
                }
            }
        }
        cx.notify();
    }

    /// The machine list as the file has it now, for the open dialog. A broken file is said
    /// there, so the typed text stays; `None` then.
    fn dialog_machines(&mut self) -> Option<Machines> {
        if let Some(machines) = self.reload_machines() {
            self.machines = Ok(machines.clone());
            return Some(machines);
        }
        if let (Some(dialog), Err(text)) = (self.machine_dialog.as_mut(), &self.machines) {
            dialog.failed(Failure::plain(text.clone()));
        }
        None
    }

    /// Connect / Save: tries the address off the UI thread, then saves it.
    fn check_machine(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if (self.machine_dialog.as_ref()).is_none_or(MachineDialog::checking) {
            return;
        }
        let machines = self.dialog_machines();
        let begun = (self.machine_dialog.as_mut())
            .zip(machines)
            .and_then(|(dialog, machines)| dialog.begin(&machines));
        cx.notify();
        let Some((id, machine)) = begun else {
            // The refused field takes the keyboard, also after a click on the button.
            window.focus(&self.dialog_focus, cx);
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let probe = machine.clone();
            // The test connection is dropped there: dropping ends its ssh.
            let checked = cx
                .background_executor()
                .spawn(async move { connect_machine(&probe).map(drop) })
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let Some(dialog) = (shell.machine_dialog.as_mut()).filter(|d| d.is_mine(id)) else {
                    return;
                };
                match checked {
                    Ok(()) => shell.save_machine(machine, window, cx),
                    Err(error) => {
                        dialog.failed(error.into());
                        cx.notify();
                    }
                }
            });
        })
        .detach();
    }

    /// "Save anyway": without a check, for a computer that is off now.
    fn save_machine_unchecked(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let machines = self.dialog_machines();
        let machine = (self.machine_dialog.as_mut())
            .zip(machines)
            .and_then(|(dialog, machines)| dialog.validate(&machines));
        match machine {
            Some(machine) => self.save_machine(machine, window, cx),
            None => {
                window.focus(&self.dialog_focus, cx);
                cx.notify();
            }
        }
    }

    /// Writes `machine` into the file as it is now, closes the dialog and opens the window (an
    /// edit starts a running one again).
    fn save_machine(&mut self, machine: Machine, window: &mut Window, cx: &mut Context<'_, Self>) {
        // Read again: a check takes seconds.
        let Some(mut machines) = self.dialog_machines() else {
            cx.notify();
            return;
        };
        let Some(dialog) = self.machine_dialog.as_mut() else {
            return;
        };
        let editing = dialog.editing.clone();
        let old = editing
            .as_deref()
            .and_then(|name| machines.get(name))
            .cloned();
        let accepted = match &editing {
            Some(name) => machines.update(name, machine.clone()),
            None => machines.add(machine.clone()),
        };
        if let Err(invalid) = accepted {
            dialog.refused(invalid);
            cx.notify();
            return;
        }
        if let Err(error) = machines.save(&self.config_dir) {
            dialog.failed(Failure::plain(format!(
                "Cannot write machines.toml: {error}"
            )));
            cx.notify();
            return;
        }
        self.machines = Ok(machines);
        self.close_machine_dialog(window, cx);
        if editing.is_none() {
            self.open_machine(&machine.name);
        } else if old.as_ref() != Some(&machine) {
            self.restart_machine(&machine.name, cx);
        }
        self.sync_tray(true, cx);
    }

    pub(crate) fn render_machine_dialog(
        &self,
        dialog: &MachineDialog,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let checking = dialog.checking();
        let typing = self.dialog_focus.is_focused(window) && !checking;
        let field = |field: Field, label: &'static str, id: &'static str, hint: &'static str| {
            let refusal = (dialog.invalid.as_ref()).filter(|invalid| invalid.field == field);
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(meta_line(theme, label.into()))
                .child(caret_field(
                    id,
                    dialog.input(field),
                    hint,
                    typing && dialog.field == field,
                    theme,
                    cx,
                    move |shell, caret| {
                        if let Some(dialog) = shell.machine_dialog.as_mut() {
                            dialog.click(field, caret.at, caret.extend, caret.clicks);
                        }
                    },
                ))
                .children(refusal.map(|invalid| {
                    div()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.danger_text))
                        .child(invalid.message.clone())
                }))
        };
        let name = match &dialog.editing {
            None => field(Field::Name, "Name", "machine-name", "Home PC"),
            Some(name) => div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(meta_line(theme, "Name".into()))
                .child(dialog_text(name.clone(), theme))
                .children(
                    (dialog.invalid.as_ref())
                        .filter(|invalid| invalid.field == Field::Name)
                        .map(|invalid| error_note(invalid.message.clone(), theme)),
                ),
        };
        let chevron = if dialog.advanced {
            Icon::ChevronDown
        } else {
            Icon::ChevronRight
        };
        let body = dialog_body()
            .child(field(
                Field::Host,
                "Host",
                "machine-host",
                "user@host or an SSH alias",
            ))
            .child(name)
            .child(
                quiet_button(
                    "machine-advanced",
                    icon_text(chevron, "Advanced", theme.text_muted),
                    theme,
                )
                .self_start()
                // Its text lines up with the labels, not its hover box.
                .ml(px(-space::M))
                .focus_stop(theme)
                .on_click(cx.listener(|shell, _, window, cx| {
                    if let Some(dialog) = shell.machine_dialog.as_mut() {
                        dialog.toggle_advanced();
                    }
                    window.focus(&shell.dialog_focus, cx);
                    cx.notify();
                })),
            )
            .children(
                (dialog.advanced)
                    .then(|| field(Field::Mk, "mk path (optional)", "machine-mk", "mk")),
            )
            .children(dialog.failure.as_ref().map(|failure| {
                let text = match &failure.hint {
                    Some(hint) => format!("{}\n{hint}", failure.reason),
                    None => failure.reason.clone(),
                };
                error_note(text, theme)
            }))
            .child(meta_line(
                theme,
                "The other computer needs Mkrew, an SSH server and this computer's SSH key.".into(),
            ));
        let (title, action, tip) = match &dialog.editing {
            Some(name) => (
                format!("Edit {name}"),
                "Save",
                "Check the connection and save",
            ),
            None => (
                "Connect to a computer".to_owned(),
                "Connect",
                "Check the connection and open its window",
            ),
        };
        let foot = dialog_foot(theme)
            .children(dialog.failure.is_some().then(|| {
                quiet_button("machine-save-anyway", "Save anyway", theme)
                    .focus_stop(theme)
                    .tooltip(tooltip(
                        theme,
                        "Save without a connection, for a computer that is off",
                        "",
                    ))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.save_machine_unchecked(window, cx);
                    }))
            }))
            .child(
                button("machine-cancel", "Cancel", theme, false)
                    .focus_stop(theme)
                    .tooltip(tooltip(theme, "Close without saving", "Esc"))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.close_machine_dialog(window, cx);
                    })),
            )
            .child(if checking {
                disabled_button("machine-connect", "Connecting…", theme, true)
            } else {
                primary_button("machine-connect", action, Some("↵".to_owned()), theme)
                    .focus_stop_filled(theme)
                    .tooltip(tooltip(theme, tip, "Enter"))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.check_machine(window, cx);
                    }))
            });
        let panel = dialog_frame(
            floating_panel("machine-dialog", theme)
                .w(px(theme::DIALOG_WIDTH))
                .dialog_root(
                    &self.dialog_focus,
                    true,
                    cx.listener(Self::dialog_guard),
                    cx.listener(Self::machine_dialog_key_down),
                )
                .relative()
                .child(self.typing(&self.dialog_focus, Self::machine_dialog_key_down, cx)),
            DialogHead {
                wrap: false,
                icon: Icon::Server,
                tone: DialogTone::Normal,
                title: title.into(),
                sub: None,
            },
            Some(dialog_close("machine-close", theme).on_click(cx.listener(
                |shell, _, window, cx| {
                    shell.close_machine_dialog(window, cx);
                },
            ))),
            Some(body),
            Some(foot),
            theme,
        );
        Self::modal_shade("machine-shade", panel, cx)
    }
}
