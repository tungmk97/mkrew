//! Connecting a GitHub or GitLab account: the dialog and the Settings page of the accounts.

use mkrew_core::forge::host_of;
use mkrew_protocol::{
    AccountState, ErrorCode, ForgeAccount, ForgeKind, ForgeRemoveParams, ForgeRepo, ForgeSetup,
    Outcome,
};
use mkrew_ui::db_connect::mask;
use mkrew_ui::pr_view::connect::{ConnectForm, Field as ForgeField, SignIn, host_of_repo};
use mkrew_ui::pr_view::{asks_to_delete, window_question};
use mkrew_ui::settings_dialog::Tab;

use super::pr_files::ACCOUNT_GONE;
use crate::*;

/// What "Sign in again" fills the form with: the address without `https://`, with its port.
fn address_of(account: &ForgeAccount) -> String {
    let url = &account.base_url;
    url.strip_prefix("https://").unwrap_or(url).to_owned()
}

/// What the connect dialog opens for.
pub(crate) enum ConnectTo {
    /// The user picks the host.
    Any,
    /// A host by its name and kind.
    Host(String, ForgeKind),
    /// "Sign in again" of an account.
    Account(Ulid),
}

impl ConnectTo {
    /// The host of the remote `repo` uses.
    pub(crate) fn remote_of(repo: &ForgeRepo) -> Option<ConnectTo> {
        host_of_repo(repo).map(|(host, kind)| ConnectTo::Host(host, kind))
    }
}

/// The open connect dialog.
pub(crate) struct PrConnect {
    form: ConnectForm,
    /// It was opened from Settings, which comes back when it closes.
    from_settings: bool,
}

impl Shell {
    pub(crate) fn open_connect_forge(
        &mut self,
        to: ConnectTo,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.connected_or_toast(cx).is_none() {
            return;
        }
        // Dialogs are drawn by the primary Space window only.
        if self.host_of(window) != self.primary_host() {
            return self.in_window(self.primary_host(), cx, move |shell, window, cx| {
                window.activate_window();
                shell.open_connect_forge(to, window, cx);
            });
        }
        self.forge_request::<ForgeSetup>(
            Request::ForgeSetup,
            move |shell, reply, window, cx| {
                let setup = match reply {
                    Ok(setup) => setup,
                    Err(error) => {
                        return shell.toast_error(format!("Cannot connect a host: {error}"), cx);
                    }
                };
                // One dialog at a time; Settings gives way to this one below.
                if shell.dialog_beside_settings() {
                    return;
                }
                let account = match to {
                    ConnectTo::Account(id) => match shell.prs.account(id) {
                        Some(account) => Some(account),
                        // Not the GitHub form instead: the token would go to another host.
                        None => return shell.toast_error(ACCOUNT_GONE, cx),
                    },
                    _ => None,
                };
                let (host, kind) = match (&to, account) {
                    (ConnectTo::Host(host, kind), _) => (Some(host.clone()), Some(*kind)),
                    (_, Some(account)) => (Some(address_of(account)), Some(account.kind)),
                    _ => (None, None),
                };
                let mut form = ConnectForm::new(&setup, host.as_deref());
                if let Some(kind) = kind
                    && form.kind != kind
                {
                    form.set_kind(kind);
                }
                if let Some(account) = account {
                    form.sign_in_again(account.source, &account.login);
                }
                // One dialog at a time: the settings come back when this one closes.
                let from_settings = shell.settings_dialog.is_some();
                if from_settings {
                    shell.close_settings_dialog(window, cx);
                }
                shell.close_menus();
                shell.pr_connect = Some(PrConnect {
                    form,
                    from_settings,
                });
                shell.dialog_serial += 1;
                window.focus(&shell.dialog_focus, cx);
                cx.notify();
            },
            window,
            cx,
        );
    }

    fn close_connect_forge(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        let from_settings = self.pr_connect.take().is_some_and(|d| d.from_settings);
        if from_settings {
            self.open_settings_dialog(window, cx);
            self.settings_do(|dialog, _| dialog.set_tab(Tab::PullRequests), window, cx);
        } else {
            self.focus_pane(window, cx);
        }
        cx.notify();
    }

    /// "Connect": `forge.connect` with what the form holds; a refusal shows in the form, which
    /// keeps its text.
    fn connect_forge(&mut self, window: &mut Window, cx: &mut Context<'_, Self>) {
        if self.connected_or_toast(cx).is_none() {
            return;
        }
        let Some(dialog) = self.pr_connect.as_mut() else {
            return;
        };
        let params = match dialog.form.build() {
            Ok(params) => params,
            Err(error) => {
                dialog.form.error = Some(error);
                cx.notify();
                return;
            }
        };
        if !dialog.form.begin() {
            return;
        }
        let serial = self.dialog_serial;
        cx.notify();
        self.forge_request::<ForgeAccount>(
            Request::ForgeConnect(params),
            move |shell, reply, window, cx| {
                let open = shell.dialog_serial == serial && shell.pr_connect.is_some();
                match reply {
                    Ok(_) => {
                        if open {
                            shell.close_connect_forge(window, cx);
                        }
                        shell.reload_prs(window, cx);
                    }
                    Err(error) => match shell.pr_connect.as_mut().filter(|_| open) {
                        Some(dialog) => dialog.form.failed(error),
                        None => tracing::warn!("forge.connect failed: {error}"),
                    },
                }
                cx.notify();
            },
            window,
            cx,
        );
    }

    /// "Remove" on the Settings page: one removal of an account at a time.
    fn remove_forge_account(
        &mut self,
        account_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        if self.connected_or_toast(cx).is_some() && self.prs.begin_remove(account_id) {
            cx.notify();
            // The daemon removes at once when it holds no drafts: the typed texts, which only
            // this window knows, are asked about first. Drafts of the daemon it names next.
            let (replies, drafts) = self.prs.unsent_of_account(account_id);
            match window_question(replies, drafts) {
                None => self.send_forge_remove(account_id, false, window, cx),
                Some(question) => {
                    self.ask_forge_remove(account_id, &question, false, window, cx);
                }
            }
        }
    }

    /// Unsent comments are named first and deleted only when the user says so (`confirm`).
    fn send_forge_remove(
        &mut self,
        account_id: Ulid,
        confirm: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let Some(connection) = self.connected_or_toast(cx) else {
            self.prs.end_remove(account_id);
            return;
        };
        let call = connection.request(Request::ForgeRemove(ForgeRemoveParams {
            account_id,
            confirm,
        }));
        cx.spawn_in(window, async move |this, cx| {
            let outcome = call.await;
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                let refusal = match outcome {
                    Ok(Outcome::Result(_)) => {
                        shell.prs.end_remove(account_id);
                        shell.prs.forget_account_replies(account_id);
                        shell.save_replies_now();
                        let change = shell.prs.removed(account_id);
                        shell.pr_apply(change, cx);
                        return shell.reload_prs(window, cx);
                    }
                    Ok(Outcome::Error(body))
                        if !confirm
                            && body.code == ErrorCode::InvalidState
                            && asks_to_delete(&body.message) =>
                    {
                        let unsent = format!("{}.", body.message);
                        return shell.ask_forge_remove(account_id, &unsent, true, window, cx);
                    }
                    Ok(Outcome::Error(body)) => body.message,
                    Err(error) => format!("{error:#}"),
                };
                shell.prs.end_remove(account_id);
                shell.toast_error(format!("Cannot remove the account: {refusal}"), cx);
                cx.notify();
            });
        })
        .detach();
    }

    fn ask_forge_remove(
        &mut self,
        account_id: Ulid,
        unsent: &str,
        confirm: bool,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let answer = window.prompt(
            PromptLevel::Critical,
            "Remove this account?",
            Some(unsent),
            &task_dialog::DELETE_ANSWERS,
            cx,
        );
        cx.spawn_in(window, async move |this, cx| {
            let delete = task_dialog::confirms_delete(answer.await.ok());
            let _ = Shell::answer(&this, cx, |shell, window, cx| {
                if delete {
                    shell.send_forge_remove(account_id, confirm, window, cx);
                } else {
                    shell.prs.end_remove(account_id);
                    cx.notify();
                }
            });
        })
        .detach();
    }

    /// Keys of the dialog: Tab moves between fields and buttons, Enter connects, Esc closes; the
    /// rest edits the focused field. A token never reaches the clipboard.
    fn connect_forge_key_down(
        &mut self,
        event: &KeyDownEvent,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let edge = (self.pr_connect.as_ref())
            .is_some_and(|d| d.form.at_edge(!event.keystroke.modifiers.shift));
        if self.dialog_nav(event, edge, window, cx, |shell, forward| {
            if let Some(dialog) = shell.pr_connect.as_mut() {
                dialog.form.enter(forward);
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
        let Some(dialog) = self.pr_connect.as_mut() else {
            return;
        };
        let form = &mut dialog.form;
        let focus = form.typing();
        match key {
            DialogKey::Cancel => return self.close_connect_forge(window, cx),
            DialogKey::Save | DialogKey::Enter => return self.connect_forge(window, cx),
            DialogKey::SwitchField => form.step(!event.keystroke.modifiers.shift),
            DialogKey::Paste => {
                if let (Some(text), Some(field)) = (paste, focus) {
                    form.edit(field, |input| {
                        input.insert(&text);
                    });
                }
            }
            DialogKey::Insert(text) => {
                if let Some(field) = focus {
                    form.edit(field, |input| {
                        input.insert(&text);
                    });
                }
            }
            // The token stays in its field.
            DialogKey::Copy | DialogKey::Cut if focus == Some(ForgeField::Token) => {}
            other => {
                if let Some(field) = focus {
                    copy_selection(&other, form.input(field), cx);
                    form.edit(field, |input| {
                        input.edit(&other);
                    });
                }
            }
        }
        cx.notify();
    }

    pub(crate) fn render_connect_forge(
        &self,
        dialog: &PrConnect,
        window: &Window,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let form = &dialog.form;
        let text_focused = self.dialog_focus.is_focused(window);
        let caption = |text: &'static str| {
            div()
                .text_size(font_size::META)
                .font_weight(FontWeight(weight::MEDIUM))
                .text_color(rgb(theme.text_dim))
                .child(text)
        };
        let group = |name: &'static str, control: gpui::AnyElement| {
            div()
                .flex()
                .flex_col()
                .items_start()
                .gap(px(space::XS))
                .child(caption(name))
                .child(control)
        };
        let field = |which: ForgeField, cx: &mut Context<'_, Self>| {
            let (id, label, placeholder, shown) = match which {
                ForgeField::Address => (
                    "forge-address",
                    "Address",
                    "git.example.com",
                    form.address.clone(),
                ),
                ForgeField::Token => ("forge-token", "Token", "Paste a token", mask(&form.token)),
            };
            let input = caret_field(
                id,
                &shown,
                placeholder,
                form.typing() == Some(which) && text_focused,
                theme,
                cx,
                move |shell, caret| {
                    if let Some(dialog) = shell.pr_connect.as_mut() {
                        dialog.form.focus = which;
                        (dialog.form.input_mut(which)).click(caret.at, caret.extend, caret.clicks);
                    }
                },
            );
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(caption(label))
                .child(input)
        };
        let mut kinds = segmented(theme);
        for (index, (kind, id, label)) in [
            (ForgeKind::Github, "forge-github", "GitHub"),
            (ForgeKind::Gitlab, "forge-gitlab", "GitLab"),
        ]
        .into_iter()
        .enumerate()
        {
            kinds = kinds.child(
                segment(id, form.kind == kind, theme)
                    .child(label)
                    .focusable_bordered(theme)
                    .chip_arrows(index, 2)
                    .on_click(cx.listener(move |shell, _, _, cx| {
                        if let Some(dialog) = shell.pr_connect.as_mut() {
                            dialog.form.set_kind(kind);
                        }
                        cx.notify();
                    })),
            );
        }
        // gh signs in to github.com; without a keyring it is the only way.
        let ways: Vec<SignIn> = (form.gh_logins.iter())
            .filter(|_| form.kind == ForgeKind::Github)
            .map(|login| SignIn::Gh(login.clone()))
            .collect();
        let sign_in = (!ways.is_empty()).then(|| {
            let ways: Vec<SignIn> = (ways.into_iter())
                .chain(form.keyring.then_some(SignIn::Token))
                .collect();
            let len = ways.len();
            let mut bar = segmented(theme).flex_wrap();
            for (index, way) in ways.into_iter().enumerate() {
                let label = match &way {
                    SignIn::Gh(login) => format!("Use gh sign-in ({login})"),
                    SignIn::Token => "Token".to_owned(),
                };
                bar = bar.child(
                    segment(("forge-way", index), form.sign_in == way, theme)
                        .child(label)
                        .focusable_bordered(theme)
                        .chip_arrows(index, len)
                        .on_click(cx.listener(move |shell, _, _, cx| {
                            if let Some(dialog) = shell.pr_connect.as_mut() {
                                dialog.form.set_sign_in(way.clone());
                            }
                            cx.notify();
                        })),
                );
            }
            group("Sign in with", bar.into_any_element())
        });
        let token = (form.visible().contains(&ForgeField::Token)).then(|| {
            let scope = match form.kind {
                ForgeKind::Github => "The token needs the repo scope.",
                ForgeKind::Gitlab => "The token needs the api scope.",
            };
            let link = form.token_page().map(|url| {
                row_action("forge-token-page".into(), "Create a token", theme)
                    .text_color(rgb(theme.accent_text))
                    .focus_stop(theme)
                    .tooltip(tooltip(theme, &url, ""))
                    .on_click(cx.listener(move |_, _, _, cx| cx.open_url(&url)))
            });
            div()
                .flex()
                .flex_col()
                .gap(px(space::XS))
                .child(field(ForgeField::Token, cx))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::S))
                        .child(meta_line(theme, scope.into()))
                        .children(link),
                )
                .children(self.machine_name().map(|machine| {
                    meta_line(
                        theme,
                        format!("The token is stored on {machine}, not on this computer.").into(),
                    )
                }))
        });
        let keyring = form.keyring_note().map(|note| dialog_text(note, theme));
        let body = dialog_body()
            .child(group("Host", kinds.into_any_element()))
            .children((form.kind == ForgeKind::Gitlab).then(|| field(ForgeField::Address, cx)))
            .children(sign_in)
            .children(token)
            .children(keyring)
            .children(form.error.clone().map(|error| error_note(error, theme)));
        let foot = dialog_foot(theme).child(if form.busy {
            disabled_button("forge-connect", "Connecting…", theme, true)
        } else {
            primary_button("forge-connect", "Connect", Some("↵".to_owned()), theme)
                .focus_stop_filled(theme)
                .on_click(cx.listener(|shell, _, window, cx| shell.connect_forge(window, cx)))
        });
        let panel = dialog_frame(
            floating_panel("forge-dialog", theme)
                .w(px(theme::DIALOG_WIDTH))
                .dialog_root(
                    &self.dialog_focus,
                    true,
                    cx.listener(Self::dialog_guard),
                    cx.listener(Self::connect_forge_key_down),
                )
                .relative()
                .child(self.typing(&self.dialog_focus, Self::connect_forge_key_down, cx)),
            DialogHead {
                wrap: false,
                icon: Icon::GitPullRequest,
                tone: DialogTone::Normal,
                title: "Connect a host".into(),
                sub: Some("Review pull requests and merge requests in Mkrew".into()),
            },
            Some(dialog_close("forge-dialog-close", theme).on_click(
                cx.listener(|shell, _, window, cx| shell.close_connect_forge(window, cx)),
            )),
            Some(body),
            Some(foot),
            theme,
        );
        Self::modal_shade("forge-dialog-shade", panel, cx)
    }

    /// The Settings page "Pull requests": one row per account.
    pub(crate) fn render_pr_accounts_page(
        &self,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Vec<gpui::AnyElement> {
        let inset =
            |block: gpui::AnyElement| div().px(px(space::S)).child(block).into_any_element();
        let mut page: Vec<gpui::AnyElement> = (self.prs.accounts().iter())
            .map(|account| self.forge_account_row(account, theme, cx))
            .collect();
        if page.is_empty() {
            page.push(inset(
                meta_line(theme, "No account yet.".into()).into_any_element(),
            ));
        }
        let add = if self.prs.accounts().is_empty() {
            button("forge-add", "Connect a host", theme, true).focus_stop_filled(theme)
        } else {
            secondary_button("forge-add", "Connect a host", theme).focusable_bordered(theme)
        };
        page.push(inset(
            div()
                .flex()
                .child(add.on_click(cx.listener(|shell, _, window, cx| {
                    shell.open_connect_forge(ConnectTo::Any, window, cx);
                })))
                .into_any_element(),
        ));
        page
    }

    /// Host and login, the state as an icon and a word, then "Sign in again" and Remove.
    fn forge_account_row(
        &self,
        account: &ForgeAccount,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let (icon, color, state) = match account.state {
            AccountState::Ok => (Icon::CircleCheck, theme.success_text, "Connected"),
            AccountState::Offline => (Icon::TriangleAlert, theme.status_needs_input, "Offline"),
            AccountState::SignedOut => (Icon::CircleAlert, theme.danger_text, "Signed out"),
            AccountState::Limited => (Icon::Clock, theme.status_needs_input, "Rate limited"),
            AccountState::Untrusted => (
                Icon::CircleAlert,
                theme.danger_text,
                "Certificate not trusted",
            ),
        };
        let host = host_of(&account.base_url).to_owned();
        let kind = account.kind;
        let id = account.id;
        let name = match kind {
            ForgeKind::Github => "GitHub",
            ForgeKind::Gitlab => "GitLab",
        };
        let detail = match &account.version {
            Some(version) => format!("{} · {name} {version}", account.login),
            None => format!("{} · {name}", account.login),
        };
        div()
            .id(SharedString::from(format!("forge-account-{id}")))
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
                            .truncate()
                            .text_size(font_size::BODY)
                            .font_weight(FontWeight(weight::MEDIUM))
                            .text_color(rgb(theme.text))
                            .child(host),
                    )
                    .child(meta_line(theme, detail.into()))
                    .child(
                        div()
                            .flex()
                            .items_center()
                            .gap(px(space::XS))
                            .text_size(font_size::META)
                            .text_color(rgb(theme.text_muted))
                            .child(icon_svg(icon, theme::ICON_SIZE_SMALL, color))
                            .child(state),
                    ),
            )
            .child(
                secondary_button("forge-sign-in", "Sign in again", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.open_connect_forge(ConnectTo::Account(id), window, cx);
                    })),
            )
            .child(if self.prs.removing(id) {
                disabled_button("forge-remove", "Removing…", theme, false)
            } else {
                danger_button("forge-remove", "Remove", theme)
                    .focusable_bordered(theme)
                    .on_click(cx.listener(move |shell, _, window, cx| {
                        shell.remove_forge_account(id, window, cx);
                    }))
            })
            .into_any_element()
    }
}
