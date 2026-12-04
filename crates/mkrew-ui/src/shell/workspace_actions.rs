//! Workspace actions: add, menus, open in Zed/Explorer, settings, theme, archive.

use crate::*;

impl Shell {
    /// Opens the "Add workspace" dialog (ADR 0076): a local folder, or a clone of a repository.
    pub(crate) fn add_workspace(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.connection.is_none() {
            return;
        }
        let machine = self.machine_name().map(str::to_owned);
        self.add_workspace = Some(CloneDialog::new(
            self.clone_parent(self.workspace_in(window)),
            machine,
        ));
        window.focus(&self.dialog_focus, cx);
        cx.notify();
    }

    /// Where a clone goes by default: next to `shown` (the workspace of the asking window),
    /// else the home folder.
    fn clone_parent(&self, shown: Option<Ulid>) -> String {
        let active = shown.and_then(|id| self.sidebar.projects().iter().find(|p| p.id == id));
        let beside =
            active.and_then(|p| Path::new(&p.path).parent().map(|d| d.display().to_string()));
        // This computer's home folder says nothing about the other computer's.
        if self.target.is_machine() {
            return beside.unwrap_or_default();
        }
        beside
            .or_else(|| std::env::home_dir().map(|d| d.display().to_string()))
            .unwrap_or_default()
    }

    pub(crate) fn close_add_workspace(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.add_workspace = None;
        self.focus_pane(window, cx);
        cx.notify();
    }

    /// Typing edits the URL, Enter clones, Tab reaches Open a folder, Browse and the buttons,
    /// Esc closes (a running clone goes on).
    pub(crate) fn add_workspace_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let edge = (self.add_workspace.as_ref())
            .is_none_or(|dialog| dialog.at_edge(!event.keystroke.modifiers.shift));
        if self.dialog_nav(event, edge, window, cx, |shell, forward| {
            if let Some(dialog) = shell.add_workspace.as_mut() {
                dialog.enter(forward);
            }
        }) {
            return;
        }
        cx.stop_propagation();
        let Some(key) = base_dialog::key(&event.keystroke) else {
            // Tab between the typed fields (`dialog_nav` handed it back: another field is left
            // in that direction).
            let m = event.keystroke.modifiers;
            if event.keystroke.key == "tab"
                && !(m.control || m.alt || m.platform)
                && !self.dialog_control_focused(window)
                && let Some(dialog) = self.add_workspace.as_mut()
            {
                dialog.step(!m.shift);
                cx.notify();
            }
            return;
        };
        // A control has the keyboard: the fields take nothing but Esc / Enter.
        if self.dialog_control_focused(window)
            && !matches!(key, base_dialog::Key::Close | base_dialog::Key::Save)
        {
            return;
        }
        let paste = (key == base_dialog::Key::Paste)
            .then(|| cx.read_from_clipboard().and_then(|item| item.text()))
            .flatten();
        let Some(dialog) = self.add_workspace.as_mut() else {
            return;
        };
        match key {
            base_dialog::Key::Close => return self.close_add_workspace(window, cx),
            // Enter in the folder field adds it; in the others it clones.
            base_dialog::Key::Save if dialog.field == CloneField::Folder => {
                return self.add_typed_workspace(window, cx);
            }
            base_dialog::Key::Save => return self.clone_workspace(window, cx),
            base_dialog::Key::Paste => {
                if let Some(text) = paste {
                    dialog.insert(&text);
                }
            }
            base_dialog::Key::Edit(_) | base_dialog::Key::Insert(_) => {
                if let base_dialog::Key::Edit(edit) = &key {
                    copy_selection(edit, dialog.input(dialog.field), cx);
                }
                dialog.key(&key);
            }
        }
        cx.notify();
    }

    /// Picks a folder for the dialog: the workspace to add (`clone_into: false`), or where the
    /// clone goes.
    pub(crate) fn pick_workspace_folder(
        &mut self,
        clone_into: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: Some(
                if clone_into {
                    "Clone into"
                } else {
                    "Add workspace"
                }
                .into(),
            ),
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = match picked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(error)) => {
                    let _ = this.update(cx, |shell, cx| {
                        if let Some(dialog) = shell.add_workspace.as_mut() {
                            dialog.error =
                                Some(format!("Cannot open the folder picker: {error:#}"));
                        }
                        cx.notify();
                    });
                    None
                }
            };
            let Some(path) = path else {
                return;
            };
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let path = path.to_string_lossy().into_owned();
                if clone_into {
                    if let Some(dialog) = shell.add_workspace.as_mut() {
                        dialog.parent = path.into();
                    }
                    cx.notify();
                } else {
                    shell.close_add_workspace(window, cx);
                    shell.add_folder_workspace(path, window, cx);
                }
            });
        })
        .detach();
    }

    /// Adds `path` as a workspace (`project.add`) and shows it. The dialog, when still open (a
    /// machine window's typed folder), shows the daemon's refusal under the field and closes
    /// on success; the picker's closes before.
    fn add_folder_workspace(
        &mut self,
        path: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        cx.spawn_in(window, async move |this, cx| {
            let added = connection
                .call::<Project>(Request::ProjectAdd(ProjectAddParams { path, name: None }))
                .await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                match added {
                    Ok(project) => {
                        let project_id = project.id;
                        if shell.add_workspace.is_some() {
                            shell.close_add_workspace(window, cx);
                        }
                        shell.sidebar.add_project(project);
                        shell.route_workspace(project_id, Then::Nothing, false, None, window, cx);
                    }
                    Err(error) => match shell.add_workspace.as_mut() {
                        Some(dialog) => dialog.error = Some(format!("{error:#}")),
                        None => {
                            shell.toast_error(format!("Cannot add the workspace: {error:#}"), cx);
                        }
                    },
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Add" in a machine window: `project.add` with the typed folder of the other computer.
    pub(crate) fn add_typed_workspace(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if let Some(path) = self
            .add_workspace
            .as_mut()
            .and_then(CloneDialog::folder_path)
        {
            self.add_folder_workspace(path, window, cx);
        }
        cx.notify();
    }

    /// `project.clone` with the typed URL; the dialog shows "Cloning…" until `project.cloned`.
    pub(crate) fn clone_workspace(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connected_or_toast(cx) else {
            return;
        };
        let Some(params) = self.add_workspace.as_mut().and_then(CloneDialog::begin) else {
            cx.notify();
            return;
        };
        let clone_id = params.clone_id;
        let sent = connection.request(Request::ProjectClone(params));
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let refused = match sent.await {
                Ok(Outcome::Result(_)) => return,
                Ok(Outcome::Error(body)) => body.message,
                Err(error) => format!("{error:#}"),
            };
            let _ = this.update(cx, |shell, cx| {
                match shell.add_workspace.as_mut() {
                    Some(dialog) if dialog.cloning == Some(clone_id) => dialog.failed(refused),
                    _ => shell.toast_error(format!("Cannot clone: {refused}"), cx),
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// A `project.clone` ended: its dialog closes on the new workspace, or shows git's error.
    /// A clone whose dialog was closed is shown in the sidebar anyway (`project.updated`).
    pub(crate) fn workspace_cloned(
        &mut self,
        done: &ProjectClonedEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let mine = self
            .add_workspace
            .as_ref()
            .is_some_and(|dialog| dialog.is_mine(done));
        match (&done.project, &done.error) {
            (Some(project), _) if mine => {
                self.close_add_workspace(window, cx);
                self.sidebar.add_project(project.clone());
                self.route_workspace(project.id, Then::Nothing, false, None, window, cx);
            }
            (Some(_), _) => {}
            (None, error) => {
                let error = error.clone().unwrap_or_else(|| "git clone failed".into());
                match self.add_workspace.as_mut().filter(|_| mine) {
                    Some(dialog) => dialog.failed(error),
                    None => self.toast_error(format!("Cannot clone: {error}"), cx),
                }
            }
        }
        cx.notify();
    }

    /// Picks a Markdown file and links it as `session_id`'s plan (`session.link_plan`). A
    /// machine window types the other computer's path instead ([`Self::open_plan_path`]).
    pub(crate) fn pick_plan(
        &mut self,
        session_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.target.is_machine() {
            return self.open_plan_path(session_id, window, cx);
        }
        self.plan_error = None;
        let picked = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some("Link plan".into()),
        });
        cx.spawn_in(window, async move |this, cx| {
            let path = match picked.await {
                Ok(Ok(Some(paths))) => paths.into_iter().next(),
                Ok(Ok(None)) | Err(_) => None,
                Ok(Err(error)) => {
                    let _ = this.update(cx, |shell, cx| {
                        shell.plan_error = Some((
                            session_id,
                            format!("Cannot open the file picker: {error:#}"),
                        ));
                        cx.notify();
                    });
                    None
                }
            };
            let Some(path) = path else {
                return;
            };
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let path = path.to_string_lossy().into_owned();
                shell.link_plan(session_id, Some(path), window, cx);
            });
        })
        .detach();
    }

    /// Links `path` as the plan of `session_id`, or unlinks with `None`. The daemon answers with
    /// `session.updated` and `session.plan`; only a refusal is kept here.
    pub(crate) fn link_plan(
        &mut self,
        session_id: Ulid,
        path: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        self.plan_error = None;
        cx.notify();
        let linked = connection.call::<Session>(Request::SessionLinkPlan(SessionLinkPlanParams {
            session_id,
            path,
        }));
        cx.spawn_in(window, async move |this, cx| {
            if let Err(error) = linked.await {
                let _ = this.update(cx, |shell, cx| {
                    shell.plan_error = Some((session_id, format!("{error:#}")));
                    cx.notify();
                });
            }
        })
        .detach();
    }

    /// Opens the menu of `project_id` floating at `anchor` (closing any other) and lists the
    /// agent profiles for it. `by_keyboard` selects its first row.
    pub(crate) fn open_workspace_menu(
        &mut self,
        project_id: Ulid,
        anchor: Point<Pixels>,
        by_keyboard: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        self.begin_menu(window, cx);
        self.workspace_menu = Some(WorkspaceMenu::new(project_id, anchor));
        self.finish_menu(by_keyboard || window.last_input_was_keyboard(), window, cx);
        let listed = connection.call::<AgentProfilesResult>(Request::AgentProfiles);
        cx.spawn_in(window, async move |this, cx| {
            let agents = match listed.await {
                Ok(listed) => Agents::Loaded(listed.profiles),
                Err(error) => Agents::Failed(format!("{error:#}")),
            };
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                // Unless the menu closed (or moved to another workspace) meanwhile.
                let Some(menu) = shell
                    .workspace_menu
                    .as_mut()
                    .filter(|menu| menu.project_id == project_id)
                else {
                    return;
                };
                menu.agents = agents;
                shell.apply_menu_pending(window);
                cx.notify();
            });
        })
        .detach();
    }

    /// The same menu under the title bar's workspace switcher: the palette, "pick a default
    /// first" and Shift+F10 without an owner.
    pub(crate) fn open_workspace_menu_at_switcher(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let at = self.menu_anchor(&Anchor::Switcher, window, cx);
        self.open_workspace_menu(project_id, at, true, window, cx);
    }

    /// Opens the folder of `project_id` in Zed; a failure (e.g. `zed` missing) shows a toast.
    pub(crate) fn open_in_zed(&mut self, project_id: Ulid, cx: &mut Context<'_, Self>) {
        self.workspace_menu = None;
        if self.local_only(cx) {
            return;
        }
        let Some(project) = self.sidebar.projects().iter().find(|p| p.id == project_id) else {
            return;
        };
        if let Err(error) = zed::open(Path::new(&project.path), None) {
            tracing::warn!(%project_id, "open in Zed failed: {error}");
            self.toast_error(error.to_string(), cx);
        }
        cx.notify();
    }

    /// "Open in File Explorer" ("Reveal in Finder" on macOS) on a workspace: opens its folder in
    /// the OS file manager.
    pub(crate) fn open_workspace_in_explorer(
        &mut self,
        project_id: Ulid,
        cx: &mut Context<'_, Self>,
    ) {
        self.workspace_menu = None;
        if self.local_only(cx) {
            return;
        }
        if let Some(project) = self.sidebar.projects().iter().find(|p| p.id == project_id) {
            cx.open_with_system(Path::new(&project.path));
        }
        cx.notify();
    }

    /// Right click on a Files tree row (`path`) or on the tree itself (`""`), or Shift+F10 on
    /// the cursor row.
    pub(crate) fn open_file_menu(
        &mut self,
        project_id: Ulid,
        path: String,
        is_dir: bool,
        position: gpui::Point<gpui::Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let target = (self.files.get(&project_id)).and_then(|view| view.worktree_task_id);
        self.begin_menu(window, cx);
        self.file_menu = Some(FileMenu {
            project_id,
            target,
            path,
            is_dir,
            position,
        });
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// "Open in File Explorer" ("Reveal in Finder" on macOS) on a Files path: a file is shown
    /// selected in its folder, a folder is opened.
    pub(crate) fn open_path_in_explorer(
        &mut self,
        project_id: Ulid,
        target: Option<Ulid>,
        path: &str,
        is_dir: bool,
        cx: &mut Context<'_, Self>,
    ) {
        self.file_menu = None;
        if self.local_only(cx) {
            return;
        }
        if let Some(full) = self.target_file(project_id, target, path) {
            if is_dir {
                cx.open_with_system(&full);
            } else {
                cx.reveal_path(&full);
            }
        }
        cx.notify();
    }

    /// "Open in Zed" on a Files path (a file or a folder); a failure toasts, like the
    /// workspace menu's.
    pub(crate) fn open_path_in_zed(
        &mut self,
        project_id: Ulid,
        target: Option<Ulid>,
        path: &str,
        cx: &mut Context<'_, Self>,
    ) {
        self.file_menu = None;
        if self.local_only(cx) {
            return;
        }
        if let Some(full) = self.target_file(project_id, target, path)
            && let Err(error) = zed::open(&full, None)
        {
            tracing::warn!(path = %full.display(), "open in Zed failed: {error}");
            self.toast_error(error.to_string(), cx);
        }
        cx.notify();
    }

    /// "New file…" / "New folder…" on a Files path: the name field opens over the tree.
    pub(crate) fn start_new_entry(
        &mut self,
        entry: NewEntry,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.file_menu = None;
        self.renaming = Some(Renaming {
            target: RenameTarget::NewEntry(entry),
            draft: Input::default(),
        });
        window.focus(&self.rename_focus, cx);
        cx.notify();
    }

    /// The name field was committed: creates the entry, then shows it (a new file opens in
    /// the editor). A blank name does nothing; a failure toasts.
    pub(crate) fn create_entry(
        &mut self,
        entry: NewEntry,
        name: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let NewEntry {
            project_id,
            target,
            dir,
            folder,
        } = entry;
        if name.trim().is_empty() {
            return;
        }
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let made = connection.call::<FsCreated>(Request::FsCreate(FsCreateParams {
            project_id,
            worktree_task_id: target,
            dir,
            name: name.to_owned(),
            folder,
        }));
        cx.spawn_in(window, async move |this, cx| {
            let made = made.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| match made {
                Ok(FsCreated { path }) => {
                    shell.show_created_entry(project_id, target, path, folder, window, cx);
                }
                Err(error) => {
                    tracing::warn!(%project_id, "new file / folder failed: {error:#}");
                    shell.toast_error(format!("{error:#}"), cx);
                }
            });
        })
        .detach();
    }

    /// Shows the entry `create_entry` made: the tree lists again, a folder opens, a new file
    /// opens in the editor.
    fn show_created_entry(
        &mut self,
        project_id: Ulid,
        target: Option<Ulid>,
        path: String,
        folder: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.files_at(project_id, target).is_none() {
            return;
        }
        self.refresh_files(project_id, window, cx);
        if folder {
            if let Some(view) = self.files_at(project_id, target) {
                let requests = view.reveal_dir(&path);
                self.files_requests(project_id, requests, window, cx);
            }
        } else {
            self.reveal_file(project_id, target, path.clone(), window, cx);
            let file = FileKey::new(path, target);
            self.open_document(project_id, file, None, documents::Place::NewTab, window, cx);
        }
    }

    /// "Copy path" on a Files path: its absolute path, native separators (in a machine window
    /// the separators of the other computer's path).
    pub(crate) fn copy_file_path(
        &mut self,
        project_id: Ulid,
        target: Option<Ulid>,
        path: &str,
        cx: &mut Context<'_, Self>,
    ) {
        self.file_menu = None;
        let full = if self.target.is_machine() {
            self.remote_file(project_id, target, path)
        } else {
            (self.target_file(project_id, target, path)).map(|full| full.display().to_string())
        };
        if let Some(full) = full {
            cx.write_to_clipboard(ClipboardItem::new_string(full));
            self.toast_info("Path copied", cx);
        }
        cx.notify();
    }

    /// "Add to .gitignore" on a Files path: appended to the `.gitignore` of the folder the
    /// view shows; the tree lists again (the entry hides unless ignored files are shown). A
    /// failure toasts.
    pub(crate) fn ignore_file_path(
        &mut self,
        project_id: Ulid,
        target: Option<Ulid>,
        path: &str,
        is_dir: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.file_menu = None;
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let ignored = connection.call::<()>(Request::FsIgnore(FsIgnoreParams {
            project_id,
            worktree_task_id: target,
            path: path.to_owned(),
            is_dir,
        }));
        let path = path.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let ignored = ignored.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| match ignored {
                Ok(()) => {
                    if shell.files_at(project_id, target).is_some() {
                        shell.refresh_files(project_id, window, cx);
                    }
                }
                Err(error) => {
                    tracing::warn!(%project_id, path, "add to .gitignore failed: {error:#}");
                    shell.toast_error(format!("{error:#}"), cx);
                }
            });
        })
        .detach();
        cx.notify();
    }

    /// Settings dialog "Edit keymap.toml in Zed": creates the commented template if missing and
    /// opens it in Zed; a failure toasts.
    pub(crate) fn edit_keymap_file(&mut self, cx: &mut Context<'_, Self>) {
        let opened = keymap::ensure_file(&self.keymap_file, &keymap::template())
            .map_err(|error| format!("Cannot create keymap.toml: {error}"))
            .and_then(|()| zed::open(&self.keymap_file, None).map_err(|error| error.to_string()));
        if let Err(error) = opened {
            tracing::warn!(path = %self.keymap_file.display(), "open keymap settings failed: {error}");
            self.toast_error(error, cx);
        }
        cx.notify();
    }

    /// Makes `keymap` the bound shortcuts at once (the Settings dialog wrote it): GPUI's key
    /// bindings, tooltips, the palette and the sidebar notice.
    pub(crate) fn set_keymap(
        &mut self,
        keymap: Keymap,
        errors: Vec<KeymapError>,
        cx: &mut Context<'_, Self>,
    ) {
        cx.set_global(ActiveKeymap(keymap.clone()));
        crate::shell::app_menu::bind_all(&keymap, cx);
        self.keymap_error = keymap::notice(&errors);
        self.keymap_errors = errors;
        self.keymap = keymap;
        let keys = mkrew_ui::browser::keys::forwarded(&self.keymap);
        let script = mkrew_ui::browser::keys::set_keys_script(&keys);
        for browser in self.browsers.values_mut() {
            if let Some(native) = &browser.native {
                native.script(&script);
                browser.keys.clone_from(&keys);
            }
        }
        cx.notify();
    }

    /// Settings dialog "Edit settings.toml in Zed": creates the commented template if missing
    /// and opens it in Zed; a failure toasts.
    pub(crate) fn edit_settings_file(&mut self, cx: &mut Context<'_, Self>) {
        let opened = keymap::ensure_file(&self.settings_file, mkrew_core::settings::template())
            .map_err(|error| format!("Cannot create settings.toml: {error}"))
            .and_then(|()| zed::open(&self.settings_file, None).map_err(|error| error.to_string()));
        if let Err(error) = opened {
            tracing::warn!(path = %self.settings_file.display(), "open settings failed: {error}");
            self.toast_error(error, cx);
        }
        cx.notify();
    }

    /// Cycles System → Light → Dark (ADR 0027) and saves it as `[ui] theme`. A settings file
    /// that does not parse is not written; the mode still changes for this session, the
    /// palette lists why (§20.0) and a toast says it was not saved.
    pub(crate) fn toggle_theme(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let mode = theme::next_mode(cx.theme().mode);
        theme::refresh(mode, window, cx);
        cx.notify();
        let value = format!("\"{}\"", mode.name());
        if let Err(error) =
            mkrew_core::settings::write_ui_value(&self.settings_file, "theme", &value)
        {
            self.settings_write_failed("the theme", error, cx);
        }
    }

    /// Makes `mode` the diff layout (every file and repo) and keeps the current hunk in view
    /// (the two layouts have different row counts). False when nothing changed.
    pub(crate) fn apply_diff_mode(&mut self, mode: DiffMode) -> bool {
        if self.diff_mode == mode {
            return false;
        }
        self.diff_mode = mode;
        for project_id in self.on_screen_workspaces() {
            let hunk_row =
                (self.git.get(&project_id)).and_then(|view| match (&view.diff, view.hunk) {
                    (git_view::Diff::Shown(shown), Some(hunk)) => shown.hunk_row(hunk, mode),
                    _ => None,
                });
            self.scroll_diff_to(project_id, hunk_row.unwrap_or(0));
        }
        true
    }

    /// Switches the Git diff viewer to `mode` and saves `[ui] diff_mode`. A settings file that
    /// does not parse keeps the choice for this run; the palette says why (§20.0) and a toast says it
    /// was not saved.
    pub(crate) fn set_diff_mode(&mut self, mode: DiffMode, cx: &mut Context<'_, Self>) {
        if !self.apply_diff_mode(mode) {
            return;
        }
        if let Err(error) = mkrew_core::settings::write_ui_value(
            &self.settings_file,
            "diff_mode",
            &format!("\"{}\"", mode.name()),
        ) {
            self.settings_write_failed("the diff layout", error, cx);
        }
        cx.notify();
    }

    /// Wraps long diff lines (or cuts them at the pane edge) and saves `[ui] diff_wrap`.
    pub(crate) fn set_diff_wrap(&mut self, wrap: bool, cx: &mut Context<'_, Self>) {
        if self.diff_wrap == wrap {
            return;
        }
        self.diff_wrap = wrap;
        if let Err(error) = mkrew_core::settings::write_ui_value(
            &self.settings_file,
            "diff_wrap",
            &wrap.to_string(),
        ) {
            self.settings_write_failed("the diff wrapping", error, cx);
        }
        cx.notify();
    }

    /// Opens the prompts folder (created if missing) in Zed; a failure toasts.
    pub(crate) fn open_prompts_folder(&mut self, cx: &mut Context<'_, Self>) {
        let opened = std::fs::create_dir_all(&self.prompts_dir)
            .map_err(|error| format!("Cannot create the prompts folder: {error}"))
            .and_then(|()| zed::open(&self.prompts_dir, None).map_err(|error| error.to_string()));
        if let Err(error) = opened {
            tracing::warn!(path = %self.prompts_dir.display(), "open prompts folder failed: {error}");
            self.toast_error(error, cx);
        }
    }

    /// The prompt picker's empty state: opens the prompts folder in Zed to add Markdown prompts.
    pub(crate) fn open_prompts_dir(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        self.open_prompts_folder(cx);
        self.close_prompt_picker(None, window, cx);
    }

    /// "Remove workspace…": asks, then `project.archive` (its sessions stop; its folder, tasks
    /// and history stay; adding the folder again brings it back). The sidebar drops it on
    /// `project.updated`; a refresh moves to another workspace if it was shown.
    pub(crate) fn archive_workspace(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        // Its unsaved file text is lost with the workspace: ask first; the question runs this
        // again once every file was answered (a Cancel stops it).
        let unsaved =
            (self.documents.get(&project_id)).map_or_else(Vec::new, Documents::unsaved_files);
        if !unsaved.is_empty() {
            let again: AfterSave =
                Box::new(move |shell, window, cx| shell.archive_workspace(project_id, window, cx));
            return self.leave_documents(project_id, unsaved, again, window, cx);
        }
        // Its database panes' unwritten edits go with it too: one question, asked once (Discard
        // continues at `archive_workspace_confirmed`, so nothing is asked twice).
        let all: Vec<(Ulid, Ulid)> = (self.tabs.get(&project_id).into_iter())
            .flat_map(|tabs| tabs.tabs())
            .map(|tab| (project_id, tab.id))
            .collect();
        self.commit_db_editors_in(&all, cx);
        let pending = self.pending_db_edits_in(&all);
        if pending > 0 {
            return self.confirm_discard_db(
                pending,
                None,
                move |shell| shell.tabs.contains_key(&project_id),
                Box::new(move |shell, window, cx| {
                    shell.archive_workspace_confirmed(project_id, window, cx);
                }),
                window,
                cx,
            );
        }
        self.archive_workspace_confirmed(project_id, window, cx);
    }

    /// The rest of [`Self::archive_workspace`], once the file and database questions are answered.
    fn archive_workspace_confirmed(
        &mut self,
        project_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.workspace_menu = None;
        cx.notify();
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(name) = (self.sidebar.projects().iter())
            .find(|project| project.id == project_id)
            .map(|project| project.name.clone())
        else {
            return;
        };
        let live = (self.sidebar.sessions().iter())
            .filter(|s| s.project_id == project_id && s.state != SessionState::Exited)
            .count();
        let stops = match live {
            0 => String::new(),
            1 => "Its running session stops. ".to_owned(),
            n => format!("Its {n} running sessions stop. "),
        };
        let detail = format!(
            "{stops}The folder, its tasks and history stay. Add the folder again to bring it back."
        );
        let answer = window.prompt(
            PromptLevel::Critical,
            &format!("Remove “{name}” from Mkrew?"),
            Some(detail.as_str()),
            &workspace_menu::REMOVE_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            if !task_dialog::confirms_delete(answer.await.ok()) {
                return;
            }
            let archived = connection
                .call::<Project>(Request::ProjectArchive(ProjectRef { project_id }))
                .await;
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                match archived {
                    Ok(_) => shell.refresh(cx),
                    Err(error) => {
                        tracing::warn!(%project_id, "project.archive failed: {error:#}");
                        shell.toast_error(format!("Cannot remove the workspace: {error:#}"), cx);
                    }
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// Makes `agent` the default agent of `project_id`; the sidebar picks the change up from
    /// `project.updated`.
    pub(crate) fn set_default_agent(
        &mut self,
        project_id: Ulid,
        agent: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let params = workspace_menu::set_default_agent(project_id, &agent);
        self.update_project(params, "Cannot change the default agent", window, cx);
    }

    /// Makes `shell` the default shell of `project_id` (ADR 0032); the sidebar picks the change
    /// up from `project.updated`.
    pub(crate) fn set_default_shell(
        &mut self,
        project_id: Ulid,
        shell: String,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let params = workspace_menu::set_default_shell(project_id, &shell);
        self.update_project(params, "Cannot change the default shell", window, cx);
    }

    /// Sets (or clears) the workspace color from the menu.
    pub(crate) fn set_workspace_color(
        &mut self,
        project_id: Ulid,
        color: Option<&'static str>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let params = workspace_menu::set_color(project_id, color);
        self.update_project(params, "Cannot change the color", window, cx);
    }

    /// "Pin" / "Unpin" in the workspace menu: `project.update` with `pinned`; the
    /// `project.updated` event re-sorts the sidebar.
    pub(crate) fn pin_workspace(
        &mut self,
        project_id: Ulid,
        pinned: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let params = workspace_menu::set_pinned(project_id, pinned);
        self.update_project(params, "Cannot pin the workspace", window, cx);
    }

    /// Closes the workspace menu and sends `project.update`; a failure toasts after `failure`.
    pub(crate) fn update_project(
        &mut self,
        params: ProjectUpdateParams,
        failure: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.workspace_menu = None;
        cx.notify();
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let project_id = params.project_id;
        let updated = connection.call::<Project>(Request::ProjectUpdate(params));
        cx.spawn_in(window, async move |this, cx| {
            let updated = updated.await;
            let _ = this.update(cx, |shell, cx| {
                if let Err(error) = updated {
                    tracing::warn!(%project_id, "project.update failed: {error:#}");
                    shell.toast_error(format!("{failure}: {error:#}"), cx);
                }
                cx.notify();
            });
        })
        .detach();
    }

    /// "Add workspace": "Open a folder…", or a repository URL, where the clone goes
    /// (Browse…), then Cancel and "Clone" (Enter).
    pub(crate) fn render_add_workspace(
        &self,
        dialog: &CloneDialog,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let busy = dialog.cloning.is_some();
        let error_row = |error: String| error_note(error, theme);
        let machine = dialog.machine.as_deref();
        let target = match (dialog.target(), machine) {
            (Some(target), _) => format!("Clones into {target}"),
            (None, None) => format!("Clones into a new folder in {}", dialog.parent.as_str()),
            (None, Some(_)) => "Clones into a new folder in the folder you type".to_owned(),
        };
        let typing = self.dialog_focus.is_focused(window);
        let field_focused = |field: CloneField| typing && dialog.field == field;
        let caret_in = |field: CloneField| {
            move |shell: &mut Shell, caret: Caret| {
                if let Some(dialog) = shell.add_workspace.as_mut() {
                    dialog.click(field, caret.at, caret.extend, caret.clicks);
                }
            }
        };
        // A machine window: the folder to add, typed, with its own "Add".
        let folder_block = machine.map(|name| {
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(meta_line(theme, format!("Folder on {name}").into()))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S))
                        .child(
                            caret_field(
                                "add-workspace-folder-path",
                                &dialog.folder,
                                "Path of the folder",
                                field_focused(CloneField::Folder),
                                theme,
                                cx,
                                caret_in(CloneField::Folder),
                            )
                            .flex_1()
                            .min_w_0(),
                        )
                        .child(
                            button("add-workspace-add", "Add", theme, false)
                                .focus_stop(theme)
                                .tooltip(tooltip(theme, "Add the folder as a workspace", "Enter"))
                                .on_click(cx.listener(|shell, _, window, cx| {
                                    shell.add_typed_workspace(window, cx);
                                })),
                        ),
                )
        });
        // Where the clone goes: the OS picker here, a typed folder of the other computer there.
        let parent_block = match machine {
            Some(name) => div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(meta_line(
                    theme,
                    format!("Clone into (folder on {name})").into(),
                ))
                .child(caret_field(
                    "add-workspace-parent",
                    &dialog.parent,
                    "Path of the folder",
                    field_focused(CloneField::Parent),
                    theme,
                    cx,
                    caret_in(CloneField::Parent),
                ))
                .child(meta_line(theme, target.into()).min_w_0().truncate()),
            None => div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(space::S))
                .child(meta_line(theme, target.into()).min_w_0().truncate())
                .child(
                    quiet_button("add-workspace-browse", "Browse…", theme)
                        .focus_stop(theme)
                        .tooltip(tooltip(theme, "Choose where the clone goes", ""))
                        .on_click(cx.listener(|shell, _, window, cx| {
                            shell.pick_workspace_folder(true, window, cx);
                        })),
                ),
        };
        let body = dialog_body()
            // A machine window types the folder (below) instead.
            .children(machine.is_none().then(|| {
                secondary_button(
                    "add-workspace-folder",
                    icon_text(Icon::FolderPlus, "Open a folder…", theme.text_dim),
                    theme,
                )
                .self_start()
                .focusable_bordered(theme)
                .tooltip(tooltip(theme, "Add a folder on this computer", ""))
                .on_click(cx.listener(|shell, _, window, cx| {
                    shell.pick_workspace_folder(false, window, cx);
                }))
            }))
            .children(folder_block)
            .child(dialog_text(
                "Or clone a Git repository (GitHub, GitLab, …):",
                theme,
            ))
            .child(caret_field(
                "add-workspace-url",
                &dialog.url,
                "https://github.com/owner/repo.git or git@host:owner/repo.git",
                field_focused(CloneField::Url),
                theme,
                cx,
                |shell, caret| {
                    if let Some(dialog) = shell.add_workspace.as_mut() {
                        dialog.click(CloneField::Url, caret.at, caret.extend, caret.clicks);
                    }
                },
            ))
            .child(parent_block)
            .children(dialog.error.clone().map(error_row));
        let foot = dialog_foot(theme)
            .child(
                button("add-workspace-cancel", "Cancel", theme, false)
                    .focus_stop(theme)
                    .tooltip(tooltip(theme, "Close (a running clone goes on)", "Esc"))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.close_add_workspace(window, cx);
                    })),
            )
            .child(if busy {
                disabled_button("add-workspace-clone", "Cloning…", theme, true)
            } else {
                primary_button("add-workspace-clone", "Clone", Some("↵".to_owned()), theme)
                    .focus_stop_filled(theme)
                    .tooltip(tooltip(theme, "Clone and add as a workspace", "Enter"))
                    .on_click(cx.listener(|shell, _, window, cx| {
                        shell.clone_workspace(window, cx);
                    }))
            });
        let panel = dialog_frame(
            floating_panel("add-workspace-dialog", theme)
                .w(px(theme::DIALOG_WIDTH))
                .dialog_root(
                    &self.dialog_focus,
                    true,
                    cx.listener(Self::dialog_guard),
                    cx.listener(Self::add_workspace_key_down),
                )
                .relative()
                .child(self.typing(&self.dialog_focus, Self::add_workspace_key_down, cx)),
            DialogHead {
                wrap: false,
                icon: Icon::FolderPlus,
                tone: DialogTone::Normal,
                title: "Add workspace".into(),
                sub: None,
            },
            Some(
                dialog_close("add-workspace-close", theme).on_click(cx.listener(
                    |shell, _, window, cx| {
                        shell.close_add_workspace(window, cx);
                    },
                )),
            ),
            Some(body),
            Some(foot),
            theme,
        );
        Self::modal_shade("add-workspace-shade", panel, cx)
    }
}
