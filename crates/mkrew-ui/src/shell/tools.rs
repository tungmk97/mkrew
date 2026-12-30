//! Tools panes (SPEC §20T): their state in the window, the runs and the keys.

use super::plain_editor::{EditorSlot, EditorView};
use crate::*;
use gpui::ClipboardItem;
use mkrew_ui::db_view;
use mkrew_ui::tools_view::{self, Field as ToolField, Tool, ToolsPane};

/// One Tools pane, keyed by its leaf id in `Shell.tools`.
pub(crate) struct ToolsUi {
    pub(crate) project: Ulid,
    pub(crate) model: ToolsPane,
    /// The pane's keyboard; `model.field` says which field gets the keys.
    pub(crate) focus: FocusHandle,
    pub(crate) input: EditorView,
    pub(crate) output: EditorView,
    pub(crate) list_scroll: ScrollHandle,
    pub(crate) rows_scroll: ScrollHandle,
    /// The Copy button that says "Copied" (`Some(None)`: the one of the whole result), and the
    /// number of that copy.
    pub(crate) copied: Option<Option<usize>>,
    copies: u64,
    /// The last paste was over the input limit.
    pub(crate) refused: bool,
    /// The field that was drawn last, for the input method.
    pub(crate) typed_in: Cell<(Option<Tool>, ToolField)>,
    /// The timer that keeps "3 minutes ago" true is running.
    ticking: bool,
}

impl ToolsUi {
    fn fresh_views(&mut self) {
        self.input = EditorView::new();
        self.output = EditorView::new();
        self.rows_scroll = ScrollHandle::new();
        self.output.code = self.model.output().and_then(|output| output.code.clone());
        self.copied = None;
        self.refused = false;
    }
}

impl Shell {
    /// What the tab and the drag card of pane `id` say.
    pub(crate) fn tools_title(&self, id: Ulid) -> &'static str {
        (self.tools.get(&id))
            .and_then(|ui| ui.model.tool())
            .map_or("Tools", Tool::name)
    }

    pub(crate) fn focused_tools(&self, window: &Window) -> Option<Ulid> {
        match self.focused_key(window)? {
            PaneKey::Tools(id) => Some(id),
            _ => None,
        }
    }

    /// Every Tools leaf has its state and only those (like `sync_e2es`).
    pub(crate) fn sync_tools(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mut leaves: Vec<(Ulid, Ulid, Option<Tool>)> = Vec::new();
        for (project, tabs) in &self.tabs {
            // Tabs still loading list no leaves yet: their panes keep their state.
            if self.loading_tabs.contains(project) {
                continue;
            }
            for tab in tabs.tabs() {
                let Some(layout) = tab.layout() else { continue };
                for key in tab.keys() {
                    if let Some(Leaf::Tools { tools, id }) = layout.leaf_of(&key) {
                        leaves.push((*id, *project, Tool::from_id(tools)));
                    }
                }
            }
        }
        let (tabs, loading) = (&self.tabs, &self.loading_tabs);
        self.tools.retain(|id, ui| {
            !db_view::pane_is_gone(
                leaves.iter().any(|(leaf, ..)| leaf == id),
                tabs.contains_key(&ui.project),
                loading.contains(&ui.project),
            )
        });
        for (id, project, tool) in leaves {
            if let Some(ui) = self.tools.get_mut(&id) {
                ui.project = project;
                continue;
            }
            let model = ToolsPane::new(tool);
            let ui = ToolsUi {
                project,
                typed_in: Cell::new((model.tool(), model.field)),
                ticking: false,
                model,
                focus: cx.focus_handle(),
                input: EditorView::new(),
                output: EditorView::new(),
                list_scroll: ScrollHandle::new(),
                rows_scroll: ScrollHandle::new(),
                copied: None,
                copies: 0,
                refused: false,
            };
            self.tools.insert(id, ui);
            self.run_tool(id, false, window, cx);
        }
        // Panes that came on screen: their distances to now stood still meanwhile.
        let shown: Vec<Ulid> = self.tools.keys().copied().collect();
        for id in shown {
            self.tick_tool(id, cx);
        }
    }

    /// Keeps the distances to now of the shown result true while the pane is on screen.
    fn tick_tool(&mut self, id: Ulid, cx: &mut Context<'_, Self>) {
        let shown = self.keys_on_screen().contains(&PaneKey::Tools(id));
        let Some(ui) = self.tools.get_mut(&id) else {
            return;
        };
        if ui.ticking || !shown || !ui.model.has_clock() {
            return;
        }
        ui.ticking = true;
        if ui.model.refresh(status::now_ms(), &chrono::Local) {
            cx.notify();
        }
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(theme::TOOLS_TICK).await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(ui) = shell.tools.get_mut(&id) {
                    ui.ticking = false;
                    shell.tick_tool(id, cx);
                }
            });
        })
        .detach();
    }

    /// A click on one of the pane's buttons gives the keyboard back to the field; a button
    /// pressed with the keyboard keeps it.
    pub(crate) fn after_tool_click(
        &self,
        id: Ulid,
        event: &gpui::ClickEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if !event.is_keyboard()
            && let Some(ui) = self.tools.get(&id)
        {
            window.focus(&ui.focus, cx);
        }
    }

    /// Opens `tool` (`None`: the list): in the Tools pane of the shown tab, else right of the
    /// focused pane, else in a new tab.
    pub(crate) fn open_tools(
        &mut self,
        tool: Option<Tool>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let scope = self.tab_scope(window);
        let tab = scope.and_then(|(project, tab_id)| self.tabs.get(&project)?.tab(tab_id));
        let open = tab.and_then(mkrew_ui::tabs::tools_pane_of);
        if let (Some((project, _)), Some(id)) = (scope, open) {
            self.set_tool(id, tool, window, cx);
            self.show_pane(project, &PaneKey::Tools(id), window, cx);
            return;
        }
        let at = (scope.zip(self.focused_key(window)))
            .map(|((project, _), key)| (project, key, Edge::Right));
        self.place_new_leaf(Leaf::tools(tool), at, None, window, cx);
    }

    pub(crate) fn close_tools_pane(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(project) = self.tools.get(&id).map(|ui| ui.project) {
            self.remove_leaf(project, PaneKey::Tools(id), window, cx);
        }
    }

    /// Shows `tool` in the pane; the leaf follows, so a restart comes back to it.
    pub(crate) fn set_tool(
        &mut self,
        id: Ulid,
        tool: Option<Tool>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.tools.get_mut(&id) else {
            return;
        };
        ui.model.open(tool);
        ui.fresh_views();
        window.focus(&ui.focus, cx);
        let project = ui.project;
        let write = (self.tabs.get_mut(&project)).and_then(|tabs| {
            tabs.update_leaf(&PaneKey::Tools(id), |leaf| {
                if let Leaf::Tools { tools, .. } = leaf {
                    *tools = tool.map_or("", Tool::id).to_owned();
                }
            })
        });
        if let Some(write) = write {
            self.save_layout(project, write, window, cx);
        }
        self.run_tool(id, false, window, cx);
        self.tick_tool(id, cx);
        cx.notify();
    }

    pub(crate) fn tools_command(
        &mut self,
        command: Command,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match command {
            Command::ToolsOpen => self.open_tools(None, window, cx),
            Command::ToolsCopy => {
                if let Some(id) = self.focused_tools(window) {
                    self.copy_tool(id, None, cx);
                }
            }
            _ => {}
        }
    }

    /// The pane's keys go to `field`.
    pub(crate) fn focus_tool_field(
        &mut self,
        id: Ulid,
        field: ToolField,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.tools.get_mut(&id) {
            ui.model.field = field;
            window.focus(&ui.focus, cx);
            cx.notify();
        }
    }

    /// The caret goes to the place the error names.
    pub(crate) fn go_to_tool_error(
        &mut self,
        id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.tools.get_mut(&id)
            && let Some(line) = ui.model.go_to_error()
        {
            (ui.input.scroll).scroll_to_item(line, ScrollStrategy::Nearest);
            window.focus(&ui.focus, cx);
            cx.notify();
        }
    }

    /// Something of the shown tool changed through a button.
    pub(crate) fn change_tool(
        &mut self,
        id: Ulid,
        change: impl FnOnce(&mut ToolsPane),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(ui) = self.tools.get_mut(&id) {
            change(&mut ui.model);
            ui.refused = false;
            self.run_tool(id, false, window, cx);
            cx.notify();
        }
    }

    /// Runs the shown tool off the UI thread; `delayed` waits for typing to pause. One run is out
    /// at a time, and the newest text follows it.
    pub(crate) fn run_tool(
        &mut self,
        id: Ulid,
        delayed: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some((tool, serial)) = self.tools.get(&id).and_then(|ui| {
            let tool = ui.model.tool()?;
            Some((tool, ui.model.serial(tool)))
        }) else {
            return;
        };
        let background = cx.background_executor().clone();
        cx.spawn_in(window, async move |this, cx| {
            if delayed {
                background.timer(theme::TOOLS_RUN_DELAY).await;
                // Typed on meanwhile: the timer of the last key runs it.
                let newest = this.update(cx, |shell, _| {
                    (shell.tools.get(&id)).is_some_and(|ui| ui.model.serial(tool) == serial)
                });
                if !matches!(newest, Ok(true)) {
                    return;
                }
            }
            loop {
                let job = this.update(cx, |shell, _| shell.tools.get_mut(&id)?.model.start(tool));
                let Ok(Some(job)) = job else {
                    return;
                };
                let serial = job.serial;
                let now = status::now_ms();
                let result = background
                    .spawn(async move { tools_view::run(&job, now, &chrono::Local) })
                    .await;
                let again = this.update(cx, |shell, cx| {
                    let Some(ui) = shell.tools.get_mut(&id) else {
                        return false;
                    };
                    let again = ui.model.finish(tool, serial, result);
                    if ui.model.tool() == Some(tool) {
                        ui.output.code = ui.model.output().and_then(|output| output.code.clone());
                    }
                    shell.tick_tool(id, cx);
                    cx.notify();
                    again
                });
                if !matches!(again, Ok(true)) {
                    return;
                }
            }
        })
        .detach();
    }

    /// Copies the result, or the value of one row; the button says so for a moment.
    pub(crate) fn copy_tool(&mut self, id: Ulid, row: Option<usize>, cx: &mut Context<'_, Self>) {
        let Some(ui) = self.tools.get_mut(&id) else {
            return;
        };
        let text = match row {
            Some(row) => ui.model.copy_row(row),
            None => ui.model.copy_text(),
        };
        let Some(text) = text else {
            return;
        };
        cx.write_to_clipboard(ClipboardItem::new_string(text));
        ui.copied = Some(row);
        ui.copies += 1;
        let copy = ui.copies;
        cx.notify();
        cx.spawn(async move |this, cx| {
            cx.background_executor().timer(theme::TOOLS_COPIED).await;
            let _ = this.update(cx, |shell, cx| {
                if let Some(ui) = shell.tools.get_mut(&id).filter(|ui| ui.copies == copy) {
                    ui.copied = None;
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Text input (IME) for the fields: the focused pane's.
    pub(crate) fn tools_field_key(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if let Some(id) = self.focused_tools(window) {
            self.tools_key_down(id, event, window, cx);
        }
    }

    pub(crate) fn tools_key_down(
        &mut self,
        id: Ulid,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.tools.get_mut(&id) else {
            return;
        };
        let keystroke = &event.keystroke;
        let (key, m) = (keystroke.key.as_str(), keystroke.modifiers);
        let plain = !m.modified();
        // Keys also bubble up from the pane's buttons: those keep Enter and Space.
        let on_root = ui.focus.is_focused(window);
        let tool = ui.model.tool();
        if key == "tab" && !(m.control || m.alt || m.platform) {
            cx.stop_propagation();
            return self.tools_tab(id, !m.shift, window, cx);
        }
        if key == "enter" && m.secondary() && !m.alt && !m.shift && tool == Some(Tool::Generate) {
            cx.stop_propagation();
            return self.change_tool(id, ToolsPane::changed, window, cx);
        }
        if key == "escape" && plain {
            cx.stop_propagation();
            if !on_root {
                window.focus(&ui.focus, cx);
                cx.notify();
            } else if tool.is_some() {
                self.set_tool(id, None, window, cx);
            } else {
                ui.model.search.clear();
                ui.model.searched();
                cx.notify();
            }
            return;
        }
        if !on_root {
            return;
        }
        if tool.is_none() {
            match key {
                "up" | "down" if plain => {
                    ui.model.step(if key == "up" { -1 } else { 1 });
                    ui.list_scroll.scroll_to_item(ui.model.picked_at());
                    cx.stop_propagation();
                    cx.notify();
                    return;
                }
                "enter" if plain => {
                    cx.stop_propagation();
                    if let Some(tool) = ui.model.picked() {
                        self.set_tool(id, Some(tool), window, cx);
                    }
                    return;
                }
                _ => {}
            }
        }
        let field = ui.model.field;
        let slot = match field {
            ToolField::Input => EditorSlot::ToolInput(id),
            ToolField::Output => EditorSlot::ToolOutput(id),
            ToolField::Search | ToolField::Compare | ToolField::Count | ToolField::Length => {
                let Some(edit) = field_edit(keystroke, cx) else {
                    return;
                };
                cx.stop_propagation();
                if let Some(input) = ui.model.line_field() {
                    let before = input.as_str().to_owned();
                    edit.apply(input, cx);
                    if input.as_str() != before {
                        match field {
                            ToolField::Search => ui.model.searched(),
                            ToolField::Count | ToolField::Length => {
                                ui.model.changed();
                                self.run_tool(id, true, window, cx);
                            }
                            _ => {}
                        }
                    }
                }
                cx.notify();
                return;
            }
        };
        let pastes = editor::edit_key(keystroke) == Some(EditKey::Paste);
        if pastes && field == ToolField::Input {
            let text = cx.read_from_clipboard().and_then(|item| item.text());
            ui.refused = text.is_some_and(|text| !ui.model.fits(&text));
            if ui.refused {
                cx.stop_propagation();
                cx.notify();
                return;
            }
        }
        if self.plain_editor_key(slot, event, cx) == Some(true) {
            if let Some(ui) = self.tools.get_mut(&id) {
                ui.model.changed();
                ui.refused = false;
            }
            self.run_tool(id, !pastes, window, cx);
        }
    }

    /// Tab and Shift+Tab inside the pane: its fields (they have no focus handle of their own),
    /// then the buttons, and round again.
    fn tools_tab(
        &mut self,
        id: Ulid,
        forward: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(ui) = self.tools.get_mut(&id) else {
            return;
        };
        cx.notify();
        let fields = ui.model.fields();
        if ui.focus.is_focused(window) {
            let at = (fields.iter()).position(|field| *field == ui.model.field);
            let next = at.and_then(|at| at.checked_add_signed(if forward { 1 } else { -1 }));
            if let Some(field) = next.and_then(|next| fields.get(next)) {
                ui.model.field = *field;
                return;
            }
        }
        if forward {
            window.focus_next(cx);
        } else {
            window.focus_prev(cx);
        }
        // Past the last button, or none before the first field.
        if !ui.focus.contains_focused(window, cx) || ui.focus.is_focused(window) {
            window.focus(&ui.focus, cx);
            let end = if forward {
                fields.first()
            } else {
                fields.last()
            };
            if let Some(field) = end {
                ui.model.field = *field;
            }
        }
    }
}
