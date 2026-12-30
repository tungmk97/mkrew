//! This computer's window as the launcher (spec 2026-10-29 §4.5, §6.2): the machine windows it
//! starts, the states they report, and the Settings → Machines page that lists, opens, edits and
//! removes them. The tray and palette entries read the same list.

use crate::*;
use mkrew_ui::launcher::Restart;
use mkrew_ui::settings_dialog::Tab;

/// Key of the Machines page's own error in the dialog's `errors` (a file that cannot be
/// written).
const PAGE_ERROR: &str = "machines";

/// How long after an edit a closing window opens again. Past this the user kept it open to
/// work, and closing it means closing it.
const REOPEN_WITHIN: Duration = Duration::from_secs(60);

/// The blocks around the machine cards sit `space::S` in, like the titles of the other Settings
/// pages.
fn inset(block: impl IntoElement) -> gpui::AnyElement {
    div().px(px(space::S)).child(block).into_any_element()
}

/// The dot before a state: green connected, amber connecting, red not reachable or another
/// version, muted for a closed window. The word always comes with it (§11).
pub(crate) fn state_color(theme: &Theme, state: Option<&MachineState>) -> u32 {
    match state {
        Some(MachineState::Connected) => theme.status_done,
        Some(MachineState::Unreachable(_) | MachineState::Version(_)) => theme.status_exited,
        Some(MachineState::Closed) => theme.text_muted,
        _ => theme.status_needs_input,
    }
}

impl Shell {
    /// Start of Mkrew: a window for every machine of the list (not for one that runs already).
    pub(crate) fn start_machines(&mut self) {
        let (Some((launcher, _)), Ok(machines)) = (self.launcher.as_mut(), &self.machines) else {
            return;
        };
        for machine in &machines.list {
            launcher.start(&machine.name);
        }
    }

    /// Asks every machine window this one started to quit (Quit, update install, closing this
    /// window): each asks about its own unsaved Files changes and exits by itself.
    pub(crate) fn close_machines(&mut self) {
        self.machine_reopen.clear();
        if let Some((launcher, _)) = self.launcher.as_mut() {
            launcher.close_all();
        }
    }

    /// Whether a machine window this one started still runs.
    pub(crate) fn machines_open(&mut self) -> bool {
        (self.launcher.as_mut()).is_some_and(|(launcher, _)| launcher.any_running())
    }

    /// Takes the state lines the children wrote since the last tick.
    pub(crate) fn poll_machines(&mut self, cx: &mut Context<'_, Self>) {
        if self.launcher.is_none() {
            return;
        }
        if let Some((launcher, _)) = self.launcher.as_mut() {
            let now = Instant::now();
            self.machine_reopen.retain(|(name, until)| {
                if launcher.is_running(name) {
                    return now < *until;
                }
                launcher.open(name);
                false
            });
        }
        // A broken file fixed by hand: read again while the Machines page shows it (one small
        // file per tick, only then), so the error goes without a restart.
        let viewing = (self.settings_dialog.as_ref()).is_some_and(|d| d.tab == Tab::Machines);
        if viewing
            && self.machines.is_err()
            && let Ok(machines) = Machines::load(&self.config_dir)
        {
            self.machines = Ok(machines);
            self.start_machines();
            self.sync_tray(true, cx);
            cx.notify();
        }
        let Some((_, states)) = &self.launcher else {
            return;
        };
        let mut changed = false;
        while let Ok((name, state)) = states.try_recv() {
            changed |= self.machine_states.insert(name, state.clone()) != Some(state);
        }
        if changed {
            self.sync_tray(true, cx);
            cx.notify();
        }
    }

    /// What the page and the tray say about `name`: a window this launcher did not start (or
    /// never) counts as closed; Open raises or starts it.
    fn machine_state_label(&self, name: &str) -> String {
        (self.machine_states.get(name)).map_or_else(|| MachineState::Closed.label(), |s| s.label())
    }

    /// The tray menu's machine lines: name and the short state (the reason stays on the page).
    pub(crate) fn tray_machines(&self) -> Vec<(String, String)> {
        let Ok(machines) = &self.machines else {
            return Vec::new();
        };
        (machines.list.iter())
            .map(|machine| {
                let state = self.machine_states.get(&machine.name);
                let label = state.map_or("Window closed", MachineState::short_label);
                (machine.name.clone(), label.to_owned())
            })
            .collect()
    }

    /// The palette's "Machine: Open <name>" entries.
    pub(crate) fn machine_names(&self) -> Vec<String> {
        (self.machines.iter())
            .flat_map(|machines| machines.list.iter().map(|machine| machine.name.clone()))
            .collect()
    }

    /// Opens or raises the window of the machine at `index` of the list (tray, palette).
    pub(crate) fn open_machine_at(&mut self, index: usize) {
        let name = (self.machines.as_ref().ok())
            .and_then(|machines| machines.list.get(index))
            .map(|machine| machine.name.clone());
        if let Some(name) = name {
            self.open_machine(&name);
        }
    }

    pub(crate) fn open_machine(&mut self, name: &str) {
        if let Some((launcher, _)) = self.launcher.as_mut() {
            launcher.open(name);
        }
    }

    /// Settings on the Machines page.
    pub(crate) fn show_machines_page(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_settings_dialog(window, cx);
        if let Some(dialog) = &mut self.settings_dialog {
            let _ = dialog.set_tab(Tab::Machines);
        }
    }

    /// The address of `name` changed: its window starts again with the new one.
    pub(crate) fn restart_machine(&mut self, name: &str, cx: &mut Context<'_, Self>) {
        let Some((launcher, _)) = self.launcher.as_mut() else {
            return;
        };
        match launcher.restart(name) {
            Restart::NotRunning => {}
            Restart::Asked => {
                let until = Instant::now() + REOPEN_WITHIN;
                // A second edit before the window answered: one reopening, not two.
                (self.machine_reopen)
                    .retain(|(reopen, _)| !mkrew_ui::machines::same_name(reopen, name));
                self.machine_reopen.push((name.to_owned(), until));
            }
            Restart::Elsewhere => {
                self.toast_info(
                    format!("Close and reopen {name} to use the new address."),
                    cx,
                );
            }
        }
    }

    /// The file as it is now: another editor may have changed it since the last read. A broken
    /// one is kept as the error and never written.
    pub(crate) fn reload_machines(&mut self) -> Option<Machines> {
        match Machines::load(&self.config_dir) {
            Ok(machines) => Some(machines),
            Err(text) => {
                self.machines = Err(text);
                None
            }
        }
    }

    /// Remove: asks, then ends that machine's window and deletes its line.
    fn ask_remove_machine(
        &mut self,
        name: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Critical,
            &format!("Remove “{name}”?"),
            Some(
                "Its window closes and its line is deleted from machines.toml. \
                 The other computer and its agents are not touched.",
            ),
            &workspace_menu::REMOVE_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if task_dialog::confirms_delete(answer.await.ok()) {
                let _ = this.update(cx, |shell, cx| shell.remove_machine(&name, cx));
            }
        })
        .detach();
    }

    fn remove_machine(&mut self, name: &str, cx: &mut Context<'_, Self>) {
        let Some(mut machines) = self.reload_machines() else {
            cx.notify();
            return;
        };
        machines.remove(name);
        match machines.save(&self.config_dir) {
            Ok(()) => {
                if let Some((launcher, _)) = self.launcher.as_mut() {
                    launcher.close(name);
                }
                self.machine_states.remove(name);
                (self.machine_reopen)
                    .retain(|(reopen, _)| !mkrew_ui::machines::same_name(reopen, name));
                self.machines = Ok(machines);
                if let Some(dialog) = &mut self.settings_dialog {
                    dialog.errors.remove(PAGE_ERROR);
                }
                self.sync_tray(true, cx);
            }
            Err(error) => {
                if let Some(dialog) = &mut self.settings_dialog {
                    dialog.errors.insert(
                        PAGE_ERROR.into(),
                        format!("Cannot write machines.toml: {error}"),
                    );
                }
            }
        }
        cx.notify();
    }

    /// The body of the Machines tab (spec §6.2).
    pub(crate) fn render_machines_page(
        &self,
        dialog: &SettingsDialog,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        if self.target.is_machine() {
            return vec![
                meta_line(
                    theme,
                    "Machines are managed in This computer's window.".into(),
                )
                .into_any_element(),
            ];
        }
        let machines = match &self.machines {
            Ok(machines) => machines,
            Err(text) => return vec![inset(self.error_line(text.clone(), theme))],
        };
        let mut page: Vec<gpui::AnyElement> = Vec::new();
        if let Some(error) = dialog.errors.get(PAGE_ERROR) {
            page.push(inset(self.error_line(error.clone(), theme)));
        }
        if machines.list.is_empty() {
            page.push(inset(meta_line(
                theme,
                "No other computers yet. Connect to one to work on its agents from here.".into(),
            )));
        }
        page.extend((machines.list.iter()).map(|machine| self.machine_row(machine, theme, cx)));
        let add = if machines.list.is_empty() {
            button("machine-add", "Connect to a computer…", theme, true).focus_stop_filled(theme)
        } else {
            secondary_button("machine-add", "Connect to a computer…", theme)
                .focusable_bordered(theme)
        };
        page.push(inset(div().flex().child(add.on_click(cx.listener(
            |shell, _, window, cx| shell.open_machine_dialog(None, window, cx),
        )))));
        page.push(inset(meta_line(
            theme,
            "The other computer needs Mkrew, an SSH server and this computer's SSH key.".into(),
        )));
        page
    }

    /// A page's error line (the Machines page's broken file, the Prompts page's failed write).
    pub(crate) fn error_line(&self, text: String, theme: &Theme) -> gpui::AnyElement {
        error_note(text, theme).into_any_element()
    }

    /// One machine: name, host (and `mk`), state with its dot, Open, Edit and Remove.
    fn machine_row(
        &self,
        machine: &Machine,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let state = self.machine_states.get(&machine.name);
        let color = state_color(theme, state);
        let source = match &machine.mk {
            Some(mk) => format!("{} · {mk}", machine.host),
            None => machine.host.clone(),
        };
        let (open_name, remove_name) = (machine.name.clone(), machine.name.clone());
        let edited = machine.clone();
        div()
            .id(SharedString::from(format!("machine-row-{}", machine.name)))
            .flex()
            .items_center()
            .gap(px(space::M))
            .px(px(space::L))
            .py(px(space::M))
            .rounded(px(radius::LARGE))
            .bg(rgb(theme.surface))
            .border(px(theme::BORDER_WIDTH))
            .border_color(gpui::rgba(theme.layer[1]))
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .child(
                        div()
                            .text_size(font_size::BODY)
                            .font_weight(FontWeight(weight::MEDIUM))
                            .text_color(rgb(theme.text))
                            .child(machine.name.clone()),
                    )
                    .child(meta_line(theme, source.into()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::S))
                            .text_size(font_size::META)
                            .text_color(rgb(theme.text_muted))
                            .child(status_dot(color, false))
                            .child(
                                div()
                                    .min_w_0()
                                    .child(self.machine_state_label(&machine.name)),
                            ),
                    ),
            )
            .child(
                secondary_button("machine-open", "Open", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        shell.open_machine(&open_name);
                        cx.notify();
                    })),
            )
            .child(
                secondary_button("machine-edit", "Edit", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_machine_dialog(Some(edited.clone()), window, cx);
                    })),
            )
            .child(
                danger_button("machine-remove", "Remove", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.ask_remove_machine(remove_name.clone(), window, cx);
                    })),
            )
            .into_any_element()
    }
}
