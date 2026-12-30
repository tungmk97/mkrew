//! The settings dialog's table (SPEC §20.0, ADR 0073): one [`Setting`] per `settings.toml`
//! key, so the UI builds its rows from data and a test keeps the table and the template in step.

use std::path::Path;

use crate::settings::{Settings, SettingsError, THEME_NAMES, write_value};

/// A page of the dialog (Keyboard is the UI's own).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Page {
    General,
    Appearance,
    Notifications,
    Voice,
    Jira,
    Phone,
    Features,
}

impl Page {
    pub const ALL: [Page; 7] = [
        Page::General,
        Page::Appearance,
        Page::Notifications,
        Page::Voice,
        Page::Jira,
        Page::Phone,
        Page::Features,
    ];

    pub fn title(self) -> &'static str {
        match self {
            Page::General => "General",
            Page::Appearance => "Appearance",
            Page::Notifications => "Notifications",
            Page::Voice => "Voice",
            Page::Jira => "Jira",
            Page::Phone => "Phone",
            Page::Features => "Features",
        }
    }
}

/// How a value is edited. Ranges are checked by serde when the file is parsed.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Bool,
    /// One of these TOML strings.
    Choice(&'static [&'static str]),
    /// A whole number.
    Number,
    Text,
    /// An installed font family; empty = the built-in default.
    Font,
    /// One of these names, picked from a searchable list (too many for `Choice`).
    List(&'static [&'static str]),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Setting {
    pub page: Page,
    /// The card the row sits in on its page (a UI group; `section` stays the TOML table).
    /// Rows of one group are contiguous in [`SETTINGS`]; hidden rows have none.
    pub group: &'static str,
    pub section: &'static str,
    pub key: &'static str,
    pub kind: Kind,
    pub label: &'static str,
    pub help: &'static str,
    /// Set by another control (dragging a panel edge); listed for the template check only.
    pub hidden: bool,
}

const fn row(
    page: Page,
    group: &'static str,
    section: &'static str,
    key: &'static str,
    kind: Kind,
    label: &'static str,
    help: &'static str,
) -> Setting {
    Setting {
        page,
        group,
        section,
        key,
        kind,
        label,
        help,
        hidden: false,
    }
}

const fn hidden(section: &'static str, key: &'static str) -> Setting {
    Setting {
        page: Page::Appearance,
        group: "",
        section,
        key,
        kind: Kind::Number,
        label: "",
        help: "",
        hidden: true,
    }
}

use Kind::{Bool, Choice, Font, List, Number, Text};
use Page::{Appearance, Features, General, Jira, Notifications, Phone, Voice};

/// Every `settings.toml` key, in page order.
pub const SETTINGS: &[Setting] = &[
    row(
        General,
        "System",
        "awake",
        "keep_awake",
        Bool,
        "Keep the PC awake",
        "While an agent works, the PC does not sleep.",
    ),
    row(
        General,
        "System",
        "ui",
        "close_to_tray",
        Bool,
        "Close to tray",
        "The window's ✕ hides Mkrew instead of quitting: to the tray icon on Windows, like Cmd+H on macOS (the Dock icon brings it back).",
    ),
    row(
        General,
        "Windows",
        "ui",
        "window_mode",
        Choice(&["single", "per_workspace"]),
        "Windows",
        "Single: one window, every workspace in the sidebar. Per workspace: each workspace has its own window.",
    ),
    row(
        General,
        "Windows",
        "ui",
        "open_workspace",
        Choice(&["ask", "new_window", "replace"]),
        "Open workspace",
        "With a window per workspace: ask each time, open a new window, or replace the workspace of the current one.",
    ),
    row(
        General,
        "Layout",
        "ui",
        "panel_side",
        Choice(&["right", "left"]),
        "Panel side",
        "Where the Files / Session / Git panel sits next to the panes.",
    ),
    row(
        General,
        "Layout",
        "ui",
        "run_button",
        Bool,
        "Run button",
        "Shows Run in the title bar. Off leaves more room for tabs; the command palette still has the Run commands.",
    ),
    row(
        General,
        "Workspace",
        "composer",
        "file_ref",
        Text,
        "File reference",
        "How a picked file is typed in the composer; {path} is the path.",
    ),
    row(
        General,
        "Workspace",
        "zed",
        "follow_debounce_ms",
        Number,
        "Follow in Zed wait",
        "Milliseconds after the agent's last edit before Zed opens the file.",
    ),
    row(
        General,
        "Workspace",
        "ui",
        "reading_width",
        Bool,
        "Reading width",
        "Agent panes start narrow (about 120–140 columns, centered).",
    ),
    row(
        General,
        "Workspace",
        "ui",
        "chat_default",
        Bool,
        "Chat view by default",
        "Agent panes open as a chat instead of the terminal (Claude, Codex and omp).",
    ),
    row(
        General,
        "Workspace",
        "ui",
        "board_all_workspaces",
        Bool,
        "Board shows all workspaces",
        "The Board lists every workspace's tasks (its This workspace | All workspaces switch writes it).",
    ),
    row(
        General,
        "Workspace",
        "notes",
        "folder",
        Text,
        "Notes folder",
        "Where New note saves its file: empty is the workspace root, a relative path is below it, a full path (not ~) is used as is.",
    ),
    row(
        General,
        "Meetings",
        "meeting",
        "recording_folder",
        Text,
        "Recordings folder",
        "Where the audio of a recorded meeting is saved: a full path (not ~); empty is Mkrew's data folder.",
    ),
    row(
        General,
        "Meetings",
        "meeting",
        "hide_from_sharing",
        Bool,
        "Hide the floating transcript from sharing",
        "People who watch your shared screen do not see it. Your own screenshots do not show it either.",
    ),
    row(
        General,
        "Terminal",
        "terminal",
        "option_as_meta",
        Bool,
        "Option as Meta",
        "macOS: Option sends Esc + the key (Option+B / F move by word in a shell) instead of typing é, @ or €.",
    ),
    row(
        Appearance,
        "Theme",
        "ui",
        "theme",
        Choice(&["system", "light", "dark"]),
        "Theme",
        "System follows the OS.",
    ),
    row(
        Appearance,
        "Theme",
        "ui",
        "light_theme",
        List(THEME_NAMES),
        "Light mode theme",
        "Used in Light mode and when the OS is light.",
    ),
    row(
        Appearance,
        "Theme",
        "ui",
        "dark_theme",
        List(THEME_NAMES),
        "Dark mode theme",
        "Used in Dark mode and when the OS is dark.",
    ),
    row(
        Appearance,
        "Fonts",
        "ui",
        "font_family",
        Font,
        "App font",
        "An installed font; Default is the system UI font.",
    ),
    row(
        Appearance,
        "Fonts",
        "ui",
        "font_size",
        Number,
        "App font size",
        "8–32 px.",
    ),
    row(
        Appearance,
        "Fonts",
        "terminal",
        "font_family",
        Font,
        "Code font",
        "Terminal, Files and Git; pick a monospace font.",
    ),
    row(
        Appearance,
        "Fonts",
        "terminal",
        "font_size",
        Number,
        "Code font size",
        "8–32 px.",
    ),
    row(
        Appearance,
        "Diffs",
        "ui",
        "diff_mode",
        Choice(&["unified", "split"]),
        "Diff layout",
        "Unified: one column. Split: old | new.",
    ),
    row(
        Appearance,
        "Diffs",
        "ui",
        "diff_wrap",
        Bool,
        "Wrap long diff lines",
        "Off: lines are cut at the pane edge.",
    ),
    row(
        Appearance,
        "Markdown",
        "ui",
        "md_mode",
        Choice(&["preview", "split", "source"]),
        "Markdown files open in",
        "Preview, Split (source | preview) or Source; switching a file's mode writes it.",
    ),
    hidden("ui", "md_split"),
    hidden("ui", "inspector_width"),
    hidden("ui", "sidebar_width"),
    hidden("ui", "sidebar"),
    hidden("ui", "right_panel"),
    hidden("meeting", "output_device"),
    hidden("meeting", "input_device"),
    Setting {
        kind: Kind::Bool,
        ..hidden("meeting", "translate")
    },
    Setting {
        kind: Kind::Bool,
        ..hidden("meeting", "record")
    },
    Setting {
        kind: Kind::Bool,
        ..hidden("security", "osv_offline")
    },
    hidden("security", "rules_dir"),
    hidden("security", "opengrep"),
    hidden("security", "osv_scanner"),
    hidden("security", "gitleaks"),
    row(
        Notifications,
        "Alerts",
        "notify",
        "needs_input",
        Bool,
        "When an agent needs you",
        "An OS notification.",
    ),
    row(
        Notifications,
        "Alerts",
        "notify",
        "done",
        Bool,
        "When an agent is done",
        "An OS notification.",
    ),
    row(
        Notifications,
        "Alerts",
        "notify",
        "schedules",
        Bool,
        "When a schedule runs",
        "An OS notification when it starts or fails.",
    ),
    row(
        Notifications,
        "Alerts",
        "notify",
        "pull_requests",
        Bool,
        "When a pull request needs you",
        "A review asked for, an answer in your thread, requested changes or failed checks.",
    ),
    row(
        Notifications,
        "Delivery",
        "notify",
        "sound",
        Bool,
        "Sound",
        "Notifications play the OS sound.",
    ),
    row(
        Notifications,
        "Delivery",
        "notify",
        "flash_taskbar",
        Bool,
        "Flash the taskbar",
        "While an agent needs you and Mkrew is not focused: Windows flashes the taskbar button, macOS bounces the Dock icon.",
    ),
    row(
        Voice,
        "Service",
        "voice",
        "base_url",
        Text,
        "API URL",
        "An OpenAI-compatible speech-to-text API.",
    ),
    row(Voice, "Service", "voice", "model", Text, "Model", ""),
    row(
        Voice,
        "Service",
        "voice",
        "api_key_env",
        Text,
        "API key variable",
        "The environment variable holding the key; empty: no key. Restart Mkrew after setting it.",
    ),
    row(
        Voice,
        "Recording",
        "voice",
        "language",
        Text,
        "Language",
        "Empty detects it per recording; vi or en forces one.",
    ),
    row(
        Voice,
        "Recording",
        "voice",
        "prompt",
        Text,
        "Spelling hint",
        "Words the model should spell as written.",
    ),
    row(
        Voice,
        "Recording",
        "voice",
        "max_seconds",
        Number,
        "Longest recording",
        "1–600 seconds.",
    ),
    row(
        Jira,
        "Connection",
        "jira",
        "site",
        Text,
        "Site",
        "Like acme.atlassian.net; empty turns Jira off.",
    ),
    row(
        Jira,
        "Connection",
        "jira",
        "email",
        Text,
        "Email",
        "Your Atlassian account email.",
    ),
    row(
        Jira,
        "Connection",
        "jira",
        "api_token_env",
        Text,
        "API token variable",
        "The environment variable holding the token.",
    ),
    row(
        Jira,
        "Board",
        "jira",
        "mine",
        Bool,
        "Only my issues",
        "The Board lists only issues assigned to you (its All | Mine filter writes it).",
    ),
    row(
        Jira,
        "Board",
        "jira",
        "layout",
        Choice(&["list", "kanban"]),
        "Layout",
        "List shows issues under their parent; Kanban one column per status.",
    ),
    row(
        Phone,
        "Access",
        "web",
        "enabled",
        Bool,
        "Phone access",
        "The daemon runs mk web for phones on your tailnet.",
    ),
    row(
        Phone,
        "Access",
        "web",
        "push",
        Bool,
        "Phone notifications",
        "mk web notifies phones that opted in.",
    ),
    row(
        Features,
        "Panels",
        "features",
        "docs",
        Bool,
        "Docs view",
        "Markdown docs with comments.",
    ),
    row(
        Features,
        "Panels",
        "features",
        "session",
        Bool,
        "Session tab",
        "The right panel's Session tab (session cards and thread).",
    ),
    row(
        Features,
        "Panels",
        "features",
        "share",
        Bool,
        "Share button",
        "The pane's Share button (Follow in Zed).",
    ),
    row(
        Features,
        "Sessions",
        "features",
        "turns",
        Bool,
        "Turn snapshots",
        "The agent's Turns… dialog; applies to sessions started after the change.",
    ),
];

impl Setting {
    /// `section.key`, e.g. `ui.theme`.
    pub fn id(&self) -> String {
        format!("{}.{}", self.section, self.key)
    }

    /// The value in `settings` as the dialog shows it: `true`, `dark`, `13`, or the raw text.
    pub fn current(&self, settings: &Settings) -> String {
        // Never fails in practice: every settings type is plain data with string keys.
        let Ok(toml::Value::Table(table)) = toml::Value::try_from(settings) else {
            return String::new();
        };
        match table
            .get(self.section)
            .and_then(|section| section.get(self.key))
        {
            Some(toml::Value::String(text)) => text.clone(),
            Some(value) => value.to_string(),
            None => String::new(),
        }
    }

    /// `text` as the TOML literal written for this setting. A number with other characters is
    /// written as a string, so the parse refuses it with serde's own message.
    pub fn literal(&self, text: &str) -> String {
        let text = if self.kind == Kind::Text {
            text
        } else {
            text.trim()
        };
        match self.kind {
            Kind::Bool => text.to_owned(),
            Kind::Number if !text.is_empty() && text.bytes().all(|b| b.is_ascii_digit()) => {
                text.to_owned()
            }
            _ => toml::Value::String(text.to_owned()).to_string(),
        }
    }

    /// Saves `text` (see [`Self::literal`]); nothing is written when the result does not parse.
    pub fn write(&self, path: &Path, text: &str) -> Result<(), SettingsError> {
        write_value(path, self.section, self.key, &self.literal(text))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::settings::{Settings, load, template};
    use std::collections::BTreeSet;

    /// `section.key` of every key the template lists (commented or not).
    fn template_keys() -> BTreeSet<String> {
        let mut section = String::new();
        let mut keys = BTreeSet::new();
        for line in template().lines() {
            let line = line.trim_start_matches('#').trim();
            if let Some(name) = line.strip_prefix('[').and_then(|l| l.strip_suffix(']')) {
                section = name.to_owned();
            } else if let Some((key, _)) = line.split_once(" = ")
                && !key.contains(' ')
                && !section.is_empty()
            {
                keys.insert(format!("{section}.{key}"));
            }
        }
        keys
    }

    fn setting(id: &str) -> &'static Setting {
        SETTINGS.iter().find(|s| s.id() == id).unwrap()
    }

    #[test]
    fn the_close_help_names_macos() {
        let help = setting("ui.close_to_tray").help;
        assert!(help.contains("macOS") && help.contains("Dock"), "{help}");
    }

    #[test]
    fn the_flash_help_names_the_dock() {
        assert!(setting("notify.flash_taskbar").help.contains("Dock"));
    }

    #[test]
    fn chat_default_is_a_general_switch_off_by_default() {
        let s = setting("ui.chat_default");
        assert_eq!(s.current(&Settings::default()), "false");
        assert_eq!(s.page, Page::General);
    }

    #[test]
    fn window_settings_are_visible_choices_with_their_defaults() {
        let mode = setting("ui.window_mode");
        assert_eq!(mode.kind, Kind::Choice(&["single", "per_workspace"]));
        assert_eq!(mode.current(&Settings::default()), "single");
        assert_eq!(mode.page, Page::General);
        assert!(!mode.hidden);
        let open = setting("ui.open_workspace");
        assert_eq!(open.kind, Kind::Choice(&["ask", "new_window", "replace"]));
        assert_eq!(open.current(&Settings::default()), "ask");
        let side = setting("ui.panel_side");
        assert_eq!(side.kind, Kind::Choice(&["right", "left"]));
        assert_eq!(side.current(&Settings::default()), "right");
    }

    #[test]
    fn the_notes_folder_is_a_general_text_field_empty_by_default() {
        let s = setting("notes.folder");
        assert_eq!((s.page, s.kind), (Page::General, Kind::Text));
        assert_eq!(s.current(&Settings::default()), "");
    }

    #[test]
    fn every_template_key_has_exactly_one_setting() {
        let table: Vec<String> = SETTINGS.iter().map(Setting::id).collect();
        let unique: BTreeSet<String> = table.iter().cloned().collect();
        assert_eq!(unique.len(), table.len(), "a key is listed twice");
        assert_eq!(unique, template_keys());
    }

    #[test]
    fn every_setting_has_a_group_and_a_groups_rows_are_contiguous() {
        let shown: Vec<&Setting> = SETTINGS.iter().filter(|s| !s.hidden).collect();
        for s in &shown {
            assert!(!s.group.is_empty(), "{} has no group", s.id());
        }
        let mut closed: Vec<(Page, &str)> = Vec::new();
        let mut open: Option<(Page, &str)> = None;
        for s in shown {
            let key = (s.page, s.group);
            if open != Some(key) {
                assert!(
                    !closed.contains(&key),
                    "group {:?} of {:?} is split by another group",
                    s.group,
                    s.page
                );
                if let Some(previous) = open.replace(key) {
                    closed.push(previous);
                }
            }
        }
    }

    #[test]
    fn writing_each_default_reads_it_back_and_keeps_comments() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let defaults = Settings::default();
        for setting in SETTINGS {
            let text = setting.current(&defaults);
            setting
                .write(&path, &text)
                .unwrap_or_else(|e| panic!("{}: {e}", setting.id()));
            let loaded = load(&path).unwrap();
            assert_eq!(setting.current(&loaded), text, "{}", setting.id());
        }
        let written = std::fs::read_to_string(&path).unwrap();
        assert!(
            written.starts_with("# Mkrew settings"),
            "the template comments stay"
        );
        assert_eq!(load(&path).unwrap(), defaults);
    }

    #[test]
    fn out_of_range_values_are_refused_and_the_file_is_unchanged() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        std::fs::write(&path, "[ui]\nfont_size = 14\n").unwrap();
        for (id, text, message) in [
            ("ui.font_size", "40", "font_size must be 8–32 px, got 40"),
            (
                "voice.max_seconds",
                "0",
                "max_seconds must be 1–600 seconds, got 0",
            ),
        ] {
            let error = setting(id).write(&path, text).unwrap_err();
            assert!(error.to_string().contains(message), "{id}: {error}");
        }
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "[ui]\nfont_size = 14\n"
        );
    }

    #[test]
    fn a_number_with_letters_is_refused() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        assert!(setting("ui.font_size").write(&path, "1a").is_err());
        assert!(!path.exists(), "nothing written");
    }

    #[test]
    fn text_is_written_as_an_escaped_toml_string() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("settings.toml");
        let text = r#"Sửa "lỗi" C:\repo"#;
        setting("voice.prompt").write(&path, text).unwrap();
        assert_eq!(load(&path).unwrap().voice.prompt, text);
    }

    #[test]
    fn values_show_as_their_toml_names() {
        let defaults = Settings::default();
        assert_eq!(setting("ui.theme").current(&defaults), "system");
        assert_eq!(
            setting("terminal.option_as_meta").current(&defaults),
            "false"
        );
        assert_eq!(setting("ui.diff_wrap").current(&defaults), "true");
        assert_eq!(setting("ui.font_size").current(&defaults), "13");
        assert_eq!(setting("composer.file_ref").current(&defaults), "@{path}");
    }
}
