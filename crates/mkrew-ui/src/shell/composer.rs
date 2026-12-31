//! The composer (agent input) and the prompt picker.

use super::meeting_notes::reveal_caret;
use crate::*;
use mkrew_ui::chat;
use mkrew_ui::editor::Motion;

impl Shell {
    /// The focused pane's session while its composer is shown.
    pub(crate) fn composer_session(&self, window: &Window) -> Option<Ulid> {
        self.focused_session(window)
            .filter(|&session| self.composers.shown(session).is_some())
    }

    /// The focused pane's session when it runs an agent.
    pub(crate) fn focused_agent(&self, window: &Window) -> Option<Ulid> {
        self.focused_session(window).filter(|&id| {
            self.sidebar
                .sessions()
                .iter()
                .any(|s| s.id == id && s.kind == SessionKind::Agent)
        })
    }

    /// Shows the focused agent pane's composer (keeping its draft) and gives it the keyboard.
    pub(crate) fn open_composer(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(session) = self.focused_agent(window) else {
            return;
        };
        self.composers.open(session);
        self.composer_reveal.set(true);
        window.focus(&self.composer_focus, cx);
        cx.notify();
    }

    /// ↑ / ↓ (Shift selects) in `session`'s composer go by the rows drawn in `layout`, so a long
    /// wrapped line is walked row by row. `false`: another key, or nothing is drawn yet.
    fn composer_row_key(
        &mut self,
        session: Ulid,
        layout: Option<&gpui::TextLayout>,
        event: &KeyDownEvent,
        cx: &mut Context<'_, Self>,
    ) -> bool {
        let Some(DialogKey::Move { motion, extend }) = task_dialog::dialog_key(&event.keystroke)
        else {
            return false;
        };
        let down = match motion {
            Motion::Up => false,
            Motion::Down => true,
            _ => return false,
        };
        let to = (self.composers.shown(session))
            .filter(|draft| !draft.prompt.rewriting())
            .zip(layout)
            .and_then(|(draft, layout)| {
                mkrew_ui::field::row_target(layout, draft.prompt.text.input().cursor(), down)
            });
        let Some(to) = to else {
            return false;
        };
        cx.stop_propagation();
        self.composers.click(session, to, extend, 1);
        self.composer_reveal.set(true);
        self.notify_session_panes(session, cx);
        true
    }

    /// The field of `session`'s composer, without a frame (one inside would scroll with the
    /// text): the draft with its caret and selection, scrolling past `COMPOSER_MAX_HEIGHT` with
    /// the caret kept in view. Only the focused pane's takes keys (`focused`: it has the
    /// keyboard now).
    #[allow(clippy::too_many_arguments)]
    fn composer_field(
        &self,
        session: Ulid,
        draft: &Draft,
        placeholder: impl IntoElement,
        is_focused: bool,
        focused: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::Stateful<gpui::Div> {
        let rewriting = draft.prompt.rewriting();
        let input = draft.prompt.text.input();
        let (text, layout) = caret_text(
            input.as_str(),
            input.cursor(),
            input.selection(),
            placeholder,
            focused && !rewriting,
            theme,
        );
        let rows = layout.clone();
        let reveal = reveal_caret(
            Rc::clone(&self.composer_reveal),
            self.composer_scroll.clone(),
            layout.clone(),
            input.cursor(),
            0.0,
        );
        caret_mouse(
            div()
                .id("composer")
                .relative()
                .cursor(CursorStyle::IBeam)
                .text_size(font_size::BODY)
                .text_color(rgb(theme.text))
                .child(text),
            &cx.entity(),
            layout,
            move |shell: &mut Shell, caret| {
                shell
                    .composers
                    .click(session, caret.at, caret.extend, caret.clicks);
                shell.composer_reveal.set(true);
            },
        )
        .max_h(px(theme::COMPOSER_MAX_HEIGHT))
        .overflow_y_scroll()
        .when(rewriting, |el| el.opacity(opacity::DISABLED))
        .when(is_focused, |el| {
            el.track_focus(&self.composer_focus)
                .track_scroll(&self.composer_scroll)
                .on_key_down(cx.listener(move |shell, event, window, cx| {
                    if !shell.composer_row_key(session, rows.as_ref(), event, cx) {
                        shell.composer_key_down(event, window, cx);
                    }
                }))
                // After the text, whose layout it reads.
                .child(reveal)
                .child(self.typing(&self.composer_focus, Self::composer_key_down, cx))
        })
    }

    /// Keys typed in the composer ([`Shell::prompt_key_down`]): Enter is a new line, Ctrl+Enter
    /// sends, Esc hides it; in Chat Enter sends, Shift+Enter is a new line, Esc goes to the chat
    /// list.
    pub(crate) fn composer_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        let Some(session) = self.composer_session(window) else {
            return;
        };
        // In Chat a plain Enter sends (the chat convention); Shift+Enter falls through to the
        // new line. A picker that is open has the keys itself, so this never sees its Enter.
        let chat = self.chat_session(session);
        if chat && composer::sends_on_enter(&event.keystroke) {
            self.send_composer(session, window, cx);
            return;
        }
        if self.prompt_key_down(composer::Target::Composer(session), event, window, cx) {
            return;
        }
        match task_dialog::dialog_key(&event.keystroke) {
            // Chat: Esc moves to the chat list (the composer stays); Terminal: Esc hides it.
            Some(DialogKey::Cancel) if chat => {
                window.focus(&self.chat_focus, cx);
                cx.notify();
            }
            Some(DialogKey::Cancel) => {
                self.handed_off.set(None);
                self.composers.hide(session);
                self.focus_pane(window, cx);
                cx.notify();
            }
            // Ctrl+Enter; ignored while sending or rewriting (`begin_send`).
            _ => self.send_composer(session, window, cx),
        }
    }

    /// An image pasted into a prompt box (§20B.5): saved through `attachment.save` (a BMP as
    /// PNG), then its path is typed into the box. A composer's image belongs to its session,
    /// the task dialog's to its project. A failure is a toast, like a pane's paste.
    pub(crate) fn prompt_paste_image(
        &mut self,
        target: composer::Target,
        item: gpui::ClipboardItem,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let owner = match target {
            composer::Target::Composer(session) => {
                Some(mkrew_protocol::AttachmentOwner::Session(session))
            }
            composer::Target::TaskDialog => self
                .task_dialog
                .as_ref()
                .and_then(TaskDialog::attachment_owner),
        };
        let Some(owner) = owner else {
            return;
        };
        let Some((ext, data)) = item.into_entries().find_map(|entry| match entry {
            gpui::ClipboardEntry::Image(image) => composer::attachment(image),
            _ => None,
        }) else {
            return;
        };
        if let Some(message) = composer::attachment_refusal(data.len()) {
            self.toast_error(message, cx);
            return;
        }
        let serial = self.dialog_serial;
        if target == composer::Target::TaskDialog
            && let Some(dialog) = self.task_dialog.as_mut()
        {
            dialog.images_saving += 1;
        }
        let saved = connection.call::<mkrew_protocol::AttachmentSaveResult>(
            Request::AttachmentSave(mkrew_protocol::AttachmentSaveParams {
                owner,
                ext: ext.to_owned(),
                data,
            }),
        );
        cx.spawn_in(window, async move |this, cx| {
            let saved = saved.await;
            let _ = this.update(cx, |shell, cx| {
                // The dialog it was pasted into may be gone, or another one open.
                let dialog_open = target == composer::Target::TaskDialog;
                if dialog_open {
                    let Some(dialog) = shell.open_dialog(serial) else {
                        return;
                    };
                    dialog.images_saving = dialog.images_saving.saturating_sub(1);
                }
                match saved {
                    Ok(saved) => {
                        // Typed where the caret is, without taking the keyboard from wherever
                        // the user went meanwhile.
                        let text = composer::typed_paths([saved.path.as_str()]);
                        match target {
                            composer::Target::Composer(session) => {
                                shell.composers.insert(session, &text);
                                shell.composer_reveal.set(true);
                            }
                            composer::Target::TaskDialog => {
                                if let Some(dialog) = shell.task_dialog.as_mut() {
                                    dialog.prompt.insert(&text);
                                    if dialog.field == Field::Prompt {
                                        shell.prompt_scroll.scroll_to_bottom();
                                    }
                                }
                            }
                        }
                        cx.notify();
                    }
                    Err(error) => {
                        tracing::warn!(?target, "attachment.save failed: {error:#}");
                        shell.toast_error(format!("Cannot attach the image: {error:#}"), cx);
                    }
                }
            });
        })
        .detach();
    }

    /// The prompt `target` while it is on screen: the shown composer's draft or the open task
    /// dialog's prompt.
    pub(crate) fn prompt(&self, target: composer::Target) -> Option<&composer::Prompt> {
        match target {
            composer::Target::Composer(session) => {
                self.composers.shown(session).map(|draft| &draft.prompt)
            }
            composer::Target::TaskDialog => self.task_dialog.as_ref().map(|dialog| &dialog.prompt),
        }
    }

    /// Types `text` (a pick, a drop, an `@`) into the prompt `target` and gives it the
    /// keyboard back.
    pub(crate) fn prompt_typed(
        &mut self,
        target: composer::Target,
        text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        match target {
            composer::Target::Composer(session) => {
                self.composers.insert(session, text);
                self.composer_reveal.set(true);
                if self.composer_session(window) == Some(session) {
                    window.focus(&self.composer_focus, cx);
                } else {
                    self.focus_pane(window, cx);
                }
            }
            composer::Target::TaskDialog => {
                if let Some(dialog) = self.task_dialog.as_mut() {
                    dialog.insert_prompt(text);
                    self.prompt_scroll.scroll_to_bottom();
                }
                // The open dialog takes the keyboard.
                self.focus_pane(window, cx);
            }
        }
    }

    /// ✦ (SPEC §20B.1) in a composer or the task dialog: the agent rewrites the prompt,
    /// reading the code in the project folder if it needs to; the answer arrives as
    /// `ai.generated`. A composer uses its session's agent, the task dialog the task's agent
    /// (the workspace default when none is picked).
    pub(crate) fn enhance_prompt(
        &mut self,
        target: composer::Target,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let generation_id = Ulid::new();
        // ponytail: the project folder even for a worktree session or task; same code, other
        // branch.
        let (project_id, agent_profile, input) = match target {
            composer::Target::Composer(session) => {
                let Some(info) = self.sidebar.sessions().iter().find(|s| s.id == session) else {
                    return;
                };
                let (project_id, agent_profile) = (info.project_id, info.agent_profile.clone());
                let Some(input) = self.composers.begin_enhance(session, generation_id) else {
                    return;
                };
                (project_id, Some(agent_profile), input)
            }
            composer::Target::TaskDialog => {
                let Some(dialog) = self.task_dialog.as_mut() else {
                    return;
                };
                let Some(input) = dialog.begin_enhance(generation_id) else {
                    return;
                };
                (dialog.project_id(), dialog.agent.clone(), input)
            }
        };
        cx.notify();
        let started = connection.call::<()>(Request::AiGenerate(AiGenerateParams {
            generation_id,
            project_id: Some(project_id),
            worktree_task_id: None,
            repo: None,
            agent_profile,
            kind: AiKind::EnhancePrompt,
            input,
            web: false,
        }));
        cx.spawn_in(window, async move |this, cx| {
            let Err(error) = started.await else {
                return;
            };
            let _ = Shell::answer(&this, cx, |shell, _, cx| {
                shell.prompt_enhanced(generation_id, Err(format!("{error:#}")));
                cx.notify();
            });
        })
        .detach();
    }

    /// The ✦ answer of generation `generation_id` goes to the prompt that asked for it (a
    /// composer or the task dialog). `false` if none did.
    pub(crate) fn prompt_enhanced(
        &mut self,
        generation_id: Ulid,
        result: Result<String, String>,
    ) -> bool {
        if let Some(dialog) = self.task_dialog.as_mut()
            && dialog.prompt.enhancing == Some(generation_id)
        {
            return dialog.enhanced(generation_id, result);
        }
        self.composers.enhanced(generation_id, result)
    }

    /// The connection closed: the `ai.generated` of a ✦ in flight will never arrive, so the
    /// prompts waiting for one (composers, the kept task dialog) take keys again and can be
    /// saved; their text stays.
    pub(crate) fn abandon_rewrites(&mut self) {
        const LOST: &str = "the connection to the daemon closed";
        self.composers.abandon_rewrites(LOST);
        if let Some(dialog) = self.task_dialog.as_mut()
            && let Some(generation_id) = dialog.prompt.enhancing
        {
            dialog.enhanced(generation_id, Err(LOST.to_owned()));
        }
    }

    /// `session.send` of `session`'s draft with Enter (one bracketed paste when multi-line,
    /// §7); the draft empties at once, a failure puts it back.
    pub(crate) fn send_composer(
        &mut self,
        session: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let Some(params) = self.composers.begin_send(session) else {
            return;
        };
        self.handed_off.set(None);
        cx.notify();
        let sent = connection.request(Request::SessionSend(params));
        cx.spawn_in(window, async move |this, cx| {
            let result = match sent.await {
                Ok(Outcome::Result(_)) => Ok(()),
                Ok(Outcome::Error(body)) => Err(body.message),
                Err(error) => Err(format!("{error:#}")),
            };
            let _ = this.update(cx, |shell, cx| {
                if let Err(error) = &result {
                    tracing::warn!(%session, "session.send failed: {error}");
                }
                if let Err(error) = &result
                    && shell.composers.shown(session).is_none()
                {
                    shell.toast_error(
                        format!("Cannot send: {error}. The text is in the pane's composer."),
                        cx,
                    );
                }
                shell.composers.sent(session, result);
                cx.notify();
            });
        })
        .detach();
    }

    /// A send failed after its field was closed: a toast says so, and a typed `text` waits in the
    /// pane's composer.
    pub(crate) fn send_failed_elsewhere(
        &mut self,
        session: Ulid,
        text: &str,
        error: &str,
        cx: &mut Context<'_, Self>,
    ) {
        if text.is_empty() {
            self.toast_error(format!("Cannot send: {error}"), cx);
            return;
        }
        self.composers.give_back(session, text, error);
        self.toast_error(
            format!("Cannot send: {error}. The text is in the pane's composer."),
            cx,
        );
    }

    /// The prompt variables known for `project_id` (§20B.3): its name, `task` (a task title)
    /// and the file of its focused file pane, else the one selected in its Git view.
    pub(crate) fn prompt_vars(&self, project_id: Ulid, task: Option<String>) -> PromptVars {
        let project = self
            .sidebar
            .projects()
            .iter()
            .find(|project| project.id == project_id)
            .map(|project| project.name.clone());
        let file = (self.panel_file(project_id).map(|file| file.path)).or_else(|| {
            self.git
                .get(&project_id)
                .and_then(|view| view.selected.as_ref())
                .map(|target| target.path.clone())
        });
        // The pane in front first (one picked earlier elsewhere may linger).
        let diff_pick = || self.picked_diff_lines(project_id);
        let file_pick = || {
            (self.panel_file(project_id)).and_then(|path| self.picked_file_lines(project_id, &path))
        };
        let picked = if self.panel_diff_focused(project_id) {
            diff_pick().or_else(file_pick)
        } else {
            file_pick().or_else(diff_pick)
        };
        let selection = picked.map(|(_, _, _, text)| text);
        PromptVars {
            file,
            selection,
            task,
            project,
        }
    }

    /// The lines picked in the file pane of `path` (a Markdown preview's selection, or the
    /// editor's lines, §12A): the file, first and last line, and their text (§20B.4).
    pub(crate) fn picked_file_lines(
        &self,
        project_id: Ulid,
        path: &FileKey,
    ) -> Option<(String, u32, u32, String)> {
        self.doc(project_id, path)?.picked_lines()
    }

    /// The new-side lines picked in `project_id`'s diff: the file, first and last line, and
    /// their text (§20B.4).
    pub(crate) fn picked_diff_lines(&self, project_id: Ulid) -> Option<(String, u32, u32, String)> {
        let git = self.git.get(&project_id)?;
        let (Some(target), Some(selection), git_view::Diff::Shown(shown)) =
            (&git.selected, git.comments.selection, &git.diff)
        else {
            return None;
        };
        let text = shown.new_side_text(selection)?;
        Some((target.path.clone(), selection.start, selection.end, text))
    }

    /// Opens the prompt picker typing into `target`; the library is read (seeded the first
    /// time) now, so edited prompt files show without a restart.
    pub(crate) fn open_prompt_picker(
        &mut self,
        target: composer::Target,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let vars = match target {
            composer::Target::Composer(session) => {
                let Some(session) = self.sidebar.sessions().iter().find(|s| s.id == session) else {
                    return;
                };
                let task = session
                    .task_id
                    .and_then(|id| self.board.task(id))
                    .map(|task| task.title.clone());
                self.prompt_vars(session.project_id, task)
            }
            composer::Target::TaskDialog => {
                let Some(dialog) = &self.task_dialog else {
                    return;
                };
                let title = dialog.title.trim();
                let task = (!title.is_empty()).then(|| title.to_owned());
                self.prompt_vars(dialog.project_id(), task)
            }
        };
        let library = mkrew_core::prompt::load_or_seed(&self.prompts_dir);
        for error in &library.errors {
            tracing::warn!(file = %error.file.display(), "cannot read prompt: {}", error.message);
        }
        self.workspace_menu = None;
        self.prompt_picker = Some(PromptPicker::new(target, library, vars));
        self.picker_host = self.host_of(window);
        self.prompt_picker_scroll.scroll_to_item(0);
        window.focus(&self.dialog_focus, cx);
        cx.notify();
    }

    /// Closes the prompt picker: `text` (the rendered pick) is typed into its target, which
    /// gets the keyboard back.
    pub(crate) fn close_prompt_picker(
        &mut self,
        text: Option<String>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(picker) = self.prompt_picker.take() else {
            return;
        };
        self.picker_host = self.primary_host();
        match (picker.target, text) {
            (target, Some(text)) => {
                let before = self.prompt(target).map_or("", |prompt| prompt.text.text());
                let text = prompt_picker::on_new_line(before, &text);
                self.prompt_typed(target, &text, window, cx);
            }
            (composer::Target::Composer(session), None)
                if self.composer_session(window) == Some(session) =>
            {
                window.focus(&self.composer_focus, cx);
            }
            _ => self.focus_pane(window, cx),
        }
        cx.notify();
    }

    /// ↑ / ↓ move the pick (kept in view), Enter types it, Esc closes.
    pub(crate) fn prompt_picker_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        cx.stop_propagation();
        let Some(key) = palette::key(&event.keystroke) else {
            return;
        };
        let Some(picker) = self.prompt_picker.as_mut() else {
            return;
        };
        match key {
            palette::Key::Close => self.close_prompt_picker(None, window, cx),
            palette::Key::Open => self.insert_prompt_pick(window, cx),
            palette::Key::Move(by) => {
                picker.step(by);
                self.prompt_picker_scroll.scroll_to_item(picker.selected);
                cx.notify();
            }
            palette::Key::Paste | palette::Key::Insert(_) | palette::Key::Edit(_) => {}
        }
    }

    /// Enter or a click on the pick: types the picked prompt, rendered, into the picker's
    /// target; on the last row it opens Settings → Prompts instead.
    pub(crate) fn insert_prompt_pick(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let Some(picker) = self.prompt_picker.as_ref() else {
            return;
        };
        let (manage, rendered) = (picker.on_manage(), picker.preview());
        if manage {
            self.close_prompt_picker(None, window, cx);
            self.open_prompts_settings(window, cx);
        } else if let Some(rendered) = rendered {
            self.close_prompt_picker(Some(rendered.text), window, cx);
        }
    }

    /// `session.unqueue`: the queued text is not typed; the `session.queue` event that follows
    /// updates the list (a text written meanwhile fails with `not_found` and leaves it too).
    pub(crate) fn unqueue(&mut self, session: Ulid, send_id: Ulid, cx: &mut Context<'_, Self>) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let removed = connection.request(Request::SessionUnqueue(SessionUnqueueParams {
            session_id: session,
            send_id,
        }));
        cx.spawn(async move |this, cx| {
            let failure = match removed.await {
                Ok(Outcome::Result(_)) => return,
                Ok(Outcome::Error(body)) => {
                    tracing::warn!(%session, "session.unqueue failed: {}", body.message);
                    composer::unqueue_failure(&body)
                }
                Err(error) => {
                    tracing::warn!(%session, "session.unqueue failed: {error:#}");
                    Some(format!("Cannot remove the queued text: {error:#}"))
                }
            };
            if let Some(message) = failure {
                let _ = this.update(cx, |shell, cx| shell.toast_error(message, cx));
            }
        })
        .detach();
    }

    /// The prompt picker (§20B.3): the library's prompts (the pick ringed), the pick rendered
    /// with the known variables, a muted note naming the ones left empty; a click or Enter
    /// types it.
    pub(crate) fn render_prompt_picker(
        &self,
        picker: &PromptPicker,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        // One frame for every row: the pick has a focus-colored ring, so it stays visible under
        // hover.
        let frame = |id: gpui::ElementId, picked: bool| {
            with_pick(
                div()
                    .id(id)
                    .flex_none()
                    .flex()
                    .items_center()
                    .gap(px(space::M))
                    .px(px(space::S))
                    .py(px(space::XS))
                    .rounded(px(radius::CHIP))
                    .text_size(font_size::BODY)
                    .text_color(rgb(theme.text)),
                picked,
                theme,
            )
            .pressable_unless(picked, Look::Row, theme)
        };
        let mut rows: Vec<gpui::AnyElement> = picker
            .library
            .prompts
            .iter()
            .enumerate()
            .map(|(index, prompt)| {
                let picked = index == picker.selected;
                frame(("prompt-entry", index).into(), picked)
                    .on_press(
                        true,
                        cx.listener(move |shell, _, window, cx| {
                            if let Some(picker) = shell.prompt_picker.as_mut() {
                                picker.pick(index);
                                shell.insert_prompt_pick(window, cx);
                            }
                        }),
                    )
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .whitespace_nowrap()
                            .text_ellipsis()
                            .child(prompt.title.clone()),
                    )
                    .child(
                        div()
                            .flex_none()
                            .text_size(font_size::META)
                            .text_color(rgb(theme.text_muted))
                            .child(prompt.name.clone()),
                    )
                    .into_any_element()
            })
            .collect();
        let empty = rows.is_empty();
        rows.push(
            frame("prompt-manage".into(), picker.on_manage())
                .on_press(
                    true,
                    cx.listener(|shell, _, window, cx| {
                        if let Some(picker) = shell.prompt_picker.as_mut() {
                            let manage = picker.manage_row();
                            picker.pick(manage);
                            shell.insert_prompt_pick(window, cx);
                        }
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .text_color(rgb(theme.accent_text))
                        .child("Manage prompts…"),
                )
                .child(
                    div()
                        .flex_none()
                        .text_size(font_size::META)
                        .text_color(rgb(theme.text_muted))
                        .child("Settings → Prompts"),
                )
                .into_any_element(),
        );
        let preview = picker.preview();
        let note = preview
            .as_ref()
            .and_then(|rendered| prompt_picker::missing_note(&rendered.missing));
        let muted = |text: String| {
            div()
                .text_size(font_size::META)
                .text_color(rgb(theme.text_muted))
                .child(text)
        };
        let unreadable = picker.library.errors.len();
        let into = if picker.on_manage() {
            "Enter opens Settings → Prompts · Esc closes"
        } else {
            match picker.target {
                composer::Target::Composer(_) => {
                    "↑ ↓ to pick · Enter types it in the composer · Esc closes"
                }
                composer::Target::TaskDialog => {
                    "↑ ↓ to pick · Enter adds it to the task prompt · Esc closes"
                }
            }
        };
        let panel = floating_panel("prompt-picker", theme)
            .w(px(theme::DIALOG_WIDTH))
            .track_focus(&self.dialog_focus)
            .on_key_down(cx.listener(Self::prompt_picker_key_down));
        let body = dialog_body()
            .gap(px(space::M))
            .when(empty, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::M))
                        .child(div().flex_1().min_w_0().child(muted(
                            "No prompts yet: use Manage prompts… below, or add Markdown files to the prompts folder."
                                .to_owned(),
                        )))
                        .child(
                            button(
                                "prompt-open-dir",
                                icon_text(
                                    Icon::FolderOpen,
                                    "Open prompts folder",
                                    button_fg(theme, true),
                                ),
                                theme,
                                true,
                            )
                            .flex_none()
                            .on_click(cx.listener(
                                |shell, _, window, cx| {
                                    shell.open_prompts_dir(window, cx);
                                },
                            )),
                        ),
                )
            })
            .child(
                div()
                    .id("prompt-entries")
                    .max_h(px(theme::PICKER_LIST_HEIGHT))
                    .overflow_y_scroll()
                    .track_scroll(&self.prompt_picker_scroll)
                    .flex()
                    .flex_col()
                    .gap(px(space::XS))
                    .children(rows),
            )
            .children(preview.map(|rendered| {
                // No border: the raised surface sets the preview apart (§14).
                div()
                    .id("prompt-preview")
                    .max_h(px(theme::PROMPT_FIELD_HEIGHT))
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .px(px(space::S))
                    .py(px(space::S))
                    .rounded(px(radius::MEDIUM))
                    .bg(rgb(theme.surface_raised))
                    .text_size(font_size::BODY)
                    .text_color(rgb(theme.text))
                    .children(rendered.text.split('\n').map(|line| {
                        // An empty line still takes a line's height.
                        div().child(if line.is_empty() { " " } else { line }.to_owned())
                    }))
            }))
            .children(note.map(muted))
            .when(unreadable > 0, |el| {
                el.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .text_size(font_size::META)
                        .child(icon_svg(
                            Icon::TriangleAlert,
                            theme::ICON_SIZE_SMALL,
                            theme.status_needs_input,
                        ))
                        .child(muted(format!(
                            "{unreadable} prompt file(s) could not be read (see the log)."
                        ))),
                )
            });
        let panel = dialog_frame(
            panel,
            DialogHead {
                icon: Icon::Library,
                tone: DialogTone::Normal,
                title: "Insert prompt".into(),
                sub: None,
                wrap: false,
            },
            None,
            Some(body),
            Some(dialog_foot(theme).child(dialog_hint(into, theme))),
            theme,
        );
        Self::modal_shade("prompt-picker-shade", panel, cx)
    }

    /// The texts waiting for the agent, first line each, ✕ removes one (§20B.2).
    fn composer_queue_rows(
        &self,
        session: Ulid,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::Div> {
        self.composers
            .queue(session)
            .iter()
            .map(|item| {
                let send_id = item.send_id;
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::XS))
                    .text_size(font_size::META)
                    .child(icon_svg(
                        Icon::Hourglass,
                        theme::ICON_SIZE_SMALL,
                        theme.text_muted,
                    ))
                    .child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .text_ellipsis()
                            .whitespace_nowrap()
                            .text_color(rgb(theme.text))
                            .child(composer::first_line(&item.text).to_owned()),
                    )
                    .child(
                        div()
                            .id(SharedString::from(format!("unqueue-{send_id}")))
                            .flex_none()
                            .flex()
                            .items_center()
                            .px(px(space::S))
                            .rounded(px(radius::SMALL))
                            .text_color(rgb(theme.text_muted))
                            .pressable(Look::Icon, true, theme)
                            .tooltip(tooltip(theme, "Remove from the queue (not sent)", ""))
                            .on_press(
                                true,
                                cx.listener(move |shell, _, _, cx| {
                                    cx.stop_propagation();
                                    shell.unqueue(session, send_id, cx);
                                }),
                            )
                            .child(icon_svg(Icon::X, theme::ICON_SIZE_SMALL, theme.text_muted)),
                    )
            })
            .collect()
    }

    /// The line that replaces the stats: sending, improving, an error, else (Terminal only) the
    /// key hint while the composer has the keyboard.
    fn composer_status(
        &self,
        draft: &Draft,
        focused: bool,
        with_hint: bool,
        theme: &Theme,
    ) -> Option<(Option<Icon>, u32, String)> {
        if draft.busy {
            let line = draft.sending.trim().lines().next().unwrap_or_default();
            Some((
                Some(Icon::ArrowUp),
                theme.text_muted,
                format!("Sending… {line}"),
            ))
        } else if draft.prompt.rewriting() {
            Some((
                Some(Icon::Sparkles),
                theme.text_muted,
                "Improving the prompt…".to_owned(),
            ))
        } else if let Some(error) = &draft.error {
            Some((Some(Icon::CircleAlert), theme.danger_text, error.clone()))
        } else {
            (focused && with_hint).then(|| (None, theme.text_muted, composer::hint().to_owned()))
        }
    }

    /// The ✦ and "Prompts…" buttons of the chip or key row (§20B.1, §20B.3). `compact`
    /// (the Chat card) shows Prompts as an icon only, to leave room for the chips.
    #[allow(clippy::too_many_arguments)]
    fn composer_tools(
        &self,
        session: Ulid,
        draft: &Draft,
        is_focused: bool,
        compact: bool,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        let rewriting = draft.prompt.rewriting();
        let mut tools = Vec::new();
        if is_focused && !draft.busy && !draft.prompt.text.is_blank() {
            let sparkles = icon_svg(Icon::Sparkles, theme::ICON_SIZE_SMALL, theme.text_muted);
            let improve = if rewriting {
                disabled_button("composer-enhance", sparkles, theme, false)
            } else {
                quiet_button("composer-enhance", sparkles, theme).on_click(cx.listener(
                    move |shell, _, window, cx| {
                        shell.enhance_prompt(composer::Target::Composer(session), window, cx)
                    },
                ))
            };
            tools.push(
                improve
                    .flex_none()
                    .tooltip(tooltip(
                        theme,
                        "Improve this prompt with the agent (it may read the code)",
                        "",
                    ))
                    .into_any_element(),
            );
        }
        if is_focused {
            let prompts = quiet_button(
                "composer-prompts",
                if compact {
                    icon_svg(Icon::Library, theme::ICON_SIZE_SMALL, theme.text_muted)
                        .into_any_element()
                } else {
                    icon_text(Icon::Library, "Prompts…", theme.text_muted).into_any_element()
                },
                theme,
            )
            .flex_none()
            .tooltip(tooltip(
                theme,
                "Insert a prompt from the library (type / in the box for the agent's commands)",
                "",
            ))
            .on_click(cx.listener(move |shell, _, window, cx| {
                shell.open_prompt_picker(composer::Target::Composer(session), window, cx);
            }));
            tools.push(prompts.into_any_element());
        }
        tools
    }

    /// The model chip: the agent's own model picker opens in its terminal. The pane switches to
    /// Terminal and `/model` + Enter is sent (ADR 0105). A working agent queues it (SPEC §8).
    pub(crate) fn open_model_picker(
        &mut self,
        session: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.set_chat(session, false, window, cx);
        self.send_to_agent(session, "/model", window, cx);
    }

    /// `session.send` of `text` with Enter, outside the composer's draft; a failure is a toast.
    pub(crate) fn send_to_agent(
        &mut self,
        session: Ulid,
        text: &str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connection.clone() else {
            return;
        };
        let sent = connection.request(Request::SessionSend(SessionSendParams {
            session_id: session,
            text: text.to_owned(),
            submit: true,
        }));
        cx.spawn_in(window, async move |this, cx| {
            let result = match sent.await {
                Ok(Outcome::Result(_)) => Ok(()),
                Ok(Outcome::Error(body)) => Err(body.message),
                Err(error) => Err(format!("{error:#}")),
            };
            if let Err(error) = result {
                tracing::warn!(%session, "session.send failed: {error}");
                let _ = this.update(cx, |shell, cx| {
                    shell.toast_error(format!("Cannot send: {error}"), cx);
                });
            }
        })
        .detach();
    }

    /// A Files tree row, file or folder, dropped on `session`'s composer (§20B.5, ADR 0081).
    /// Only a composer that is shown takes the row; a plain drop on the rest of the pane opens
    /// the file, a drop with Ctrl held types it too (`pane_drop`).
    pub(crate) fn drop_tree_on_composer(
        &mut self,
        session: Ulid,
        dragged: &DraggedPath,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let in_workspace = (self.tab_of_session(session))
            .is_some_and(|(project_id, _)| project_id == dragged.project_id);
        let docked = self.composers.shown(session).is_some();
        let omp = !docked && self.tsps.contains_key(&session);
        if in_workspace && (docked || omp) {
            self.type_tree_ref(session, dragged, window, cx);
        }
    }

    /// Types a Files tree row into `session`'s pane (`type_into_pane`, no Enter):
    /// `composer.file_ref` on an agent, the bare relative path on a shell, a folder ending in
    /// `/`.
    pub(crate) fn type_tree_ref(
        &mut self,
        session: Ulid,
        dragged: &DraggedPath,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let agent = (self.sidebar.sessions().iter())
            .any(|s| s.id == session && s.kind == SessionKind::Agent);
        // A missing or broken settings file types the default form (the daemon reports it).
        let template = mkrew_core::settings::load(&self.settings_file)
            .unwrap_or_default()
            .composer
            .file_ref;
        let text = composer::dropped_ref(&template, &dragged.path, dragged.is_dir, agent);
        self.type_into_pane(session, &text, window, cx);
    }

    /// Makes a composer element (the docked box, the chat card, its collapsed pill) take a
    /// tree row: an accent ring while one hovers it, and the pane's edge half is put out
    /// while the pointer is over the composer, because the drop lands here and not as a split.
    /// The frame's drag-move runs first (capture phase, parent before child), this one clears.
    pub(super) fn composer_drops<E: gpui::InteractiveElement + gpui::ParentElement>(
        el: E,
        session: Ulid,
        corner: f32,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> E {
        let accent = theme.accent;
        el.on_drop(
            cx.listener(move |shell, dragged: &DraggedPath, window, cx| {
                shell.drop_tree_on_composer(session, dragged, window, cx);
            }),
        )
        .on_drag_move(
            cx.listener(|shell, event: &DragMoveEvent<DraggedPath>, _, cx| {
                if event.bounds.contains(&event.event.position) && shell.pane_drop.take().is_some()
                {
                    cx.notify();
                }
            }),
        )
        .child(
            div()
                .absolute()
                .inset_0()
                .rounded(px(corner))
                .border(px(theme::BORDER_WIDTH))
                .border_color(gpui::transparent_black())
                .drag_over::<DraggedPath>(move |style, _, _, _| style.border_color(rgb(accent))),
        )
    }

    /// The composer docked under `session`'s pane (§20B.1). In Chat mode it is the floating
    /// card (`composer_card`, ADR 0105); in Terminal mode the docked box: the draft,
    /// then why the last send failed or the keys. Only the focused pane's composer takes the
    /// keyboard (`focused`: it has it now); a click on another pane's composer focuses that
    /// pane and its composer. `width`: the pane's width in px, `now`: epoch ms.
    #[allow(clippy::too_many_arguments)]
    pub(crate) fn composer_panel(
        &self,
        session: Ulid,
        draft: &Draft,
        is_focused: bool,
        focused: bool,
        width: f32,
        now: i64,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        if self.chat_session(session) {
            return self.composer_card(session, draft, is_focused, focused, width, now, theme, cx);
        }
        let field = field_frame(
            "composer-frame",
            focused && !draft.prompt.rewriting(),
            theme,
        )
        .child(self.composer_field(
            session,
            draft,
            "Message the agent…",
            is_focused,
            focused,
            theme,
            cx,
        ));
        let status = self.composer_status(draft, focused, true, theme);
        let queued = self.composer_queue_rows(session, theme, cx);
        let tools = self.composer_tools(session, draft, is_focused, false, theme, cx);
        let panel =
            div()
                .flex_none()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .p(px(space::S))
                .bg(rgb(theme.surface))
                .font_family(theme.ui_font_family.clone())
                .on_mouse_down(
                    MouseButton::Left,
                    cx.listener(move |shell, _, window, cx| {
                        cx.stop_propagation();
                        shell.focus_session_pane(session);
                        window.focus(&shell.composer_focus, cx);
                        cx.notify();
                    }),
                )
                .when(!queued.is_empty(), |el| {
                    el.child(
                        div()
                            .id("composer-queue")
                            .flex_none()
                            .max_h(px(theme::COMPOSER_QUEUE_MAX_HEIGHT))
                            .overflow_y_scroll()
                            .flex()
                            .flex_col()
                            .gap(px(space::XS))
                            .children(queued),
                    )
                })
                .child(field)
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S))
                        .child(div().flex_1().min_w_0().children(status.map(
                            |(icon, color, text)| {
                                div()
                                    .flex()
                                    // An error wraps: its icon stays on the first line.
                                    .when(draft.error.is_none(), |el| el.items_center())
                                    .min_w_0()
                                    .gap(px(space::XS))
                                    .text_size(font_size::META)
                                    .children(
                                        icon.map(|icon| {
                                            icon_svg(icon, theme::ICON_SIZE_SMALL, color)
                                        }),
                                    )
                                    .child(
                                        // A narrow pane cuts the key hint with an ellipsis
                                        // instead of drawing it under the buttons; an error
                                        // wraps, so it is read in full.
                                        div()
                                            .min_w_0()
                                            .when(draft.error.is_none(), |el| el.truncate())
                                            .text_color(rgb(if draft.error.is_some() {
                                                theme.text
                                            } else {
                                                theme.text_muted
                                            }))
                                            .child(text),
                                    )
                            },
                        )))
                        .children(tools),
                );
        Self::composer_drops(panel, session, radius::MEDIUM, theme, cx).into_any_element()
    }

    /// The Chat composer (ADR 0105): in the page's centered column, `space::M` above the pane's
    /// bottom edge, a thin context meter over a floating card (the queue, the field, then the
    /// chip row: model, effort, permission, branch, stats or the status line, ✦, Prompts…, and
    /// the send key chip). Collapsed to a one-line pill while the pane has no keyboard, the
    /// draft is empty and nothing is queued or failed.
    #[allow(clippy::too_many_arguments)]
    fn composer_card(
        &self,
        session: Ulid,
        draft: &Draft,
        is_focused: bool,
        focused: bool,
        width: f32,
        now: i64,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let info = self.sidebar.sessions().iter().find(|s| s.id == session);
        let page = self
            .reads
            .get(&session)
            .and_then(|read| read.page.as_deref());
        let placeholder = chat::composer_placeholder(
            page.and_then(|page| page.meta.title.as_deref()),
            info.and_then(mkrew_ui::history::title),
        );
        let blank = draft.prompt.text.is_blank();
        let queue = self.composers.queue(session);
        if !is_focused && blank && queue.is_empty() && !draft.busy && draft.error.is_none() {
            let pill = div()
                .id(SharedString::from(format!("composer-pill-{session}")))
                .flex()
                .items_center()
                .gap(px(space::S))
                .px(px(space::L))
                .py(px(space::S))
                .rounded(px(radius::PILL))
                .bg(rgb(theme.composer_fill))
                .border(px(theme::BORDER_WIDTH))
                .border_color(gpui::rgba(theme.layer[1]))
                .text_size(font_size::BODY)
                .text_color(rgb(theme.text_muted))
                .font_family(theme.ui_font_family.clone())
                .pressable_on(Look::Raised, theme.composer_fill, theme)
                .on_press(
                    true,
                    cx.listener(move |shell, _, window, cx| {
                        shell.focus_session_pane(session);
                        window.focus(&shell.composer_focus, cx);
                        cx.notify();
                    }),
                )
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .truncate()
                        .text_color(rgb(theme.subtle))
                        .child(placeholder),
                )
                .child(icon_svg(
                    Icon::ArrowUp,
                    theme::ICON_SIZE_SMALL,
                    theme.text_muted,
                ));
            let pill = Self::composer_drops(pill, session, radius::PILL, theme, cx);
            return super::chat_view::chat_column(pill)
                .pb(px(space::L))
                .into_any_element();
        }
        let working = info.is_some_and(|s| s.state == SessionState::Working);
        let at_root = self
            .link_scope(session)
            .is_some_and(|(_, target, _)| target.is_none());
        let stats = chat::composer_stats(
            page,
            self.usages.get(session),
            (self.project_of(session)).and_then(|project| self.git_summary(project)),
            at_root,
            working,
            now,
            &super::limits::local_offset,
        );
        let rewriting = draft.prompt.rewriting();
        let can_send = !draft.busy && !rewriting && !blank;
        let field = self.composer_field(
            session,
            draft,
            placeholder_row(placeholder, theme),
            is_focused,
            focused,
            theme,
            cx,
        );
        let meter = stats
            .context
            .and_then(|(used, window)| chat::context_meter(used, window?))
            .map(|meter| {
                meter_bar(
                    meter.fraction,
                    meter.warning.then_some(theme.status_needs_input),
                    format!("{}%", meter.percent),
                    meter.window_label,
                    Vec::new(),
                    theme,
                )
            });
        let room = composer_room(
            width.min(theme::CHAT_COLUMN_WIDTH) - 2.0 * theme::CHAT_COLUMN_PADDING,
            cx,
        );
        let ctx = chat::FitCtx {
            typing: is_focused && !blank,
            branch: stats.branch.as_ref().map_or(0.0, chat::branch_width),
        };
        let shown = chat::fit_chips(chat::Chips::wanted(&stats), room, ctx);
        let tools_fit = chat::tools_fit(shown, room, ctx);
        let mono = theme.terminal_font_family.clone();
        let glyph = |icon: Icon, color: u32| icon_svg(icon, theme::ICON_SIZE_SMALL, color);
        let quiet = |el: gpui::Div| quiet_chip(el, theme);
        let exited = self.is_exited(session);
        let model_chip = stats.model.clone().filter(|_| shown.model).map(|model| {
            model_pill("composer-model", None, model, !exited, theme)
                .tooltip(tooltip(
                    theme,
                    "Change the model (types /model in the terminal)",
                    "",
                ))
                .on_press(
                    !exited,
                    cx.listener(move |shell, _, window, cx| {
                        shell.open_model_picker(session, window, cx);
                    }),
                )
        });
        let permission_chip = stats
            .permission
            .clone()
            .filter(|_| shown.permission)
            .map(|permission| permission_chip(permission, theme));
        let effort_chip = stats
            .effort
            .clone()
            .filter(|_| shown.effort)
            .map(|effort| quiet(div()).child(effort));
        let branch_chip = stats.branch.clone().filter(|_| shown.branch).map(|branch| {
            let name = match branch.changed {
                0 => branch.name,
                changed => format!("{} *{changed}", branch.name),
            };
            // Capped at `COMPOSER_BRANCH_MAX_WIDTH` (what `fit_chips` reserves); the name
            // truncates, so a long branch never pushes the send button out of the card.
            quiet(div())
                .min_w_0()
                .max_w(theme::rems_px(theme::COMPOSER_BRANCH_MAX_WIDTH))
                .font_family(mono.clone())
                .child(glyph(Icon::GitBranch, theme.subtle))
                .child(div().min_w_0().truncate().child(name))
        });
        // The status line replaces the stats and the end clock while it shows.
        let status = self.composer_status(draft, focused, false, theme);
        let middle = match status {
            Some((icon, color, text)) => div()
                .flex()
                .when(draft.error.is_none(), |el| el.items_center())
                .min_w_0()
                .gap(px(space::XS))
                .text_size(font_size::META)
                .children(icon.map(|icon| icon_svg(icon, theme::ICON_SIZE_SMALL, color)))
                .child(
                    div()
                        .min_w_0()
                        .when(draft.error.is_none(), |el| el.truncate())
                        .text_color(rgb(if draft.error.is_some() {
                            theme.text
                        } else {
                            theme.text_muted
                        }))
                        .child(text),
                )
                .into_any_element(),
            None => {
                let context = stats.context.map(|(used, _)| {
                    quiet(div())
                        .child(glyph(Icon::Database, theme.subtle))
                        .child(chat::format_k(used))
                });
                let rate = stats
                    .tok_s
                    .map(|rate| quiet(div()).child(format!("{rate} tok/s")));
                let elapsed = stats.elapsed_ms.map(|ms| {
                    quiet(div())
                        .child(glyph(Icon::Clock, theme.subtle))
                        .child(chat::format_elapsed(ms))
                });
                let ended = stats.ended_clock.clone().filter(|_| shown.clock);
                div()
                    .flex()
                    .items_center()
                    .min_w_0()
                    .overflow_hidden()
                    .gap(px(space::XS))
                    .font_family(mono.clone())
                    .when(shown.stats, |el| {
                        el.children(context).children(rate).children(elapsed)
                    })
                    .children(ended.map(|time| {
                        quiet(div())
                            .child(glyph(Icon::Clock, theme.subtle))
                            .child(time)
                    }))
                    .into_any_element()
            }
        };
        let send = send_key_chip("composer-send", can_send, theme)
            .tooltip(tooltip(theme, composer::send_tip(), ""))
            .on_press(
                can_send,
                cx.listener(move |shell, _, window, cx| {
                    shell.send_composer(session, window, cx);
                }),
            );
        let rise = meter.is_some();
        let card = composer_card_frame(theme)
            .children(meter)
            .when(rise, |el| {
                el.mt(theme::rems_px(theme::CONTEXT_METER_RISE - space::S))
            })
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |shell, _, window, cx| {
                    cx.stop_propagation();
                    shell.focus_session_pane(session);
                    window.focus(&shell.composer_focus, cx);
                    cx.notify();
                }),
            )
            .when(!queue.is_empty(), |el| {
                el.child(
                    div()
                        .id("composer-queue")
                        .flex_none()
                        .max_h(px(theme::COMPOSER_QUEUE_MAX_HEIGHT))
                        .overflow_y_scroll()
                        .flex()
                        .flex_col()
                        .gap(px(space::XS))
                        .children(self.composer_queue_rows(session, theme, cx)),
                )
            })
            .child(field)
            .child(
                div()
                    .flex()
                    .min_w_0()
                    .items_center()
                    .gap(px(space::S))
                    // The chips share what the send button leaves; `fit_chips` decides what
                    // drops, and a low estimate clips a chip, never the button.
                    .child(
                        div()
                            .flex()
                            .flex_1()
                            .min_w_0()
                            .overflow_hidden()
                            .items_center()
                            .gap(px(space::S))
                            .children(model_chip)
                            .children(permission_chip)
                            .children(effort_chip)
                            .children(branch_chip)
                            .child(div().flex_1().min_w_0().flex().child(middle))
                            .children(
                                tools_fit
                                    .then(|| {
                                        self.composer_tools(
                                            session, draft, is_focused, true, theme, cx,
                                        )
                                    })
                                    .into_iter()
                                    .flatten(),
                            ),
                    )
                    .child(send),
            );
        let card = Self::composer_drops(card, session, radius::PANEL, theme, cx);
        super::chat_view::chat_column(card)
            .pb(px(space::L))
            .into_any_element()
    }
}

/// The Chat field's placeholder: `content` in `subtle` (the t4 tier), no icon and no italics
/// (Tern look). `caret_text` draws the caret before it. An omp dock passes styled runs (its
/// placeholder holds a private-use glyph that needs the terminal font).
pub(super) fn placeholder_row(content: impl IntoElement, theme: &Theme) -> gpui::Div {
    div().min_w_0().text_color(rgb(theme.subtle)).child(content)
}

/// Room for the bar of a composer card, in 13 px rems like the `COMPOSER_*` widths: the text
/// `column` (px, page padding already off: `tsp::column_px`, or the Chat column less its padding)
/// less the card's own padding and its two 1 px rings.
pub(super) fn composer_room(column: f32, cx: &gpui::App) -> f32 {
    room_in(column, cx.global::<theme::Fonts>().ui_size)
}

fn room_in(column: f32, ui_size: f32) -> f32 {
    (column - 2.0 * (space::M + theme::BORDER_WIDTH)) / (ui_size / 13.0)
}

/// The card of a composer: Chat's, and an omp pane's dock (spec 6). `composer_fill`, a 1 px
/// `layer[1]` ring, the `glass_hi` line along the top, `shadow_composer`. `relative()` because the
/// context meter is its absolute child. Callers add the children and the press handler.
pub(super) fn composer_card_frame(theme: &Theme) -> gpui::Div {
    div()
        .relative()
        .flex()
        .flex_col()
        .gap(px(space::S))
        .pt(px(space::M))
        .pb(px(space::S))
        .px(px(space::M))
        .rounded(px(radius::PANEL))
        .bg(rgb(theme.composer_fill))
        .border(px(theme::BORDER_WIDTH))
        .border_color(gpui::rgba(theme.layer[1]))
        .shadow(theme::shadow_composer(theme))
        .font_family(theme.ui_font_family.clone())
        .child(top_highlight(theme, radius::PANEL))
}

/// Group name of a context meter: its marks show while the meter is hovered.
const METER_GROUP: &str = "context-meter";

/// The context meter on the card's top edge: an absolute box `CONTEXT_METER_RISE` above the card,
/// `space::L` in from both sides. `left` (centered on the end of the fill) and `right` sit in the
/// label row (OVERLINE, mono, MEDIUM, `text_subtle`), the `CONTEXT_METER_HEIGHT` track right under
/// it. The rail is `text` at 9 %; the fill is `text` at 42 %, or `fill` (a tone color) when given.
/// `marks` (position 0..1, tooltip) are ticks on the track (omp's auto-compact point) that show
/// only while the meter is hovered; Chat has none.
pub(super) fn meter_bar(
    fraction: f32,
    fill: Option<u32>,
    left: String,
    right: String,
    marks: Vec<(f32, String)>,
    theme: &Theme,
) -> gpui::Div {
    let rail = gpui::rgba(theme::with_alpha(theme.text, theme::METER_RAIL_ALPHA));
    let fill = gpui::rgba(match fill {
        Some(tone) => theme::with_alpha(tone, 1.0),
        None => theme::with_alpha(theme.text, theme::METER_FILL_ALPHA),
    });
    let mark = theme.text_muted;
    let ticks = marks.into_iter().enumerate().map(|(i, (at, title))| {
        div()
            .id(("context-mark", i))
            .absolute()
            .left(relative(at.clamp(0.0, 1.0)))
            .ml(px(-theme::CONTEXT_MARK_HIT_WIDTH / 2.0))
            .top(px(-(theme::CONTEXT_MARK_HIT_HEIGHT
                - theme::CONTEXT_METER_HEIGHT)
                / 2.0))
            .w(px(theme::CONTEXT_MARK_HIT_WIDTH))
            .h(px(theme::CONTEXT_MARK_HIT_HEIGHT))
            .flex()
            .justify_center()
            .tooltip(tooltip(theme, &title, ""))
            .child(
                div()
                    .w(px(theme::BORDER_WIDTH))
                    .h_full()
                    .group_hover(METER_GROUP, move |style| style.bg(rgb(mark))),
            )
    });
    div()
        .group(METER_GROUP)
        .absolute()
        .top(theme::rems_px(-theme::CONTEXT_METER_RISE))
        .left(px(space::L))
        .right(px(space::L))
        .h(theme::rems_px(theme::CONTEXT_METER_BOX_HEIGHT))
        .child(
            div()
                .absolute()
                .top_0()
                .left_0()
                .right_0()
                .h(theme::rems_px(theme::CONTEXT_LABEL_HEIGHT))
                .line_height(theme::rems_px(theme::CONTEXT_LABEL_HEIGHT))
                .flex()
                .justify_end()
                .font_family(theme.terminal_font_family.clone())
                .text_size(font_size::OVERLINE)
                .font_weight(FontWeight(weight::MEDIUM))
                .text_color(rgb(theme.text_subtle))
                .child(
                    div()
                        .absolute()
                        .left(relative(fraction))
                        .ml(px(-theme::CONTEXT_LABEL_WIDTH / 2.0))
                        .w(px(theme::CONTEXT_LABEL_WIDTH))
                        .flex()
                        .justify_center()
                        .child(left),
                )
                .child(right),
        )
        .child(
            div()
                .absolute()
                .top(theme::rems_px(theme::CONTEXT_LABEL_HEIGHT))
                .left_0()
                .right_0()
                .h(px(theme::CONTEXT_METER_HEIGHT))
                .rounded(px(radius::PILL))
                .bg(rail)
                .child(
                    div()
                        .h_full()
                        .w(relative(fraction))
                        .rounded(px(radius::PILL))
                        .bg(fill),
                )
                .children(ticks),
        )
}

/// A quiet chip (a fact, the usage, the effort): OVERLINE `text_subtle`, icon and text with
/// `space::XS` between, `px(XS)` of its own, never shrinking.
pub(super) fn quiet_chip(el: gpui::Div, theme: &Theme) -> gpui::Div {
    el.flex()
        .flex_none()
        .items_center()
        .gap(px(space::XS))
        .px(px(space::XS))
        .rounded(px(radius::CHIP))
        .text_size(font_size::OVERLINE)
        .text_color(rgb(theme.text_subtle))
}

/// The permission chip: a lightning icon and `text` in `status_needs_input`.
pub(super) fn permission_chip(text: String, theme: &Theme) -> gpui::Div {
    quiet_chip(div(), theme)
        .text_color(rgb(theme.status_needs_input))
        .child(icon_svg(
            Icon::Zap,
            theme::ICON_SIZE_SMALL,
            theme.status_needs_input,
        ))
        .child(text)
}

/// The model pill (Tern): `COMPOSER_PILL_HEIGHT` tall, `radius::MEDIUM`, a `layer[0]` fill with
/// no ring (hover `layer[1]`), the name in `text` at MEDIUM, the optional `lead` (the omp dock's
/// effort glyph) before it and a `text_subtle` chevron after. Callers add the tooltip and
/// `.on_press(..)`.
pub(super) fn model_pill(
    id: impl Into<gpui::ElementId>,
    lead: Option<gpui::AnyElement>,
    name: impl IntoElement,
    enabled: bool,
    theme: &Theme,
) -> gpui::Stateful<gpui::Div> {
    lift_press(
        div()
            .id(id)
            .flex()
            .flex_none()
            .items_center()
            .gap(px(space::XS))
            .h(theme::rems_px(theme::COMPOSER_PILL_HEIGHT))
            .px(px(space::S))
            .rounded(px(radius::MEDIUM))
            .bg(gpui::rgba(theme.layer[0]))
            .text_size(font_size::META)
            .font_weight(FontWeight(weight::MEDIUM))
            .text_color(rgb(theme.text))
            .children(lead)
            .child(name)
            .child(icon_svg(
                Icon::ChevronDown,
                theme::MODEL_CHEVRON_SIZE,
                theme.text_subtle,
            )),
        enabled,
        theme,
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_bar_room_is_the_text_column_less_the_cards_padding_in_13px_rems() {
        // Chat at 900 px: the 760 column less the page padding, less the card's two sides.
        let chat = theme::CHAT_COLUMN_WIDTH - 2.0 * theme::CHAT_COLUMN_PADDING;
        let pad = 2.0 * (space::M + theme::BORDER_WIDTH);
        assert_eq!(room_in(chat, 13.0), chat - pad);
        // A 26 px UI font halves the room that is measured in 13 px rems.
        assert_eq!(room_in(chat, 26.0), (chat - pad) / 2.0);
        // An omp pane among several spans its pane: no cap, only the page padding off.
        let pane = mkrew_ui::tsp::column_px(500.0, true);
        assert_eq!(
            room_in(pane, 13.0),
            500.0 - 2.0 * theme::CHAT_COLUMN_PADDING - pad
        );
        // Alone, the column caps at the Chat width however wide the pane is.
        assert_eq!(
            room_in(mkrew_ui::tsp::column_px(5000.0, false), 13.0),
            room_in(chat, 13.0)
        );
    }
}
