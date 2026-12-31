//! Keyboard shortcuts (SPEC §13): the commands, their defaults and `<config>/mkrew/keymap.toml`.
//! Pure, so it is unit-tested; `main.rs` turns the bindings into GPUI key bindings.
//!
//! The file maps command names to keystrokes in GPUI syntax, e.g.
//! `close_pane = "ctrl-shift-q"`. An unknown command, an invalid keystroke or a keystroke
//! already bound to another command is reported and that entry keeps its default.
//!
//! While a terminal has focus only bound keystrokes are intercepted; everything else goes to
//! the session, so the defaults avoid plain `Ctrl+<letter>` (Ctrl+C, Ctrl+R… reach the agent),
//! except Files-only commands (ADR 0028).

use std::path::Path;

use gpui::Keystroke;

use crate::board::CardKey;
use crate::split::{Direction, Preset};

/// The OS whose conventions apply: default shortcuts, shortcut text and text-field keys
/// (SPEC §13, ADR 0098). Functions take it explicitly so the macOS rules are tested on any OS.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Os {
    Windows,
    Mac,
    Linux,
}

impl Os {
    /// The OS this build runs on.
    pub const CURRENT: Os = if cfg!(target_os = "macos") {
        Os::Mac
    } else if cfg!(windows) {
        Os::Windows
    } else {
        Os::Linux
    };
}

/// A fixed UI text that names keys: `$mac` in a macOS build ("⌘↩ to send"), else `$pc`
/// ("Ctrl+Enter to send"). Both are `&'static str`. For keys of `keymap.toml` use
/// [`Keymap::label`] instead, which follows the user's bindings.
#[macro_export]
macro_rules! os_text {
    ($pc:expr, $mac:expr $(,)?) => {
        if cfg!(target_os = "macos") { $mac } else { $pc }
    };
}

/// Something a shortcut does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Command {
    AddWorkspace,
    /// Jump to workspace 1–9 (sidebar order).
    Workspace(u8),
    NextWorkspace,
    PreviousWorkspace,
    NewShellTab,
    NewAgentTab,
    /// A new note file in a new tab (ADR 0108).
    NewNote,
    NextTab,
    PreviousTab,
    /// Jump to tab 1–9.
    Tab(u8),
    /// Edit the active tab's title inline.
    RenameTab,
    CloseTab,
    SplitRight,
    SplitDown,
    /// Split the focused pane to the right with the workspace's default agent (+ Agent).
    SplitAgent,
    /// Split the focused pane to the right with the workspace's default shell (+ Shell).
    SplitShell,
    /// Split the focused pane to the right with a new browser pane (ADR 0111).
    SplitBrowser,
    /// Focus the browser pane's address field (ADR 0111).
    BrowserAddress,
    BrowserBack,
    BrowserForward,
    BrowserReload,
    /// The browser pane's page in the system browser.
    BrowserOpenExternal,
    /// Open the connection dialog for the workspace (ADR 0123).
    DbNewConnection,
    /// Write the pane's staged cell edits.
    DbWrite,
    /// Drop the pane's staged cell edits.
    DbRevert,
    /// Run the SQL tab (the selection, else all of it).
    DbExecute,
    /// Run the statement under the caret.
    DbExecuteLine,
    /// Cancel the running query.
    DbStop,
    /// Focus the Browse view's "Filter in any column" field.
    DbFilter,
    /// Read the shown table again.
    DbRefresh,
    DbShowBrowse,
    DbShowExecute,
    /// Open a Meeting pane (ADR 0132).
    MeetingOpen,
    /// Start a meeting, or end the live one.
    MeetingToggle,
    /// Type the meeting time into the notes.
    MeetingStamp,
    /// The keywords of the workspace's meetings.
    MeetingKeywords,
    /// Show the live transcript in a small window on top, or close it (ADR 0153).
    MeetingFloat,
    /// Open or focus the Agent Review pane (ADR 0135).
    ReviewOpen,
    /// Agent Review only: scan, or cancel the running scan.
    ReviewScan,
    /// Agent Review only: show the prompt for an agent.
    ReviewAssess,
    /// Agent Review only: open a session that makes the suggested change.
    ReviewApply,
    /// Agent Review only: copy the suggestion.
    ReviewCopy,
    /// Agent Review only: the change is made.
    ReviewApplied,
    /// Agent Review only: dismiss the finding, or reopen it.
    ReviewDismiss,
    /// Agent Review only: delete the agent's suggestion.
    ReviewDeleteAnswer,
    /// Agent Review only: the project filter and settings.
    ReviewProjects,
    /// Agent Review only: delete everything it stored.
    ReviewClear,
    /// Show the E2E pane (spec 2026-12-26).
    E2eOpen,
    /// Run the smoke cases.
    E2eSmoke,
    /// Run the failed cases of the shown run again.
    E2eRerunFailed,
    E2eStop,
    /// Show the list of small developer tools (SPEC §20T).
    ToolsOpen,
    /// Tools pane only: copy the result.
    ToolsCopy,
    /// Look for security problems in the shown workspace.
    SecurityScan,
    SecurityStop,
    /// Ask an agent to fix the picked findings.
    SecurityFix,
    /// Lay the active tab out as a preset (SPEC §10), starting the panes it lacks.
    Layout(Preset),
    /// Give every pane of the active tab an equal share.
    EqualizePanes,
    Focus(Direction),
    /// Move the divider next to the focused pane.
    Resize(Direction),
    /// Toggle the focused pane filling the whole tab.
    ZoomPane,
    ClosePane,
    /// Edit the focused pane's (session's) title inline in its header.
    RenamePane,
    /// Terminal only: copy the mouse selection.
    Copy,
    /// Terminal only: paste the clipboard (bracketed when the program asked for it).
    Paste,
    /// Terminal only: one screen back into / forward through the UI-side scrollback.
    PageUp,
    PageDown,
    /// Terminal only: open (or refocus) the find bar over the scrollback.
    Find,
    /// Open the active workspace in Zed.
    OpenInZed,
    /// Jump to the next Inbox entry (after the focused session, wrapping).
    NextInbox,
    /// Jump to the previous Inbox entry (before the focused session, wrapping).
    PreviousInbox,
    /// Peek the first Inbox entry (↑ / ↓ cycle, Esc closes; §20A.1).
    Peek,
    /// Open the prompt composer of the focused agent pane (§20B.1).
    OpenComposer,
    /// Switch the focused agent pane between Terminal and Chat (ADR 0104).
    ToggleChat,
    /// Send the picked lines (Files, Git diff) or the terminal selection to an agent's
    /// composer (§20B.4).
    SendSelection,
    /// Terminal only: keyboard selection with vi keys (copy mode, SPEC §10).
    CopyMode,
    /// Terminal only: label the links on screen; typing a label opens that link (SPEC §10).
    LinkHints,
    /// Show the active workspace's task board.
    ShowBoard,
    /// Show the active workspace's terminal tabs.
    ShowTerminals,
    /// Show the active workspace's Markdown docs.
    ShowDocs,
    /// Docs only: switch between the rendered preview and the source with line numbers.
    ToggleDocSource,
    /// Docs only: comment on the selected lines.
    AddComment,
    /// Docs only: send the shown file's open (or selected) comments to an agent session.
    SendComments,
    /// Docs / Git: pick the first line (block) in view, or grow the pick one line (block) down.
    PickDown,
    /// Docs / Git: the same upwards; shrinks a pick that was grown down.
    PickUp,
    /// Open the right panel on the file tree and give it the keyboard.
    ShowFileTree,
    /// Tree only: show or hide git-ignored files in the tree.
    ToggleIgnored,
    /// File pane only: save the opened file (Ctrl+S, ADR 0028).
    SaveFile,
    /// File pane only: open the find bar over the opened file (Ctrl+F).
    FindInFile,
    /// File pane only: open the find bar with its replace row (Ctrl+H).
    ReplaceInFile,
    /// File pane only: close it, asking about unsaved text (Ctrl+W).
    CloseFileTab,
    /// File pane only: switch a Markdown file between its rendered preview and its source.
    ToggleFilePreview,
    /// File pane only: show a Markdown file's source and live preview side by side, or not.
    ToggleFileSplit,
    /// Media view only: zoom in one step (Ctrl+=, ADR 0122).
    MediaZoomIn,
    /// Media view only: zoom out one step (Ctrl+-).
    MediaZoomOut,
    /// Media view only: fit the view, or actual size (0).
    MediaFitToggle,
    /// Media view only: copy the image (Ctrl+C).
    MediaCopy,
    /// Floating media preview only: open it as a pane (Shift+Enter).
    MediaOpenAsPane,
    /// Open the right panel on the Git tab and give its list the keyboard.
    ShowGitPanel,
    /// Open the right panel on the Schedules tab.
    ShowSchedules,
    /// Open the right panel on the Security tab.
    ShowSecurity,
    /// Open the right panel on the pull requests tab.
    ShowPullRequests,
    /// Connect a GitHub or GitLab account. Palette only by default.
    ConnectForge,
    /// Open the diff in a new tab, or focus its pane while it is open.
    ShowDiff,
    /// Git only: switch between Working changes and Against base.
    GitToggleMode,
    /// Git only: switch to the commit History and back.
    GitToggleHistory,
    /// Git only: the next / previous hunk of the shown diff.
    GitNextHunk,
    GitPreviousHunk,
    /// Git only: stage / unstage the selected file, or its current hunk.
    GitStage,
    GitUnstage,
    /// Git only: move the keyboard to the commit message box (Working changes).
    GitFocusCommit,
    /// Git only: switch the diff viewer between Unified and Split.
    GitToggleDiffMode,
    /// Git only: mark the selected file as viewed, or clear the mark (SPEC §12B, ADR 0065).
    GitToggleViewed,
    /// Git only: stage every file of the selected file's group (Unstaged + Untracked without
    /// one).
    GitStageAll,
    /// Git only: unstage every Staged file.
    GitUnstageAll,
    /// Git only: open the discard confirmation of the current hunk, else of the selected file.
    GitDiscard,
    /// Git only: fetch the shown repository.
    GitFetch,
    /// Git only: push the shown repository's branch.
    GitPush,
    /// Open the palette on its Files scope: fuzzy-find a file of the active workspace and open it as a file tab.
    QuickOpen,
    /// Open the palette on its Search scope: the text of the active workspace's files.
    SearchInFiles,
    /// Open the new task dialog for the active workspace.
    NewTask,
    /// Board only: run the selected Todo card.
    RunTask,
    /// Board only: select a card (arrows), move the selected card a column (Shift+←/→), open
    /// it (Enter) or edit it (`e`).
    Card(CardKey),
    /// Start the workspace's run commands (opens Run setup when none is saved yet).
    RunStart,
    /// Restart the workspace's live run sessions.
    RunRestart,
    /// Stop the workspace's live run sessions.
    RunStop,
    /// Open the command palette (every command, plus "Go to" workspace / session / task).
    CommandPalette,
    /// Open the Settings dialog (ADR 0073).
    OpenSettings,
    /// Cycle the theme System → Light → Dark (ADR 0027), saved as `[ui] theme`.
    ToggleTheme,
    /// Pick a built-in theme for the slot shown (ADR 0078), saved as `[ui] dark_theme` /
    /// `light_theme`.
    SelectTheme,
    /// Toggle the window filling the whole screen (not remembered across restarts).
    ToggleFullScreen,
    /// Hide or show the workspace sidebar (remembered as `[ui] sidebar`).
    ToggleSidebar,
    /// Narrow the workspace sidebar to the compact rail, or widen it back (a hidden sidebar
    /// comes back as the rail). Remembered as `[ui] sidebar`.
    ToggleCompactSidebar,
    /// Show or hide the session panel right of Terminals (SPEC §10); from another view it
    /// shows Terminals with the panel open.
    ToggleInspector,
    /// Start recording the microphone, or stop and type the speech as text into the field or
    /// terminal that has the keyboard (SPEC §20G).
    VoiceInput,
    /// Ask an agent any question, outside every project (ADR 0061).
    AskAi,
    /// Open the menu a right-click would open on what has the keyboard (SPEC §13); pressed
    /// while a menu is open it closes it.
    ContextMenu,
    /// Show the sidebar if hidden (the compact rail widens: it has no filter) and give its
    /// filter the keyboard with the active row highlighted; again while it has the keyboard
    /// gives it back to the pane.
    FocusSidebar,
    /// Board only: approve the selected Review card (its Approve button).
    ApproveCard,
    /// Docs / Git: select the next / previous comment thread and scroll it into view.
    NextComment,
    PreviousComment,
    /// Docs / Git: open the reply field of the selected thread.
    ReplyComment,
    /// Docs / Git: resolve (or reopen) the selected thread.
    ResolveComment,
    /// Move the active terminal tab (a file tab is one too) one place left / right,
    /// within its pinned / unpinned group.
    MoveTabLeft,
    MoveTabRight,
    /// Move the active terminal tab into a new window of its own (spec 2026-11-10, ADR 0096).
    MoveTabToNewWindow,
    /// Move the Files / Session / Git panel to the other side of the panes (ADR 0115), saved
    /// as `[ui] panel_side`.
    TogglePanelSide,
    /// Open each picked workspace in its own window (ADR 0115): `[ui] window_mode` becomes
    /// `per_workspace`. Palette, Settings and the Split menu; no default key.
    SplitWindows,
    /// Combine the workspace windows into the one this runs in (ADR 0115): `[ui] window_mode`
    /// becomes `single`. No default key.
    CombineWindows,
    /// Git only: wrap long diff lines or cut them at the edge (the Wrap button).
    GitToggleWrap,
    /// Tree only: open the tree's cursor file in a kept tab (Enter opens a transient one).
    OpenKept,
    /// Pull request only: next hunk, then the next file that is not viewed.
    PrNextHunk,
    /// Pull request only: previous hunk, then the previous file that is not viewed.
    PrPreviousHunk,
    /// Pull request only: mark the file as viewed and go on to the next one.
    PrToggleViewed,
    /// Pull request only: Unified or Split.
    PrToggleDiffMode,
    /// Pull request only: wrap long diff lines or cut them at the edge.
    PrToggleWrap,
    /// `]` / `[`: the next or previous open review thread.
    PrNextThread,
    PrPreviousThread,
    /// Pull request only: the field of a comment on the picked lines.
    PrComment,
    /// Pull request only: the dialog that submits the review.
    PrSubmit,
    /// Pull request only: the dialog that merges it.
    PrMerge,
    /// Pull request only: a worktree at its head, or that worktree.
    PrCheckout,
    /// Pull request only: removes the worktree of its checkout.
    PrRemoveWorktree,
    /// Pull request only: the reply field of the thread at the cursor.
    PrReply,
    /// Pull request only: resolves the thread at the cursor.
    PrResolve,
    /// Pull request only: reopens the thread at the cursor.
    PrReopen,
    /// Pull request only: "Add to review" of the draft comment being written.
    PrDraftAdd,
    /// Pull request only: "Send now" of that draft comment.
    PrDraftSend,
    /// Pull request only: opens the draft comment written last.
    PrDraftContinue,
    PrOpenBrowser,
    PrDraftDiscard,
    PrUnlock,
    PrRefresh,
    PrSinceReview,
    /// The Overview of a pull request pane.
    PrOverview,
    /// Its Files.
    PrFiles,
    /// Its Commits.
    PrCommits,
    /// "Show diff" of a viewed file.
    PrShowDiff,
    /// "Show all changes".
    PrShowAllChanges,
    /// "Place on a line" of a draft that new commits moved.
    PrDraftPlace,
    /// Folds the resolved thread, or opens it.
    PrFoldThread,
}

/// Key context of a focused terminal pane (`key_context` on its root element).
pub const TERMINAL_CONTEXT: &str = "Terminal";

/// Key context of the window while a board is shown (so Ctrl+Enter still reaches agents).
pub const BOARD_CONTEXT: &str = "Board";

/// Key context of the window while a Docs view is shown.
pub const DOCS_CONTEXT: &str = "Docs";

/// Key context of a file pane (its editor).
pub const EDITOR_CONTEXT: &str = "Editor";

/// Key context of a media view (an image or SVG pane, or the floating preview, ADR 0122).
pub const MEDIA_CONTEXT: &str = "Media";

/// Key context of a browser pane (ADR 0111).
pub const BROWSER_CONTEXT: &str = "Browser";

/// Key context of a database pane (ADR 0123): its commands act only while it has the keyboard.
pub const DB_CONTEXT: &str = "Database";
/// Key context of a focused Meeting pane.
pub const MEETING_CONTEXT: &str = "Meeting";
/// Key context of a focused Tools pane.
pub const TOOLS_CONTEXT: &str = "Tools";

/// Key context of the file tree in the right panel while it has the keyboard.
pub const FILE_TREE_CONTEXT: &str = "FileTree";

/// Key context of the Git list (right panel) while it has focus, or of the diff card while
/// the list is hidden (so its single-key shortcuts never reach a text field).
pub const GIT_CONTEXT: &str = "Git";

/// Key context of a focused pull request pane: its single keys act on the Files section.
/// The bindings are off while a text field of the pane ([`PR_FIELD_CONTEXT`]) has the keyboard:
/// its letters and brackets are typed.
pub const PR_CONTEXT: &str = "PullRequest && !PrField";
/// `key_context` of the pull request pane.
pub const PR_PANE_CONTEXT: &str = "PullRequest";
/// `key_context` of every text field inside a pull request pane.
pub const PR_FIELD_CONTEXT: &str = "PrField";

/// Comment commands work in the Docs view and with the Git keyboard (diff comments).
pub const COMMENTS_CONTEXT: &str = "Docs || Git";

/// Key context of an open popover menu (`Shell::menu_focus`).
pub const MENU_CONTEXT: &str = "Menu";

/// Find: in a terminal's scrollback, a file pane, and the Docs list filter.
pub const FIND_CONTEXT: &str = "Terminal || Editor || Docs";

/// Closing a file pane: its editor or its media view.
pub const FILE_PANE_CONTEXT: &str = "Editor || Media";

/// The GPUI action every binding dispatches. A terminal pane handles [`Command::Paste`] and
/// propagates the rest to the window shell.
#[derive(Debug, Clone, PartialEq, gpui::Action)]
#[action(namespace = mkrew, no_json)]
pub struct Run(pub Command);

impl Command {
    /// Every command, in the order bindings are listed.
    pub fn all() -> Vec<Command> {
        let mut all = vec![Command::AddWorkspace];
        all.extend((1..=9).map(Command::Workspace));
        all.extend([
            Command::NextWorkspace,
            Command::PreviousWorkspace,
            Command::NewShellTab,
            Command::NewAgentTab,
            Command::NewNote,
            Command::NextTab,
            Command::PreviousTab,
        ]);
        all.extend((1..=9).map(Command::Tab));
        all.extend([
            Command::RenameTab,
            Command::CloseTab,
            Command::SplitRight,
            Command::SplitDown,
            Command::SplitAgent,
            Command::SplitShell,
            Command::SplitBrowser,
            Command::BrowserAddress,
            Command::BrowserBack,
            Command::BrowserForward,
            Command::BrowserReload,
            Command::BrowserOpenExternal,
            Command::Layout(Preset::Columns2),
            Command::Layout(Preset::Rows2),
            Command::Layout(Preset::Columns3),
            Command::Layout(Preset::MainAndStack),
            Command::Layout(Preset::Grid),
            Command::EqualizePanes,
            Command::Focus(Direction::Left),
            Command::Focus(Direction::Right),
            Command::Focus(Direction::Up),
            Command::Focus(Direction::Down),
            Command::Resize(Direction::Left),
            Command::Resize(Direction::Right),
            Command::Resize(Direction::Up),
            Command::Resize(Direction::Down),
            Command::ZoomPane,
            Command::ClosePane,
            Command::RenamePane,
            Command::Copy,
            Command::Paste,
            Command::PageUp,
            Command::PageDown,
            Command::Find,
            Command::OpenInZed,
            Command::NextInbox,
            Command::PreviousInbox,
            Command::Peek,
            Command::OpenComposer,
            Command::ToggleChat,
            Command::SendSelection,
            Command::CopyMode,
            Command::LinkHints,
            Command::ShowBoard,
            Command::ShowTerminals,
            Command::ShowDocs,
            Command::ToggleDocSource,
            Command::AddComment,
            Command::SendComments,
            Command::PickDown,
            Command::PickUp,
            Command::ShowFileTree,
            Command::ToggleIgnored,
            Command::SaveFile,
            Command::FindInFile,
            Command::ReplaceInFile,
            Command::CloseFileTab,
            Command::ToggleFilePreview,
            Command::ToggleFileSplit,
            Command::MediaZoomIn,
            Command::MediaZoomOut,
            Command::MediaFitToggle,
            Command::MediaCopy,
            Command::MediaOpenAsPane,
            Command::ShowGitPanel,
            Command::ShowSchedules,
            Command::ShowSecurity,
            Command::ShowPullRequests,
            Command::ConnectForge,
            Command::ShowDiff,
            Command::GitToggleMode,
            Command::GitToggleHistory,
            Command::GitNextHunk,
            Command::GitPreviousHunk,
            Command::GitStage,
            Command::GitUnstage,
            Command::GitFocusCommit,
            Command::GitToggleDiffMode,
            Command::GitToggleViewed,
            Command::GitStageAll,
            Command::GitUnstageAll,
            Command::GitDiscard,
            Command::GitFetch,
            Command::GitPush,
            Command::QuickOpen,
            Command::SearchInFiles,
            Command::NewTask,
            Command::RunTask,
            Command::RunStart,
            Command::RunRestart,
            Command::RunStop,
            Command::CommandPalette,
            Command::OpenSettings,
            Command::ToggleTheme,
            Command::SelectTheme,
            Command::ToggleFullScreen,
            Command::ToggleSidebar,
            Command::ToggleCompactSidebar,
            Command::ToggleInspector,
            Command::VoiceInput,
            Command::AskAi,
            Command::ContextMenu,
            Command::FocusSidebar,
            Command::ApproveCard,
            Command::NextComment,
            Command::PreviousComment,
            Command::ReplyComment,
            Command::ResolveComment,
            Command::MoveTabLeft,
            Command::MoveTabRight,
            Command::MoveTabToNewWindow,
            Command::TogglePanelSide,
            Command::SplitWindows,
            Command::CombineWindows,
            Command::GitToggleWrap,
            Command::PrNextHunk,
            Command::PrPreviousHunk,
            Command::PrToggleViewed,
            Command::PrToggleDiffMode,
            Command::PrToggleWrap,
            Command::PrNextThread,
            Command::PrPreviousThread,
            Command::PrComment,
            Command::PrSubmit,
            Command::PrMerge,
            Command::PrCheckout,
            Command::PrRemoveWorktree,
            Command::PrReply,
            Command::PrResolve,
            Command::PrReopen,
            Command::PrDraftAdd,
            Command::PrDraftSend,
            Command::PrDraftContinue,
            Command::PrOpenBrowser,
            Command::PrDraftDiscard,
            Command::PrUnlock,
            Command::PrRefresh,
            Command::PrSinceReview,
            Command::PrOverview,
            Command::PrFiles,
            Command::PrCommits,
            Command::PrShowDiff,
            Command::PrShowAllChanges,
            Command::PrDraftPlace,
            Command::PrFoldThread,
            Command::OpenKept,
            Command::DbNewConnection,
            Command::DbWrite,
            Command::DbRevert,
            Command::DbExecute,
            Command::DbExecuteLine,
            Command::DbStop,
            Command::DbFilter,
            Command::DbRefresh,
            Command::DbShowBrowse,
            Command::DbShowExecute,
            Command::MeetingOpen,
            Command::MeetingToggle,
            Command::MeetingStamp,
            Command::MeetingKeywords,
            Command::MeetingFloat,
            Command::ReviewOpen,
            Command::ReviewScan,
            Command::ReviewAssess,
            Command::ReviewApply,
            Command::ReviewCopy,
            Command::ReviewApplied,
            Command::ReviewDismiss,
            Command::ReviewDeleteAnswer,
            Command::ReviewProjects,
            Command::ReviewClear,
            Command::E2eOpen,
            Command::E2eSmoke,
            Command::E2eRerunFailed,
            Command::E2eStop,
            Command::ToolsOpen,
            Command::ToolsCopy,
            Command::SecurityScan,
            Command::SecurityStop,
            Command::SecurityFix,
        ]);
        all.extend(CardKey::ALL.map(Command::Card));
        all
    }

    /// Name in `keymap.toml`.
    pub fn name(self) -> String {
        match self {
            Command::AddWorkspace => "add_workspace".into(),
            Command::Workspace(n) => format!("workspace_{n}"),
            Command::NextWorkspace => "next_workspace".into(),
            Command::PreviousWorkspace => "previous_workspace".into(),
            Command::NewShellTab => "new_shell_tab".into(),
            Command::NewAgentTab => "new_agent_tab".into(),
            Command::NewNote => "new_note".into(),
            Command::NextTab => "next_tab".into(),
            Command::PreviousTab => "previous_tab".into(),
            Command::Tab(n) => format!("tab_{n}"),
            Command::RenameTab => "rename_tab".into(),
            Command::CloseTab => "close_tab".into(),
            Command::SplitRight => "split_right".into(),
            Command::SplitDown => "split_down".into(),
            Command::SplitAgent => "split_agent".into(),
            Command::SplitShell => "split_shell".into(),
            Command::SplitBrowser => "split_browser".into(),
            Command::BrowserAddress => "browser_address".into(),
            Command::BrowserBack => "browser_back".into(),
            Command::BrowserForward => "browser_forward".into(),
            Command::BrowserReload => "browser_reload".into(),
            Command::BrowserOpenExternal => "browser_open_external".into(),
            Command::DbNewConnection => "db_new_connection".into(),
            Command::DbWrite => "db_write".into(),
            Command::DbRevert => "db_revert".into(),
            Command::DbExecute => "db_execute".into(),
            Command::DbExecuteLine => "db_execute_line".into(),
            Command::DbStop => "db_stop".into(),
            Command::DbFilter => "db_filter".into(),
            Command::DbRefresh => "db_refresh".into(),
            Command::DbShowBrowse => "db_show_browse".into(),
            Command::DbShowExecute => "db_show_execute".into(),
            Command::MeetingOpen => "meeting_open".into(),
            Command::MeetingToggle => "meeting_toggle".into(),
            Command::MeetingStamp => "meeting_stamp".into(),
            Command::MeetingKeywords => "meeting_keywords".into(),
            Command::MeetingFloat => "meeting_float".into(),
            Command::ReviewOpen => "review_open".into(),
            Command::ReviewScan => "review_scan".into(),
            Command::ReviewAssess => "review_assess".into(),
            Command::ReviewApply => "review_apply".into(),
            Command::ReviewCopy => "review_copy".into(),
            Command::ReviewApplied => "review_applied".into(),
            Command::ReviewDismiss => "review_dismiss".into(),
            Command::ReviewDeleteAnswer => "review_delete_answer".into(),
            Command::ReviewProjects => "review_projects".into(),
            Command::ReviewClear => "review_clear".into(),
            Command::E2eOpen => "e2e_open".into(),
            Command::E2eSmoke => "e2e_smoke".into(),
            Command::E2eRerunFailed => "e2e_rerun_failed".into(),
            Command::E2eStop => "e2e_stop".into(),
            Command::ToolsOpen => "tools_open".into(),
            Command::ToolsCopy => "tools_copy".into(),
            Command::SecurityScan => "security_scan".into(),
            Command::SecurityStop => "security_stop".into(),
            Command::SecurityFix => "security_fix".into(),
            Command::Layout(preset) => format!("layout_{}", preset.name()),
            Command::EqualizePanes => "equalize_panes".into(),
            Command::Focus(Direction::Left) => "focus_left".into(),
            Command::Focus(Direction::Right) => "focus_right".into(),
            Command::Focus(Direction::Up) => "focus_up".into(),
            Command::Focus(Direction::Down) => "focus_down".into(),
            Command::Resize(Direction::Left) => "resize_left".into(),
            Command::Resize(Direction::Right) => "resize_right".into(),
            Command::Resize(Direction::Up) => "resize_up".into(),
            Command::Resize(Direction::Down) => "resize_down".into(),
            Command::ZoomPane => "zoom_pane".into(),
            Command::ClosePane => "close_pane".into(),
            Command::RenamePane => "rename_pane".into(),
            Command::Copy => "copy".into(),
            Command::Paste => "paste".into(),
            Command::PageUp => "page_up".into(),
            Command::PageDown => "page_down".into(),
            Command::Find => "find".into(),
            Command::OpenInZed => "open_in_zed".into(),
            Command::NextInbox => "next_inbox".into(),
            Command::PreviousInbox => "previous_inbox".into(),
            Command::Peek => "peek".into(),
            Command::OpenComposer => "open_composer".into(),
            Command::ToggleChat => "toggle_chat".into(),
            Command::SendSelection => "send_selection".into(),
            Command::CopyMode => "copy_mode".into(),
            Command::LinkHints => "link_hints".into(),
            Command::ShowBoard => "show_board".into(),
            Command::ShowTerminals => "show_terminals".into(),
            Command::ShowDocs => "show_docs".into(),
            Command::ToggleDocSource => "toggle_doc_source".into(),
            Command::AddComment => "add_comment".into(),
            Command::SendComments => "send_comments".into(),
            Command::PickDown => "pick_down".into(),
            Command::PickUp => "pick_up".into(),
            Command::ShowFileTree => "show_file_tree".into(),
            Command::ToggleIgnored => "toggle_ignored".into(),
            Command::SaveFile => "save_file".into(),
            Command::FindInFile => "find_in_file".into(),
            Command::ReplaceInFile => "replace_in_file".into(),
            Command::CloseFileTab => "close_file_tab".into(),
            Command::ToggleFilePreview => "toggle_file_preview".into(),
            Command::ToggleFileSplit => "toggle_file_split".into(),
            Command::MediaZoomIn => "media_zoom_in".into(),
            Command::MediaZoomOut => "media_zoom_out".into(),
            Command::MediaFitToggle => "media_fit_toggle".into(),
            Command::MediaCopy => "media_copy".into(),
            Command::MediaOpenAsPane => "media_open_as_pane".into(),
            Command::ShowGitPanel => "show_git_panel".into(),
            Command::ShowSchedules => "show_schedules".into(),
            Command::ShowSecurity => "show_security".into(),
            Command::ShowPullRequests => "show_pull_requests".into(),
            Command::ConnectForge => "connect_forge".into(),
            Command::ShowDiff => "show_diff".into(),
            Command::GitToggleMode => "git_toggle_mode".into(),
            Command::GitToggleHistory => "git_toggle_history".into(),
            Command::GitNextHunk => "git_next_hunk".into(),
            Command::GitPreviousHunk => "git_previous_hunk".into(),
            Command::GitStage => "git_stage".into(),
            Command::GitUnstage => "git_unstage".into(),
            Command::GitFocusCommit => "git_focus_commit".into(),
            Command::GitToggleDiffMode => "git_toggle_diff_mode".into(),
            Command::GitToggleViewed => "git_toggle_viewed".into(),
            Command::GitStageAll => "git_stage_all".into(),
            Command::GitUnstageAll => "git_unstage_all".into(),
            Command::GitDiscard => "git_discard".into(),
            Command::GitFetch => "git_fetch".into(),
            Command::GitPush => "git_push".into(),
            Command::QuickOpen => "quick_open".into(),
            Command::SearchInFiles => "search_in_files".into(),
            Command::NewTask => "new_task".into(),
            Command::RunTask => "run_task".into(),
            Command::Card(key) => format!("card_{}", key.name()),
            Command::RunStart => "run_start".into(),
            Command::RunRestart => "run_restart".into(),
            Command::RunStop => "run_stop".into(),
            Command::CommandPalette => "command_palette".into(),
            Command::OpenSettings => "open_settings".into(),
            Command::ToggleTheme => "toggle_theme".into(),
            Command::SelectTheme => "select_theme".into(),
            Command::ToggleFullScreen => "toggle_full_screen".into(),
            Command::ToggleSidebar => "toggle_sidebar".into(),
            Command::ToggleCompactSidebar => "toggle_compact_sidebar".into(),
            Command::ToggleInspector => "toggle_inspector".into(),
            Command::VoiceInput => "voice_input".into(),
            Command::AskAi => "ask_ai".into(),
            Command::ContextMenu => "context_menu".into(),
            Command::FocusSidebar => "focus_sidebar".into(),
            Command::ApproveCard => "approve_card".into(),
            Command::NextComment => "next_comment".into(),
            Command::PreviousComment => "previous_comment".into(),
            Command::ReplyComment => "reply_comment".into(),
            Command::ResolveComment => "resolve_comment".into(),
            Command::MoveTabLeft => "move_tab_left".into(),
            Command::MoveTabRight => "move_tab_right".into(),
            Command::MoveTabToNewWindow => "move_tab_to_new_window".into(),
            Command::TogglePanelSide => "toggle_panel_side".into(),
            Command::SplitWindows => "split_windows".into(),
            Command::CombineWindows => "combine_windows".into(),
            Command::GitToggleWrap => "git_toggle_wrap".into(),
            Command::PrNextHunk => "pr_next_hunk".into(),
            Command::PrPreviousHunk => "pr_previous_hunk".into(),
            Command::PrToggleViewed => "pr_toggle_viewed".into(),
            Command::PrToggleDiffMode => "pr_toggle_diff_mode".into(),
            Command::PrToggleWrap => "pr_toggle_wrap".into(),
            Command::PrNextThread => "pr_next_thread".into(),
            Command::PrComment => "pr_comment".into(),
            Command::PrSubmit => "pr_submit".into(),
            Command::PrMerge => "pr_merge".into(),
            Command::PrCheckout => "pr_checkout".into(),
            Command::PrRemoveWorktree => "pr_remove_worktree".into(),
            Command::PrReply => "pr_reply".into(),
            Command::PrResolve => "pr_resolve".into(),
            Command::PrReopen => "pr_reopen".into(),
            Command::PrDraftAdd => "pr_draft_add".into(),
            Command::PrDraftSend => "pr_draft_send".into(),
            Command::PrDraftContinue => "pr_draft_continue".into(),
            Command::PrOpenBrowser => "pr_open_browser".into(),
            Command::PrDraftDiscard => "pr_draft_discard".into(),
            Command::PrUnlock => "pr_unlock".into(),
            Command::PrRefresh => "pr_refresh".into(),
            Command::PrSinceReview => "pr_since_review".into(),
            Command::PrOverview => "pr_overview".into(),
            Command::PrFiles => "pr_files".into(),
            Command::PrCommits => "pr_commits".into(),
            Command::PrShowDiff => "pr_show_diff".into(),
            Command::PrShowAllChanges => "pr_show_all_changes".into(),
            Command::PrDraftPlace => "pr_draft_place".into(),
            Command::PrFoldThread => "pr_thread_fold".into(),
            Command::PrPreviousThread => "pr_previous_thread".into(),
            Command::OpenKept => "open_kept".into(),
        }
    }

    pub fn from_name(name: &str) -> Option<Command> {
        Command::all()
            .into_iter()
            .find(|command| command.name() == name)
    }

    /// SPEC §13 default for this OS, in GPUI keystroke syntax.
    pub fn default_keys(self) -> String {
        self.default_keys_for(Os::CURRENT)
    }

    /// SPEC §13 default on `os`: the macOS table where it differs, else the PC key.
    pub fn default_keys_for(self, os: Os) -> String {
        match os {
            Os::Mac => self.mac_keys().unwrap_or_else(|| self.pc_keys()),
            Os::Windows | Os::Linux => self.pc_keys(),
        }
    }

    /// The macOS defaults where they differ from [`Command::pc_keys`] (SPEC §13 "macOS
    /// defaults", ADR 0098): Cmd for Ctrl; never Option + a character key (it types characters),
    /// Shift + a digit or symbol (macOS reports the shifted char, so the binding never
    /// matches), an F-key or PgUp / PgDn (Fn on a MacBook). `None` = the PC key.
    fn mac_keys(self) -> Option<String> {
        let keys = match self {
            Command::AddWorkspace => "cmd-shift-k",
            Command::Workspace(n) => return Some(format!("cmd-{n}")),
            Command::NewShellTab => "cmd-t",
            Command::NewAgentTab => "cmd-shift-a",
            Command::NewNote => "cmd-alt-n",
            Command::RenameTab => "cmd-shift-r",
            Command::CloseTab => "cmd-shift-w",
            Command::SplitRight => "cmd-d",
            Command::SplitDown => "cmd-shift-d",
            Command::SplitAgent => "cmd-alt-a",
            Command::SplitShell => "cmd-alt-s",
            Command::SplitBrowser => "cmd-alt-b",
            Command::BrowserAddress => "cmd-l",
            Command::DbWrite => "cmd-s",
            Command::DbExecute => "cmd-enter",
            Command::PrSubmit => "cmd-enter",
            Command::DbExecuteLine => "cmd-alt-enter",
            Command::DbFilter => "cmd-f",
            Command::MeetingStamp => "cmd-;",
            Command::ToolsCopy => "cmd-shift-c",
            Command::Layout(preset) => match preset {
                Preset::Columns2 => "cmd-alt-1",
                Preset::Rows2 => "cmd-alt-2",
                Preset::Columns3 => "cmd-alt-3",
                Preset::MainAndStack => "cmd-alt-4",
                Preset::Grid => "cmd-alt-5",
            },
            Command::EqualizePanes => "cmd-alt-0",
            Command::Focus(Direction::Left) => "cmd-alt-left",
            Command::Focus(Direction::Right) => "cmd-alt-right",
            Command::Focus(Direction::Up) => "cmd-alt-up",
            Command::Focus(Direction::Down) => "cmd-alt-down",
            Command::Resize(Direction::Left) => "cmd-alt-shift-left",
            Command::Resize(Direction::Right) => "cmd-alt-shift-right",
            Command::Resize(Direction::Up) => "cmd-alt-shift-up",
            Command::Resize(Direction::Down) => "cmd-alt-shift-down",
            Command::ZoomPane => "cmd-shift-m",
            Command::ClosePane => "cmd-shift-x",
            Command::RenamePane => "cmd-alt-r",
            Command::Copy => "cmd-c",
            Command::Paste => "cmd-v",
            Command::PageUp => "cmd-up",
            Command::PageDown => "cmd-down",
            Command::Find => "cmd-f",
            Command::OpenInZed => "cmd-alt-e",
            Command::NextInbox => "cmd-j",
            Command::Peek => "cmd-shift-space",
            Command::OpenComposer => "cmd-shift-enter",
            Command::ToggleChat => "cmd-shift-t",
            Command::SendSelection => "cmd-shift-l",
            Command::CopyMode => "cmd-alt-c",
            Command::LinkHints => "cmd-alt-o",
            Command::ShowTerminals => "ctrl-cmd-1",
            Command::ShowBoard => "ctrl-cmd-2",
            Command::ShowFileTree => "ctrl-cmd-3",
            Command::ShowGitPanel => "ctrl-cmd-4",
            Command::ShowSchedules => "ctrl-cmd-6",
            Command::ShowSecurity => "ctrl-cmd-8",
            Command::ShowPullRequests => "ctrl-cmd-9",
            Command::ShowDocs => "ctrl-cmd-5",
            Command::ShowDiff => "ctrl-cmd-7",
            Command::ToggleDocSource => "cmd-shift-e",
            Command::SendComments => "cmd-shift-s",
            Command::ToggleIgnored => "cmd-shift-h",
            Command::SaveFile => "cmd-s",
            Command::FindInFile => "cmd-alt-shift-f",
            Command::ReplaceInFile => "cmd-alt-f",
            Command::CloseFileTab => "cmd-w",
            Command::ToggleFilePreview => "cmd-shift-v",
            Command::MediaZoomIn => "cmd-=",
            Command::MediaZoomOut => "cmd--",
            Command::MediaFitToggle => "0",
            Command::MediaCopy => "cmd-c",
            Command::MediaOpenAsPane => "shift-enter",
            Command::QuickOpen => "cmd-p",
            Command::SearchInFiles => "cmd-shift-f",
            Command::NewTask => "cmd-n",
            Command::RunTask => "cmd-enter",
            Command::RunStart => "cmd-r",
            Command::RunRestart => "ctrl-cmd-r",
            Command::RunStop => "cmd-.",
            Command::CommandPalette => "cmd-shift-p",
            Command::OpenSettings => "cmd-,",
            Command::ToggleTheme => "cmd-shift-j",
            Command::ToggleFullScreen => "ctrl-cmd-f",
            Command::ToggleSidebar => "cmd-b",
            Command::ToggleInspector => "cmd-shift-y",
            Command::VoiceInput => "ctrl-cmd-v",
            Command::AskAi => "cmd-shift-g",
            Command::ContextMenu => "ctrl-cmd-m",
            Command::FocusSidebar => "cmd-k",
            Command::NextComment => "cmd-]",
            Command::PreviousComment => "cmd-[",
            Command::MoveTabLeft => "ctrl-cmd-left",
            Command::MoveTabRight => "ctrl-cmd-right",
            Command::MoveTabToNewWindow => "cmd-shift-n",
            _ => return None,
        };
        Some(keys.into())
    }

    /// The Windows / Linux default.
    fn pc_keys(self) -> String {
        match self {
            Command::AddWorkspace => "ctrl-shift-k".into(),
            Command::Workspace(n) => format!("alt-{n}"),
            Command::NextWorkspace => "ctrl-alt-down".into(),
            Command::PreviousWorkspace => "ctrl-alt-up".into(),
            Command::NewShellTab => "ctrl-shift-t".into(),
            Command::NewAgentTab => "ctrl-shift-a".into(),
            Command::NewNote => "ctrl-alt-n".into(),
            Command::NextTab => "ctrl-tab".into(),
            Command::PreviousTab => "ctrl-shift-tab".into(),
            Command::Tab(n) => format!("ctrl-alt-{n}"),
            Command::RenameTab => "ctrl-shift-r".into(),
            Command::CloseTab => "ctrl-shift-w".into(),
            Command::SplitRight => "alt-shift-=".into(),
            Command::SplitDown => "alt-shift--".into(),
            Command::SplitAgent => "alt-shift-a".into(),
            Command::SplitShell => "alt-shift-s".into(),
            Command::SplitBrowser => "alt-shift-b".into(),
            Command::BrowserAddress => "ctrl-l".into(),
            Command::DbWrite => "ctrl-s".into(),
            Command::DbExecute => "ctrl-enter".into(),
            Command::DbExecuteLine => "ctrl-alt-enter".into(),
            Command::DbFilter => "ctrl-f".into(),
            Command::MeetingStamp => "ctrl-;".into(),
            Command::ToolsCopy => "ctrl-shift-c".into(),
            // Palette only: an empty default binds nothing.
            Command::BrowserBack
            | Command::BrowserForward
            | Command::BrowserReload
            | Command::BrowserOpenExternal
            | Command::DbNewConnection
            | Command::DbRevert
            | Command::DbStop
            | Command::DbRefresh
            | Command::DbShowBrowse
            | Command::DbShowExecute
            | Command::MeetingOpen
            | Command::MeetingToggle
            | Command::MeetingKeywords
            | Command::MeetingFloat
            | Command::ReviewOpen
            | Command::ReviewScan
            | Command::ReviewAssess
            | Command::ReviewApply
            | Command::ReviewCopy
            | Command::ReviewApplied
            | Command::ReviewDismiss
            | Command::ReviewDeleteAnswer
            | Command::ReviewProjects
            | Command::ReviewClear
            | Command::E2eOpen
            | Command::E2eSmoke
            | Command::E2eRerunFailed
            | Command::E2eStop
            | Command::ToolsOpen
            | Command::SecurityScan
            | Command::SecurityStop
            | Command::ConnectForge
            | Command::SecurityFix
            | Command::TogglePanelSide
            | Command::SplitWindows
            | Command::CombineWindows => String::new(),
            Command::Layout(preset) => match preset {
                Preset::Columns2 => "alt-shift-1",
                Preset::Rows2 => "alt-shift-2",
                Preset::Columns3 => "alt-shift-3",
                Preset::MainAndStack => "alt-shift-4",
                Preset::Grid => "alt-shift-5",
            }
            .into(),
            Command::EqualizePanes => "alt-shift-0".into(),
            Command::Focus(Direction::Left) => "alt-left".into(),
            Command::Focus(Direction::Right) => "alt-right".into(),
            Command::Focus(Direction::Up) => "alt-up".into(),
            Command::Focus(Direction::Down) => "alt-down".into(),
            Command::Resize(Direction::Left) => "alt-shift-left".into(),
            Command::Resize(Direction::Right) => "alt-shift-right".into(),
            Command::Resize(Direction::Up) => "alt-shift-up".into(),
            Command::Resize(Direction::Down) => "alt-shift-down".into(),
            Command::ZoomPane => "ctrl-shift-m".into(),
            Command::ClosePane => "ctrl-shift-x".into(),
            Command::RenamePane => "f2".into(),
            Command::Copy => "ctrl-shift-c".into(),
            Command::Paste => "ctrl-shift-v".into(),
            Command::PageUp => "shift-pageup".into(),
            Command::PageDown => "shift-pagedown".into(),
            Command::Find => "ctrl-shift-f".into(),
            Command::OpenInZed => "ctrl-shift-z".into(),
            Command::NextInbox => "ctrl-shift-i".into(),
            Command::PreviousInbox => "ctrl-alt-i".into(),
            Command::Peek => "ctrl-shift-space".into(),
            Command::OpenComposer => "ctrl-shift-enter".into(),
            Command::ToggleChat => "ctrl-alt-t".into(),
            Command::SendSelection => "ctrl-shift-l".into(),
            Command::CopyMode => "alt-shift-c".into(),
            Command::LinkHints => "alt-shift-o".into(),
            Command::ShowBoard => "ctrl-shift-2".into(),
            Command::ShowTerminals => "ctrl-shift-1".into(),
            Command::ShowDocs => "ctrl-shift-5".into(),
            Command::ToggleDocSource => "ctrl-shift-e".into(),
            Command::AddComment => "ctrl-alt-m".into(),
            Command::SendComments => "ctrl-shift-s".into(),
            Command::PickDown => "shift-down".into(),
            Command::PickUp => "shift-up".into(),
            Command::ShowFileTree => "ctrl-shift-3".into(),
            Command::ToggleIgnored => "ctrl-shift-h".into(),
            Command::SaveFile => "ctrl-s".into(),
            Command::FindInFile => "ctrl-f".into(),
            Command::ReplaceInFile => "ctrl-h".into(),
            Command::CloseFileTab => "ctrl-w".into(),
            Command::MediaZoomIn => "ctrl-=".into(),
            Command::MediaZoomOut => "ctrl--".into(),
            Command::MediaFitToggle => "0".into(),
            Command::MediaCopy => "ctrl-c".into(),
            Command::MediaOpenAsPane => "shift-enter".into(),
            // Shares Ctrl+Shift+V with the terminal's Paste: no terminal has focus in a file pane.
            Command::ToggleFilePreview => "ctrl-shift-v".into(),
            Command::ToggleFileSplit => "ctrl-alt-v".into(),
            Command::ShowGitPanel => "ctrl-shift-4".into(),
            Command::ShowSchedules => "ctrl-shift-6".into(),
            Command::ShowSecurity => "ctrl-shift-8".into(),
            Command::ShowPullRequests => "ctrl-shift-9".into(),
            Command::ShowDiff => "ctrl-shift-7".into(),
            Command::GitToggleMode => "b".into(),
            Command::GitToggleHistory => "h".into(),
            Command::GitNextHunk => "n".into(),
            Command::GitPreviousHunk => "p".into(),
            Command::GitStage => "s".into(),
            Command::GitUnstage => "u".into(),
            Command::GitFocusCommit => "c".into(),
            Command::GitToggleDiffMode => "d".into(),
            Command::GitToggleViewed => "v".into(),
            Command::GitStageAll => "shift-s".into(),
            Command::GitUnstageAll => "shift-u".into(),
            Command::GitDiscard => "x".into(),
            Command::GitFetch => "f".into(),
            Command::GitPush => "shift-p".into(),
            Command::QuickOpen => "ctrl-shift-o".into(),
            Command::SearchInFiles => "ctrl-alt-shift-f".into(),
            Command::NewTask => "ctrl-shift-n".into(),
            Command::RunTask => "ctrl-enter".into(),
            Command::Card(key) => match key {
                CardKey::Up => "up",
                CardKey::Down => "down",
                CardKey::Left => "left",
                CardKey::Right => "right",
                CardKey::MoveLeft => "shift-left",
                CardKey::MoveRight => "shift-right",
                CardKey::Open => "enter",
                CardKey::Edit => "e",
            }
            .into(),
            // Not F5 / Shift+F5 alone: terminal programs use those.
            Command::RunStart => "ctrl-f5".into(),
            Command::RunRestart => "ctrl-shift-f5".into(),
            Command::RunStop => "ctrl-alt-f5".into(),
            Command::CommandPalette => "ctrl-shift-p".into(),
            Command::OpenSettings => "ctrl-,".into(),
            Command::ToggleTheme => "ctrl-shift-j".into(),
            Command::SelectTheme => "ctrl-alt-j".into(),
            Command::ToggleFullScreen => "f11".into(),
            Command::ToggleSidebar => "ctrl-shift-b".into(),
            Command::ToggleCompactSidebar => "ctrl-alt-b".into(),
            Command::ToggleInspector => "ctrl-shift-y".into(),
            Command::VoiceInput => "ctrl-shift-d".into(),
            Command::AskAi => "ctrl-shift-g".into(),
            Command::ContextMenu => "shift-f10".into(),
            Command::FocusSidebar => "alt-0".into(),
            Command::ApproveCard => "a".into(),
            Command::NextComment => "f8".into(),
            Command::PreviousComment => "shift-f8".into(),
            Command::ReplyComment => "ctrl-alt-r".into(),
            Command::ResolveComment => "ctrl-alt-enter".into(),
            Command::MoveTabLeft => "ctrl-shift-pageup".into(),
            Command::MoveTabRight => "ctrl-shift-pagedown".into(),
            Command::MoveTabToNewWindow => "shift-f4".into(),
            Command::GitToggleWrap => "w".into(),
            Command::PrNextHunk => "n".into(),
            Command::PrPreviousHunk => "p".into(),
            Command::PrToggleViewed => "v".into(),
            Command::PrToggleDiffMode => "d".into(),
            Command::PrToggleWrap => "w".into(),
            Command::PrNextThread => "]".into(),
            Command::PrComment => "c".into(),
            Command::PrSubmit => "ctrl-enter".into(),
            // Palette only: none is a key to press by accident.
            Command::PrMerge
            | Command::PrCheckout
            | Command::PrRemoveWorktree
            | Command::PrReply
            | Command::PrResolve
            | Command::PrReopen
            | Command::PrDraftAdd
            | Command::PrDraftSend
            | Command::PrDraftContinue
            | Command::PrOpenBrowser
            | Command::PrDraftDiscard
            | Command::PrUnlock
            | Command::PrRefresh
            | Command::PrSinceReview
            | Command::PrOverview
            | Command::PrFiles
            | Command::PrCommits
            | Command::PrShowDiff
            | Command::PrShowAllChanges
            | Command::PrDraftPlace
            | Command::PrFoldThread => String::new(),
            Command::PrPreviousThread => "[".into(),
            Command::OpenKept => "alt-enter".into(),
        }
    }

    /// Key context the binding is limited to; `None` = anywhere in the window.
    pub fn context(self) -> Option<&'static str> {
        match self {
            Command::Copy
            | Command::Paste
            | Command::PageUp
            | Command::PageDown
            | Command::CopyMode
            | Command::LinkHints => Some(TERMINAL_CONTEXT),
            Command::Find => Some(FIND_CONTEXT),
            Command::RunTask | Command::ApproveCard | Command::Card(_) => Some(BOARD_CONTEXT),
            Command::ToggleDocSource => Some(DOCS_CONTEXT),
            Command::AddComment
            | Command::SendComments
            | Command::PickDown
            | Command::PickUp
            | Command::NextComment
            | Command::PreviousComment
            | Command::ReplyComment
            | Command::ResolveComment => Some(COMMENTS_CONTEXT),
            Command::MediaZoomIn
            | Command::MediaZoomOut
            | Command::MediaFitToggle
            | Command::MediaCopy
            | Command::MediaOpenAsPane => Some(MEDIA_CONTEXT),
            Command::ToggleIgnored | Command::OpenKept => Some(FILE_TREE_CONTEXT),
            Command::SaveFile
            | Command::FindInFile
            | Command::ReplaceInFile
            | Command::ToggleFileSplit => Some(EDITOR_CONTEXT),
            Command::CloseFileTab | Command::ToggleFilePreview => Some(FILE_PANE_CONTEXT),
            Command::BrowserAddress
            | Command::BrowserBack
            | Command::BrowserForward
            | Command::BrowserReload
            | Command::BrowserOpenExternal => Some(BROWSER_CONTEXT),
            Command::DbWrite
            | Command::DbRevert
            | Command::DbExecute
            | Command::DbExecuteLine
            | Command::DbStop
            | Command::DbFilter
            | Command::DbRefresh
            | Command::DbShowBrowse
            | Command::DbShowExecute => Some(DB_CONTEXT),
            Command::MeetingStamp => Some(MEETING_CONTEXT),
            Command::ToolsCopy => Some(TOOLS_CONTEXT),
            Command::GitToggleMode
            | Command::GitToggleHistory
            | Command::GitNextHunk
            | Command::GitPreviousHunk
            | Command::GitStage
            | Command::GitUnstage
            | Command::GitToggleDiffMode
            | Command::GitToggleWrap
            | Command::GitToggleViewed
            | Command::GitStageAll
            | Command::GitUnstageAll
            | Command::GitDiscard
            | Command::GitFetch
            | Command::GitPush
            | Command::GitFocusCommit => Some(GIT_CONTEXT),
            Command::PrNextHunk
            | Command::PrPreviousHunk
            | Command::PrToggleViewed
            | Command::PrToggleDiffMode
            | Command::PrToggleWrap
            | Command::PrNextThread
            | Command::PrPreviousThread
            | Command::PrComment
            | Command::PrSubmit
            | Command::PrMerge
            | Command::PrCheckout
            | Command::PrRemoveWorktree
            | Command::PrReply
            | Command::PrResolve
            | Command::PrReopen
            | Command::PrDraftAdd
            | Command::PrDraftSend
            | Command::PrDraftContinue
            | Command::PrOpenBrowser
            | Command::PrDraftDiscard
            | Command::PrUnlock
            | Command::PrRefresh
            | Command::PrSinceReview
            | Command::PrOverview
            | Command::PrFiles
            | Command::PrCommits
            | Command::PrShowDiff
            | Command::PrShowAllChanges
            | Command::PrDraftPlace
            | Command::PrFoldThread => Some(PR_CONTEXT),
            _ => None,
        }
    }

    /// Whether `self` and `other` can both be live at once, so they must not share keys. Only
    /// a terminal and a file or media pane are known apart: no terminal has focus in them.
    fn shares_context(self, other: Command) -> bool {
        // A database pane has the keyboard alone: it is exclusive with every other context,
        // so its Ctrl+S / Ctrl+F / Ctrl+Enter may repeat the editor's and the Board's keys.
        // Two database commands still share it.
        if let (Some(a), Some(b)) = (self.context(), other.context())
            && ((a == DB_CONTEXT) != (b == DB_CONTEXT)
                || (a == MEETING_CONTEXT) != (b == MEETING_CONTEXT)
                || (a == PR_CONTEXT) != (b == PR_CONTEXT)
                || (a == TOOLS_CONTEXT) != (b == TOOLS_CONTEXT))
        {
            return false;
        }
        !matches!(
            (self.context(), other.context()),
            (
                Some(TERMINAL_CONTEXT),
                Some(EDITOR_CONTEXT | FILE_PANE_CONTEXT | MEDIA_CONTEXT)
            ) | (
                Some(EDITOR_CONTEXT | FILE_PANE_CONTEXT | MEDIA_CONTEXT),
                Some(TERMINAL_CONTEXT)
            ) | (
                Some(BROWSER_CONTEXT),
                Some(TERMINAL_CONTEXT | EDITOR_CONTEXT | FILE_PANE_CONTEXT | MEDIA_CONTEXT)
            ) | (
                Some(TERMINAL_CONTEXT | EDITOR_CONTEXT | FILE_PANE_CONTEXT | MEDIA_CONTEXT),
                Some(BROWSER_CONTEXT)
            )
        )
    }
}

/// A fresh `keymap.toml`: every command commented out at its default, in [`Command::all`]
/// order, so uncommenting a line and changing its keys is all it takes.
pub fn template() -> String {
    let settings = keys_label(&Command::OpenSettings.default_keys());
    let palette = keys_label(&Command::CommandPalette.default_keys());
    let mut text = format!(
        "# Mkrew keyboard shortcuts. The Settings dialog ({settings}) writes this file; a hand edit\n\
         # applies after a restart. Uncomment a line and change its keys.\n\
         # Keys use GPUI syntax: modifiers ctrl, alt, shift and cmd (macOS) joined by `-`, e.g. \"ctrl-shift-k\".\n\
         # A keystroke bound twice, an unknown command or an invalid keystroke is listed in the\n\
         # command palette ({palette}) and that entry keeps its default.\n\n"
    );
    // A command without a default key (palette only) has no line to uncomment.
    for command in Command::all()
        .into_iter()
        .filter(|command| !command.default_keys().is_empty())
    {
        text.push_str(&format!(
            "# {} = \"{}\"\n",
            command.name(),
            command.default_keys()
        ));
    }
    text
}

/// Writes `contents` to `path` (creating its folder) unless the file exists; an existing
/// file is never touched.
pub fn ensure_file(path: &Path, contents: &str) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    match std::fs::OpenOptions::new()
        .write(true)
        .create_new(true)
        .open(path)
    {
        Ok(mut file) => {
            let written = std::io::Write::write_all(&mut file, contents.as_bytes());
            if written.is_err() {
                // A half-written file would never be rewritten; the next open tries again.
                drop(file);
                let _ = std::fs::remove_file(path);
            }
            written
        }
        Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => Ok(()),
        Err(error) => Err(error),
    }
}

/// `src` with the line of `name` replaced by `line`: its uncommented line, else its commented
/// template line, else appended. Everything else is kept byte for byte (CRLF too).
fn set_binding(src: &str, name: &str, line: &str) -> String {
    let eol = if src.contains("\r\n") { "\r\n" } else { "\n" };
    let is_entry = |l: &str| {
        l.trim_start()
            .strip_prefix(name)
            .is_some_and(|rest| rest.trim_start().starts_with('='))
    };
    let mut lines: Vec<&str> = src.lines().collect();
    let at = lines.iter().position(|l| is_entry(l)).or_else(|| {
        lines
            .iter()
            .position(|l| l.trim_start().strip_prefix('#').is_some_and(is_entry))
    });
    match at {
        Some(i) => lines[i] = line,
        None => lines.push(line),
    }
    let mut out = lines.join(eol);
    if src.is_empty() || src.ends_with('\n') || at.is_none() {
        out.push_str(eol);
    }
    out
}

/// Saves `command`'s keystroke (`None`: back to its default, the template's commented line)
/// in `path` (the template when missing). Writes nothing when the result has a problem the
/// file did not have already (a duplicate, an invalid keystroke), or the file is not TOML.
/// Returns the new keymap and the problems the file still has.
pub fn write_binding(
    path: &Path,
    command: Command,
    keys: Option<&str>,
) -> Result<(Keymap, Vec<KeymapError>), KeymapError> {
    let read_error = |error: std::io::Error| KeymapError::Read {
        path: path.display().to_string(),
        message: error.to_string(),
    };
    let src = match std::fs::read_to_string(path) {
        Ok(src) => src,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => template(),
        Err(error) => return Err(read_error(error)),
    };
    let (_, before) = Keymap::parse(&src);
    if let Some(syntax) = before.iter().find(|e| matches!(e, KeymapError::Syntax(_))) {
        return Err(syntax.clone());
    }
    let name = command.name();
    let line = match keys {
        Some(keys) => format!("{name} = {}", toml::Value::String(keys.to_owned())),
        None => format!("# {name} = \"{}\"", command.default_keys()),
    };
    let out = set_binding(&src, &name, &line);
    let (keymap, after) = Keymap::parse(&out);
    if let Some(new) = after.iter().find(|e| !before.contains(e)) {
        return Err(new.clone());
    }
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent).map_err(read_error)?;
    }
    std::fs::write(path, out).map_err(read_error)?;
    Ok((keymap, after))
}

/// The command, other than `command`, bound to the same key as `keys` once both are folded by
/// `mapper` the way the platform reports typed keys. On Windows Ctrl+Shift+2 arrives as `ctrl-@`
/// (US layout), so a captured `ctrl-@` clashes with the default `ctrl-shift-2`; the plain
/// [`Keymap::parse`] duplicate check cannot see that, and GPUI would pick one of the two by
/// command order.
pub fn folded_clash(
    keymap: &Keymap,
    command: Command,
    keys: &str,
    mapper: &dyn gpui::PlatformKeyboardMapper,
) -> Option<Command> {
    let fold = |command: Command, keys: &str| {
        let binding =
            gpui::KeyBinding::load(keys, Box::new(Run(command)), None, true, None, mapper).ok()?;
        binding
            .keystrokes()
            .first()
            .map(|keystroke| keystroke.inner().clone())
    };
    let wanted = fold(command, keys)?;
    keymap
        .bindings()
        .iter()
        .filter(|(other, _)| *other != command && command.shares_context(*other))
        .find(|(other, bound)| {
            fold(*other, &bound.unparse()).is_some_and(|folded| same_keys(&folded, &wanted))
        })
        .map(|(other, _)| *other)
}

/// `keys` as this OS's shortcut text ("Ctrl+Shift+K", "⇧⌘K" on macOS); the raw text when it is
/// not a keystroke.
pub fn keys_label(keys: &str) -> String {
    keys_label_for(keys, Os::CURRENT)
}

/// [`keys_label`] as `os` writes it.
pub fn keys_label_for(keys: &str, os: Os) -> String {
    parse_keys(keys).map_or_else(|| keys.to_owned(), |keystroke| label(&keystroke, os))
}

/// The sidebar's one-line summary of `keymap.toml` problems.
pub fn notice(errors: &[KeymapError]) -> Option<String> {
    let settings = keys_label(&Command::OpenSettings.default_keys());
    errors.first().map(|first| match errors.len() {
        1 => format!("{first}; using the default. Fix it in Settings ({settings})."),
        n => format!(
            "{first} (+{} more); using the defaults. Fix them in Settings ({settings}).",
            n - 1
        ),
    })
}

/// A `keymap.toml` problem; the affected entry (or the whole file) uses the defaults.
#[derive(Debug, Clone, PartialEq, Eq, thiserror::Error)]
pub enum KeymapError {
    #[error("cannot read {path}: {message}")]
    Read { path: String, message: String },
    #[error("keymap.toml is not valid TOML: {0}")]
    Syntax(String),
    #[error("unknown command `{0}` in keymap.toml")]
    UnknownCommand(String),
    #[error("`{command}` must be a keystroke string like \"ctrl-shift-k\"")]
    NotAString { command: String },
    #[error("`{command} = \"{keys}\"` is not a valid keystroke")]
    InvalidKeys { command: String, keys: String },
    #[error("`{command} = \"{keys}\"` is already bound to `{other}`")]
    Duplicate {
        command: String,
        keys: String,
        other: String,
    },
}

/// The effective binding of every command.
#[derive(Debug, Clone)]
pub struct Keymap {
    bindings: Vec<(Command, Keystroke)>,
}

impl Keymap {
    /// The SPEC §13 defaults of this OS.
    pub fn defaults() -> Keymap {
        Keymap::defaults_for(Os::CURRENT)
    }

    /// The SPEC §13 defaults of `os`.
    pub fn defaults_for(os: Os) -> Keymap {
        let bindings = Command::all()
            .into_iter()
            .filter_map(|command| {
                let keys = command.default_keys_for(os);
                // No default key: palette only.
                if keys.is_empty() {
                    return None;
                }
                Some((command, Keystroke::parse(&keys).ok()?))
            })
            .collect();
        Keymap { bindings }
    }

    /// Reads `path`; a missing file means the defaults, without error.
    pub fn load(path: &Path) -> (Keymap, Vec<KeymapError>) {
        match std::fs::read_to_string(path) {
            Ok(text) => Keymap::parse(&text),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => {
                (Keymap::defaults(), Vec::new())
            }
            Err(error) => (
                Keymap::defaults(),
                vec![KeymapError::Read {
                    path: path.display().to_string(),
                    message: error.to_string(),
                }],
            ),
        }
    }

    /// This OS's defaults overridden by the entries of a `keymap.toml`.
    pub fn parse(text: &str) -> (Keymap, Vec<KeymapError>) {
        Keymap::parse_for(text, Os::CURRENT)
    }

    /// [`Keymap::parse`] over `os`'s defaults.
    pub fn parse_for(text: &str, os: Os) -> (Keymap, Vec<KeymapError>) {
        let mut keymap = Keymap::defaults_for(os);
        let table = match text.parse::<toml::Table>() {
            Ok(table) => table,
            Err(error) => return (keymap, vec![KeymapError::Syntax(error.message().into())]),
        };
        let mut errors = Vec::new();
        // Applied all at once, so two commands can swap keys.
        let mut overrides: Vec<(Command, String)> = Vec::new();
        for (name, value) in table {
            // The widget bar is gone (ADR 0106): its binding is dropped, not reported.
            if name == "toggle_widget_bar" {
                continue;
            }
            let Some(command) = Command::from_name(&name) else {
                errors.push(KeymapError::UnknownCommand(name));
                continue;
            };
            let Some(keys) = value.as_str() else {
                errors.push(KeymapError::NotAString { command: name });
                continue;
            };
            let Some(keystroke) = parse_keys(keys) else {
                errors.push(KeymapError::InvalidKeys {
                    command: name,
                    keys: keys.into(),
                });
                continue;
            };
            keymap.set(command, keystroke);
            overrides.push((command, keys.into()));
        }
        // A keystroke bound twice: the override falls back to its default. Defaults are
        // unique, so each round reverts one override and the loop ends.
        while let Some((index, other)) = overrides.iter().enumerate().find_map(|(i, (c, _))| {
            let keystroke = keymap.keystroke(*c)?;
            let other = keymap
                .bindings
                .iter()
                .find(|(o, k)| o != c && same_keys(k, keystroke) && c.shares_context(*o))?;
            Some((i, other.0))
        }) {
            let (command, keys) = overrides.remove(index);
            let default = command.default_keys_for(os);
            if default.is_empty() {
                // A palette-only command's clashing override is dropped: it has no default.
                keymap.bindings.retain(|(c, _)| *c != command);
            } else if let Ok(default) = Keystroke::parse(&default) {
                keymap.set(command, default);
            }
            errors.push(KeymapError::Duplicate {
                command: command.name(),
                keys,
                other: other.name(),
            });
        }
        (keymap, errors)
    }

    fn keystroke(&self, command: Command) -> Option<&Keystroke> {
        self.bindings
            .iter()
            .find(|(c, _)| *c == command)
            .map(|(_, k)| k)
    }

    fn set(&mut self, command: Command, keystroke: Keystroke) {
        match self.bindings.iter_mut().find(|(c, _)| *c == command) {
            Some(binding) => binding.1 = keystroke,
            None => self.bindings.push((command, keystroke)),
        }
    }

    /// Every binding, in [`Command::all`] order.
    pub fn bindings(&self) -> &[(Command, Keystroke)] {
        &self.bindings
    }

    /// The command `keystroke` triggers, if any (ignoring the typed character).
    pub fn command_for(&self, keystroke: &Keystroke) -> Option<Command> {
        self.bindings
            .iter()
            .find(|(_, bound)| same_keys(bound, keystroke))
            .map(|(command, _)| *command)
    }

    /// The command a focused page may run by posting `keystroke` (ADR 0111): only global and
    /// browser pane bindings, never the context-bound ones (Git, Board, editor, terminal).
    pub fn forwarded_command(&self, keystroke: &Keystroke) -> Option<Command> {
        self.bindings
            .iter()
            .find(|(command, bound)| {
                matches!(command.context(), None | Some(BROWSER_CONTEXT))
                    && same_keys(bound, keystroke)
            })
            .map(|(command, _)| *command)
    }

    /// Keys an open menu keeps for itself: every context-limited binding on a plain or Shift-only
    /// key (the Board's arrows, Enter and `e`, the Git single keys, later waves' single keys).
    /// Ctrl / Alt / Cmd keys stay bound, so a shortcut still closes the menu and acts.
    pub fn menu_shielded(&self) -> impl Iterator<Item = &Keystroke> {
        self.bindings
            .iter()
            .filter(|(command, keys)| {
                let m = keys.modifiers;
                command.context().is_some() && !(m.control || m.alt || m.platform || m.function)
            })
            .map(|(_, keys)| keys)
    }

    /// GPUI key bindings for [`Keymap::bindings`], folded by `mapper` the way the platform
    /// reports typed keys (on Windows Shift folds into digits and punctuation: Ctrl+Shift+2
    /// arrives as `ctrl-@` on a US layout). Rebuild them when the keyboard layout changes.
    pub fn key_bindings(&self, mapper: &dyn gpui::PlatformKeyboardMapper) -> Vec<gpui::KeyBinding> {
        let mut bindings: Vec<gpui::KeyBinding> = self
            .bindings
            .iter()
            .filter_map(|(command, keystroke)| {
                // Never fails in practice: the keystroke was parsed and is unparsed back, the
                // contexts are plain identifiers, `COMMENTS_CONTEXT`, `PR_CONTEXT` or `FIND_CONTEXT` (all
                // loaded in the tests).
                let context = match command
                    .context()
                    .map(gpui::KeyBindingContextPredicate::parse)
                {
                    None => None,
                    Some(Ok(predicate)) => Some(predicate.into()),
                    Some(Err(error)) => {
                        tracing::warn!("{command:?}: bad key context: {error}");
                        return None;
                    }
                };
                let keys = keystroke.unparse();
                let run = Box::new(Run(*command));
                gpui::KeyBinding::load(&keys, run, context, true, None, mapper)
                    .inspect_err(|error| tracing::warn!("{command:?}: cannot bind {keys}: {error}"))
                    .ok()
            })
            .collect();
        // The deepest context wins, and `NoAction` hides the shallower binding of the same key.
        if let Ok(predicate) = gpui::KeyBindingContextPredicate::parse(MENU_CONTEXT) {
            let menu: std::rc::Rc<gpui::KeyBindingContextPredicate> = predicate.into();
            bindings.extend(self.menu_shielded().filter_map(|keystroke| {
                let keys = keystroke.unparse();
                gpui::KeyBinding::load(
                    &keys,
                    Box::new(gpui::NoAction),
                    Some(menu.clone()),
                    true,
                    None,
                    mapper,
                )
                .ok()
            }));
        }
        bindings
    }

    /// Shortcut text for tooltips and menus, e.g. "Ctrl+Shift+X" ("⇧⌘X" on macOS); empty if unbound.
    pub fn label(&self, command: Command) -> String {
        self.bindings
            .iter()
            .find(|(c, _)| *c == command)
            .map(|(_, keystroke)| label(keystroke, Os::CURRENT))
            .unwrap_or_default()
    }

    /// Whether `command`'s binding differs from its SPEC §13 default.
    pub fn changed(&self, command: Command) -> bool {
        let default = parse_keys(&command.default_keys());
        match (self.keystroke(command), default) {
            (Some(bound), Some(default)) => !same_keys(bound, &default),
            (bound, default) => bound.is_some() != default.is_some(),
        }
    }
}

/// One keystroke (no chords). `Keystroke::parse` accepts an empty key, spaces and a lone
/// modifier as the key, so those are refused here.
fn parse_keys(keys: &str) -> Option<Keystroke> {
    if keys.contains(char::is_whitespace) {
        return None;
    }
    let keystroke = Keystroke::parse(keys).ok()?;
    let modifier_only = matches!(
        keystroke.key.as_str(),
        "" | "shift" | "control" | "alt" | "platform" | "function"
    );
    (!modifier_only).then_some(keystroke)
}

/// Same modifiers and key (the typed character does not matter).
fn same_keys(a: &Keystroke, b: &Keystroke) -> bool {
    a.modifiers == b.modifiers && a.key.eq_ignore_ascii_case(&b.key)
}

/// Shortcut text: "Ctrl+Alt+Shift+Win+K" (Super on Linux); on macOS the modifier symbols in
/// Apple's order and no separator ("⌃⌥⇧⌘K").
fn label(keystroke: &Keystroke, os: Os) -> String {
    let m = keystroke.modifiers;
    let key = key_name(&keystroke.key, os);
    if os == Os::Mac {
        let mut text: String = [
            (m.control, '⌃'),
            (m.alt, '⌥'),
            (m.shift, '⇧'),
            (m.platform, '⌘'),
        ]
        .into_iter()
        .filter_map(|(on, symbol)| on.then_some(symbol))
        .collect();
        text.push_str(&key);
        return text;
    }
    let platform = if os == Os::Linux { "Super" } else { "Win" };
    let mut parts: Vec<&str> = [
        (m.control, "Ctrl"),
        (m.alt, "Alt"),
        (m.shift, "Shift"),
        (m.platform, platform),
    ]
    .into_iter()
    .filter_map(|(on, name)| on.then_some(name))
    .collect();
    parts.push(&key);
    parts.join("+")
}

/// A key in shortcut text: arrows as ← → ↑ ↓, PgUp / PgDn, macOS's ↩ ⌫ ⌦ ⇥, else the key
/// with its first letter capitalized.
fn key_name(key: &str, os: Os) -> String {
    let mac = os == Os::Mac;
    let name = match key {
        "left" => "←",
        "right" => "→",
        "up" => "↑",
        "down" => "↓",
        "pageup" => "PgUp",
        "pagedown" => "PgDn",
        "enter" if mac => "↩",
        "backspace" if mac => "⌫",
        "delete" if mac => "⌦",
        "tab" if mac => "⇥",
        key => {
            let mut chars = key.chars();
            return chars
                .next()
                .map(|first| first.to_uppercase().chain(chars).collect())
                .unwrap_or_default();
        }
    };
    name.to_owned()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::editor::edit_key_for;
    use crate::task_dialog::dialog_key_for;
    use crate::terminal::input::{InputMode, KeyEnv, key_to_bytes};

    /// The Files find bar's Replace all is Cmd+Option+Enter on macOS: a window or Editor default
    /// on it would run first and Replace all would never fire.
    #[test]
    fn mac_replace_all_key_is_no_window_shortcut() {
        let replace_all = keystroke("cmd-alt-enter");
        for (command, keys) in Keymap::defaults_for(Os::Mac).bindings() {
            let context = command.context();
            if context.is_none() || context == Some(EDITOR_CONTEXT) || context == Some(FIND_CONTEXT)
            {
                assert!(
                    !same_keys(keys, &replace_all),
                    "{command:?} shadows Replace all"
                );
            }
        }
    }

    /// GPUI runs key bindings before a field sees the key, so a window-wide macOS default on a
    /// text key would take it from every field (and an Editor default from the Editor).
    #[test]
    fn mac_window_shortcuts_leave_the_text_keys_alone() {
        for (command, keys) in Keymap::defaults_for(Os::Mac).bindings() {
            let context = command.context();
            if context.is_none() {
                assert_eq!(
                    dialog_key_for(keys, Os::Mac),
                    None,
                    "{command:?} takes a text-field key"
                );
            }
            if context.is_none() || context == Some(EDITOR_CONTEXT) || context == Some(FIND_CONTEXT)
            {
                assert_eq!(
                    edit_key_for(keys, Os::Mac),
                    None,
                    "{command:?} takes an Editor key"
                );
            }
        }
    }

    #[test]
    fn mac_labels_use_the_modifier_symbols_in_apple_order() {
        let mac = |keys| keys_label_for(keys, Os::Mac);
        assert_eq!(mac("cmd-shift-k"), "⇧⌘K");
        assert_eq!(mac("ctrl-alt-shift-cmd-left"), "⌃⌥⇧⌘←");
        assert_eq!(mac("cmd-alt-enter"), "⌥⌘↩");
        assert_eq!(mac("cmd-enter"), "⌘↩");
        assert_eq!(mac("cmd-backspace"), "⌘⌫");
        assert_eq!(mac("alt-delete"), "⌥⌦");
        assert_eq!(mac("ctrl-tab"), "⌃⇥");
        assert_eq!(mac("cmd-,"), "⌘,");
        assert_eq!(mac("alt-y"), "⌥Y");
        assert_eq!(mac("escape"), "Escape");
        assert_eq!(mac("nonsense key"), "nonsense key");
    }

    #[test]
    fn pc_labels_name_the_platform_key_per_os() {
        assert_eq!(keys_label_for("ctrl-shift-k", Os::Windows), "Ctrl+Shift+K");
        assert_eq!(keys_label_for("ctrl-enter", Os::Windows), "Ctrl+Enter");
        assert_eq!(keys_label_for("win-k", Os::Windows), "Win+K");
        assert_eq!(keys_label_for("super-k", Os::Linux), "Super+K");
        assert_eq!(
            keys_label_for("alt-shift-pageup", Os::Linux),
            "Alt+Shift+PgUp"
        );
    }

    fn keystroke(keys: &str) -> Keystroke {
        Keystroke::parse(keys).unwrap()
    }

    #[test]
    fn split_browser_has_its_own_global_keys() {
        let keymap = Keymap::defaults_for(Os::Windows);
        assert_eq!(
            keymap.command_for(&keystroke("alt-shift-b")),
            Some(Command::SplitBrowser)
        );
        assert_eq!(keymap.label(Command::SplitBrowser), "Alt+Shift+B");
        assert_eq!(Command::SplitBrowser.context(), None);
        assert_eq!(Command::SplitBrowser.default_keys_for(Os::Mac), "cmd-alt-b");
        assert_eq!(Command::SplitBrowser.name(), "split_browser");
    }

    #[test]
    fn database_commands_have_their_keys_and_context() {
        let keymap = Keymap::defaults_for(Os::Windows);
        for (command, label) in [
            (Command::DbWrite, "Ctrl+S"),
            (Command::DbExecute, "Ctrl+Enter"),
            (Command::DbExecuteLine, "Ctrl+Alt+Enter"),
            (Command::DbFilter, "Ctrl+F"),
        ] {
            assert_eq!(keymap.label(command), label, "{command:?}");
            assert_eq!(command.context(), Some(DB_CONTEXT), "{command:?}");
        }
        assert_eq!(Command::DbWrite.default_keys_for(Os::Mac), "cmd-s");
        assert_eq!(Command::DbExecute.default_keys_for(Os::Mac), "cmd-enter");
        assert_eq!(
            Command::DbExecuteLine.default_keys_for(Os::Mac),
            "cmd-alt-enter"
        );
        assert_eq!(Command::DbFilter.default_keys_for(Os::Mac), "cmd-f");
        // Palette only.
        for command in [
            Command::DbRevert,
            Command::DbStop,
            Command::DbRefresh,
            Command::DbShowBrowse,
            Command::DbShowExecute,
        ] {
            assert_eq!(keymap.label(command), "", "{command:?} is palette only");
            assert_eq!(command.context(), Some(DB_CONTEXT), "{command:?}");
        }
        // New connection works anywhere in the window.
        assert_eq!(Command::DbNewConnection.context(), None);
        assert_eq!(keymap.label(Command::DbNewConnection), "");
        assert_eq!(Command::DbNewConnection.name(), "db_new_connection");
        assert_eq!(
            Command::from_name("db_execute_line"),
            Some(Command::DbExecuteLine)
        );
    }

    #[test]
    fn the_database_context_is_exclusive_with_every_other_context() {
        // Its Ctrl+S, Ctrl+F, Ctrl+Enter and Ctrl+Alt+Enter repeat the editor's, the Board's
        // and the comments' keys: only because no other context is live with it.
        assert!(!Command::DbWrite.shares_context(Command::SaveFile));
        assert!(!Command::SaveFile.shares_context(Command::DbWrite));
        assert!(!Command::DbFilter.shares_context(Command::FindInFile));
        assert!(!Command::DbExecute.shares_context(Command::RunTask));
        assert!(!Command::DbExecuteLine.shares_context(Command::ResolveComment));
        assert!(!Command::DbWrite.shares_context(Command::Copy));
        // Two of its own commands still clash, and a global one clashes with it.
        assert!(Command::DbWrite.shares_context(Command::DbExecute));
        assert!(Command::DbWrite.shares_context(Command::NewShellTab));
        // The defaults still parse and stay unique (the existing clash test runs over them).
        let keymap = Keymap::defaults_for(Os::Windows);
        assert_eq!(
            keymap.command_for(&keystroke("ctrl-s")),
            Some(Command::SaveFile),
            "an editor keeps its Save"
        );
    }

    #[test]
    fn new_note_has_its_own_global_keys() {
        let keymap = Keymap::defaults_for(Os::Windows);
        assert_eq!(
            keymap.command_for(&keystroke("ctrl-alt-n")),
            Some(Command::NewNote)
        );
        assert_eq!(keymap.label(Command::NewNote), "Ctrl+Alt+N");
        assert_eq!(Command::NewNote.context(), None);
        assert_eq!(Command::NewNote.default_keys_for(Os::Mac), "cmd-alt-n");
        assert_eq!(Command::NewNote.name(), "new_note");
    }

    /// Commands with a default key: the palette-only browser commands have none.
    fn keyed() -> usize {
        (Command::all().into_iter())
            .filter(|command| !command.default_keys().is_empty())
            .count()
    }

    /// The keys of the pull request pane are single letters: none of them may act while a text
    /// field of the pane has the keyboard.
    #[test]
    fn no_pull_request_key_acts_in_a_text_field_of_the_pane() {
        let context = |name| gpui::KeyContext::parse(name).unwrap();
        let pane = [context(PR_PANE_CONTEXT)];
        let field = [context(PR_PANE_CONTEXT), context(PR_FIELD_CONTEXT)];
        let keys: Vec<Command> = (Command::all().into_iter())
            .filter(|command| command.context() == Some(PR_CONTEXT))
            .collect();
        assert!(keys.contains(&Command::PrNextThread));
        assert!(keys.contains(&Command::PrPreviousThread));
        for command in keys {
            let predicate = command.context().unwrap();
            let predicate = gpui::KeyBindingContextPredicate::parse(predicate).unwrap();
            assert!(predicate.depth_of(&pane).is_some(), "{command:?}");
            assert!(predicate.depth_of(&field).is_none(), "{command:?}");
        }
    }

    #[test]
    fn every_default_parses_and_is_unique() {
        let keymap = Keymap::defaults();
        assert_eq!(keymap.bindings().len(), keyed());
        for (command, keys) in keymap.bindings() {
            for (other, bound) in keymap.bindings() {
                assert!(
                    other == command || !same_keys(keys, bound) || !command.shares_context(*other),
                    "{command:?} and {other:?} share {keys:?}"
                );
            }
        }
    }

    #[test]
    fn every_mac_default_parses_and_is_unique() {
        let keymap = Keymap::defaults_for(Os::Mac);
        assert_eq!(keymap.bindings().len(), keyed());
        for (command, keys) in keymap.bindings() {
            for (other, bound) in keymap.bindings() {
                assert!(
                    other == command || !same_keys(keys, bound) || !command.shares_context(*other),
                    "{command:?} and {other:?} share {keys:?}"
                );
            }
        }
    }

    /// macOS reports Shift + digit / symbol as the shifted char (gpui-pre-macos events.rs), so
    /// such a binding never matches; F-keys and PgUp / PgDn / Home / End need Fn on a MacBook;
    /// Option + a character key types a character on a Mac.
    #[test]
    fn mac_defaults_are_keys_a_macbook_presses_without_typing() {
        for (command, keys) in Keymap::defaults_for(Os::Mac).bindings() {
            let m = keys.modifiers;
            let one_char = keys.key.chars().count() == 1;
            let letter = keys.key.chars().all(|c| c.is_ascii_alphabetic());
            assert!(
                !(m.shift && one_char && !letter),
                "{command:?}: Shift with {:?} never matches on macOS",
                keys.key
            );
            let function = (keys.key.strip_prefix('f')).is_some_and(|n| n.parse::<u8>().is_ok());
            assert!(
                !function
                    && !matches!(
                        keys.key.as_str(),
                        "pageup" | "pagedown" | "home" | "end" | "insert"
                    ),
                "{command:?}: {:?} needs Fn on a MacBook",
                keys.key
            );
            assert!(
                !(m.alt && !m.control && !m.platform && one_char),
                "{command:?}: Option+{:?} types a character on a Mac",
                keys.key
            );
        }
    }

    #[test]
    fn every_mac_binding_becomes_a_gpui_key_binding() {
        let keymap = Keymap::defaults_for(Os::Mac);
        let bindings = keymap.key_bindings(&gpui::DummyKeyboardMapper);
        assert_eq!(bindings.len(), keyed() + keymap.menu_shielded().count());
    }

    #[test]
    fn a_pc_keymap_file_on_a_mac_keeps_its_keys_and_reports_clashes() {
        let (keymap, errors) = Keymap::parse_for(
            "close_pane = \"ctrl-shift-q\"\nzoom_pane = \"cmd-shift-k\"\n",
            Os::Mac,
        );
        let bound = |command| keymap.keystroke(command).unwrap();
        assert!(same_keys(
            bound(Command::ClosePane),
            &keystroke("ctrl-shift-q")
        ));
        assert!(
            same_keys(bound(Command::ZoomPane), &keystroke("cmd-shift-m")),
            "the clash keeps the macOS default"
        );
        assert_eq!(
            errors,
            [KeymapError::Duplicate {
                command: "zoom_pane".into(),
                keys: "cmd-shift-k".into(),
                other: "add_workspace".into(),
            }]
        );
    }

    #[test]
    fn ctrl_alt_shift_f_belongs_to_search_in_files_alone() {
        let keymap = Keymap::defaults();
        let taken: Vec<Command> = keymap
            .bindings()
            .iter()
            .filter(|(_, keys)| same_keys(keys, &keystroke("ctrl-alt-shift-f")))
            .map(|(command, _)| *command)
            .collect();
        assert_eq!(taken, [Command::SearchInFiles]);
    }

    #[test]
    fn ctrl_shift_v_pastes_in_a_terminal_and_toggles_the_preview_in_the_editor() {
        let keymap = Keymap::defaults();
        assert_eq!(keymap.label(Command::Paste), "Ctrl+Shift+V");
        assert_eq!(keymap.label(Command::ToggleFilePreview), "Ctrl+Shift+V");
        assert_eq!(
            Command::ToggleFilePreview.context(),
            Some(FILE_PANE_CONTEXT)
        );
        assert_eq!(keymap.label(Command::ToggleFileSplit), "Ctrl+Alt+V");
        assert_eq!(Command::ToggleFileSplit.context(), Some(EDITOR_CONTEXT));
        // The terminal keys stay one-of-a-kind everywhere else.
        let (keymap, errors) = Keymap::parse("close_pane = \"ctrl-shift-v\"\n");
        assert_eq!(keymap.label(Command::ClosePane), "Ctrl+Shift+X");
        assert!(
            matches!(&errors[..], [KeymapError::Duplicate { .. }]),
            "{errors:?}"
        );
    }

    #[test]
    fn names_round_trip() {
        for command in Command::all() {
            assert_eq!(Command::from_name(&command.name()), Some(command));
        }
        assert_eq!(Command::from_name("nope"), None);
    }

    #[test]
    fn spec_defaults() {
        let keymap = Keymap::defaults();
        let bound = |keys| keymap.command_for(&keystroke(keys));
        assert_eq!(bound("ctrl-shift-k"), Some(Command::AddWorkspace));
        assert_eq!(keymap.label(Command::MoveTabToNewWindow), "Shift+F4");
        assert_eq!(bound("alt-3"), Some(Command::Workspace(3)));
        assert_eq!(bound("ctrl-alt-9"), Some(Command::Tab(9)));
        assert_eq!(bound("ctrl-tab"), Some(Command::NextTab));
        assert_eq!(bound("ctrl-shift-tab"), Some(Command::PreviousTab));
        assert_eq!(bound("alt-left"), Some(Command::Focus(Direction::Left)));
        assert_eq!(bound("alt-shift--"), Some(Command::SplitDown));
        // The + Agent / + Shell buttons (split right with the workspace default).
        assert_eq!(bound("alt-shift-a"), Some(Command::SplitAgent));
        assert_eq!(bound("alt-shift-s"), Some(Command::SplitShell));
        assert_eq!(keymap.label(Command::SplitShell), "Alt+Shift+S");
        assert_eq!(keymap.label(Command::Layout(Preset::Grid)), "Alt+Shift+5");
        // Global like the split keys: a focused terminal no longer gets ESC A / ESC S.
        assert_eq!(Command::SplitAgent.context(), None);
        assert_eq!(bound("ctrl-shift-x"), Some(Command::ClosePane));
        assert_eq!(bound("ctrl-shift-c"), Some(Command::Copy));
        assert_eq!(bound("shift-pageup"), Some(Command::PageUp));
        assert_eq!(bound("shift-pagedown"), Some(Command::PageDown));
        assert_eq!(bound("ctrl-shift-f"), Some(Command::Find));
        assert_eq!(bound("ctrl-shift-r"), Some(Command::RenameTab));
        assert_eq!(bound("ctrl-shift-m"), Some(Command::ZoomPane));
        assert_eq!(bound("f2"), Some(Command::RenamePane));
        assert_eq!(keymap.label(Command::RenamePane), "F2");
        // Global: also while a terminal has focus (it no longer gets ESC O Q).
        assert_eq!(Command::RenamePane.context(), None);
        assert_eq!(bound("ctrl-shift-z"), Some(Command::OpenInZed));
        assert_eq!(bound("ctrl-shift-i"), Some(Command::NextInbox));
        assert_eq!(bound("ctrl-shift-space"), Some(Command::Peek));
        assert_eq!(keymap.label(Command::Peek), "Ctrl+Shift+Space");
        assert_eq!(bound("ctrl-shift-enter"), Some(Command::OpenComposer));
        assert_eq!(bound("ctrl-alt-t"), Some(Command::ToggleChat));
        assert_eq!(keymap.label(Command::ToggleChat), "Ctrl+Alt+T");
        assert_eq!(bound("ctrl-shift-l"), Some(Command::SendSelection));
        assert_eq!(bound("ctrl-shift-1"), Some(Command::ShowTerminals));
        assert_eq!(bound("ctrl-shift-2"), Some(Command::ShowBoard));
        assert_eq!(bound("ctrl-shift-5"), Some(Command::ShowDocs));
        assert_eq!(bound("ctrl-shift-e"), Some(Command::ToggleDocSource));
        assert_eq!(bound("ctrl-alt-m"), Some(Command::AddComment));
        assert_eq!(bound("ctrl-shift-s"), Some(Command::SendComments));
        assert_eq!(bound("ctrl-shift-3"), Some(Command::ShowFileTree));
        assert_eq!(bound("ctrl-shift-h"), Some(Command::ToggleIgnored));
        // Editor only: plain Ctrl+S saves the opened file (the terminal never has focus there).
        assert_eq!(bound("ctrl-s"), Some(Command::SaveFile));
        assert_eq!(Command::SaveFile.context(), Some(EDITOR_CONTEXT));
        assert_eq!(bound("ctrl-f"), Some(Command::FindInFile));
        assert_eq!(bound("ctrl-h"), Some(Command::ReplaceInFile));
        for command in [Command::FindInFile, Command::ReplaceInFile] {
            assert_eq!(command.context(), Some(EDITOR_CONTEXT), "{command:?}");
        }
        assert_eq!(bound("ctrl-shift-4"), Some(Command::ShowGitPanel));
        assert_eq!(bound("ctrl-shift-6"), Some(Command::ShowSchedules));
        assert_eq!(bound("ctrl-shift-8"), Some(Command::ShowSecurity));
        assert_eq!(bound("ctrl-shift-9"), Some(Command::ShowPullRequests));
        assert!(Command::all().contains(&Command::ConnectForge));
        assert_eq!(bound("ctrl-shift-7"), Some(Command::ShowDiff));
        assert_eq!(bound("ctrl-shift-o"), Some(Command::QuickOpen));
        assert_eq!(bound("ctrl-alt-shift-f"), Some(Command::SearchInFiles));
        assert_eq!(keymap.label(Command::SearchInFiles), "Ctrl+Alt+Shift+F");
        assert_eq!(Command::SearchInFiles.context(), None);
        assert_eq!(
            Command::from_name("search_in_files"),
            Some(Command::SearchInFiles)
        );
        assert_eq!(bound("ctrl-shift-n"), Some(Command::NewTask));
        assert_eq!(bound("ctrl-enter"), Some(Command::RunTask));
        assert_eq!(bound("ctrl-shift-p"), Some(Command::CommandPalette));
        assert_eq!(bound("ctrl-,"), Some(Command::OpenSettings));
        assert_eq!(bound("ctrl-alt-j"), Some(Command::SelectTheme));
        assert_eq!(Command::SelectTheme.context(), None);
        assert_eq!(keymap.label(Command::OpenSettings), "Ctrl+,");
        assert_eq!(bound("f11"), Some(Command::ToggleFullScreen));
        assert_eq!(keymap.label(Command::ToggleFullScreen), "F11");
        // Global: also while a terminal has focus (it no longer gets ESC[23~).
        assert_eq!(Command::ToggleFullScreen.context(), None);
        assert_eq!(bound("ctrl-shift-b"), Some(Command::ToggleSidebar));
        assert_eq!(keymap.label(Command::ToggleSidebar), "Ctrl+Shift+B");
        // Global: it works while a terminal has focus.
        assert_eq!(Command::ToggleSidebar.context(), None);
        assert_eq!(bound("ctrl-alt-b"), Some(Command::ToggleCompactSidebar));
        assert_eq!(keymap.label(Command::ToggleCompactSidebar), "Ctrl+Alt+B");
        // Global like Toggle sidebar: it works while a terminal has focus.
        assert_eq!(Command::ToggleCompactSidebar.context(), None);
        assert_eq!(bound("ctrl-shift-y"), Some(Command::ToggleInspector));
        assert_eq!(keymap.label(Command::ToggleInspector), "Ctrl+Shift+Y");
        // Global: also while a terminal has focus (it must not reach the agent).
        assert_eq!(Command::ToggleInspector.context(), None);
        // Global like the sidebar toggles; `ctrl-shift-j` stays Toggle theme.
        assert_eq!(bound("ctrl-shift-j"), Some(Command::ToggleTheme));
        assert_eq!(bound("ctrl-shift-d"), Some(Command::VoiceInput));
        assert_eq!(keymap.label(Command::VoiceInput), "Ctrl+Shift+D");
        // Global: it must reach the shell while a terminal or a text field has the keyboard.
        assert_eq!(Command::VoiceInput.context(), None);
        assert_eq!(bound("ctrl-shift-g"), Some(Command::AskAi));
        assert_eq!(Command::AskAi.context(), None);
        assert_eq!(bound("shift-f10"), Some(Command::ContextMenu));
        assert_eq!(Command::ContextMenu.context(), None);
        assert_eq!(keymap.label(Command::ContextMenu), "Shift+F10");
        assert_eq!(Command::OpenSettings.context(), None);
        assert_eq!(
            bound("alt-shift-left"),
            Some(Command::Resize(Direction::Left))
        );
        assert_eq!(
            bound("alt-shift-down"),
            Some(Command::Resize(Direction::Down))
        );
        for command in [
            Command::Copy,
            Command::Paste,
            Command::PageUp,
            Command::PageDown,
        ] {
            assert_eq!(command.context(), Some(TERMINAL_CONTEXT), "{command:?}");
        }
        assert_eq!(Command::Find.context(), Some(FIND_CONTEXT));
        assert_eq!(Command::ClosePane.context(), None);
        // Ctrl+Enter only runs a card while the board is shown; terminals still get it.
        assert_eq!(Command::RunTask.context(), Some(BOARD_CONTEXT));
        // Ctrl+Shift+E only toggles while Docs are shown; terminals still get it.
        assert_eq!(Command::ToggleDocSource.context(), Some(DOCS_CONTEXT));
        // Comments: in Docs, and on diff lines while the Git list has focus.
        for command in [
            Command::AddComment,
            Command::SendComments,
            Command::NextComment,
            Command::PreviousComment,
            Command::ReplyComment,
            Command::ResolveComment,
        ] {
            assert_eq!(command.context(), Some(COMMENTS_CONTEXT), "{command:?}");
            let predicate = gpui::KeyBindingContextPredicate::parse(COMMENTS_CONTEXT).unwrap();
            for (context, matches) in [(DOCS_CONTEXT, true), (GIT_CONTEXT, true), ("Editor", false)]
            {
                let stack = [gpui::KeyContext::parse(context).unwrap()];
                assert_eq!(predicate.eval(&stack), matches, "{context}");
            }
        }
        // Ctrl+Shift+H only toggles ignored files while the tree has the keyboard.
        assert_eq!(Command::ToggleIgnored.context(), Some(FILE_TREE_CONTEXT));
        // SPEC §13 Git single keys, only while the Git list has focus.
        for (keys, command) in [
            ("b", Command::GitToggleMode),
            ("h", Command::GitToggleHistory),
            ("n", Command::GitNextHunk),
            ("p", Command::GitPreviousHunk),
            ("s", Command::GitStage),
            ("u", Command::GitUnstage),
            ("c", Command::GitFocusCommit),
            ("d", Command::GitToggleDiffMode),
            ("v", Command::GitToggleViewed),
            ("shift-s", Command::GitStageAll),
            ("shift-u", Command::GitUnstageAll),
            ("x", Command::GitDiscard),
            ("f", Command::GitFetch),
            ("shift-p", Command::GitPush),
        ] {
            assert_eq!(bound(keys), Some(command), "{keys}");
            assert_eq!(command.context(), Some(GIT_CONTEXT), "{command:?}");
        }
        assert_eq!(keymap.label(Command::GitNextHunk), "N");
        for (keys, command) in [
            ("n", Command::PrNextHunk),
            ("p", Command::PrPreviousHunk),
            ("v", Command::PrToggleViewed),
            ("d", Command::PrToggleDiffMode),
            ("w", Command::PrToggleWrap),
            ("]", Command::PrNextThread),
            ("c", Command::PrComment),
            ("[", Command::PrPreviousThread),
        ] {
            assert_eq!(command.context(), Some(PR_CONTEXT), "{command:?}");
            assert_eq!(keymap.label(command), keys.to_uppercase(), "{command:?}");
        }
        assert_eq!(Command::PrSubmit.context(), Some(PR_CONTEXT));
        assert_eq!(keymap.label(Command::PrSubmit), "Ctrl+Enter");
        // SPEC §13 Board single keys, only while a board is shown.
        for (keys, key) in [
            ("up", CardKey::Up),
            ("down", CardKey::Down),
            ("left", CardKey::Left),
            ("right", CardKey::Right),
            ("shift-left", CardKey::MoveLeft),
            ("shift-right", CardKey::MoveRight),
            ("enter", CardKey::Open),
            ("e", CardKey::Edit),
        ] {
            assert_eq!(bound(keys), Some(Command::Card(key)), "{keys}");
            assert_eq!(Command::Card(key).context(), Some(BOARD_CONTEXT));
        }
        assert_eq!(keymap.label(Command::Card(CardKey::MoveLeft)), "Shift+←");
        assert_eq!(keymap.label(Command::Card(CardKey::Open)), "Enter");
        assert_eq!(keymap.label(Command::GitPush), "Shift+P");
    }

    #[test]
    fn browser_pane_keys() {
        let keymap = Keymap::defaults_for(Os::Windows);
        assert_eq!(
            keymap.command_for(&keystroke("ctrl-l")),
            Some(Command::BrowserAddress)
        );
        assert_eq!(Command::BrowserAddress.context(), Some(BROWSER_CONTEXT));
        assert_eq!(Command::BrowserAddress.default_keys_for(Os::Mac), "cmd-l");
        // The sidebar's search and its "Next that needs you" (ADR 0152). Off macOS Ctrl+K and
        // Ctrl+J stay the terminal's.
        assert_eq!(Command::FocusSidebar.default_keys_for(Os::Mac), "cmd-k");
        assert_eq!(Command::NextInbox.default_keys_for(Os::Mac), "cmd-j");
        assert_eq!(Command::FocusSidebar.default_keys_for(Os::Windows), "alt-0");
        for command in [
            Command::BrowserBack,
            Command::BrowserForward,
            Command::BrowserReload,
            Command::BrowserOpenExternal,
        ] {
            assert_eq!(command.context(), Some(BROWSER_CONTEXT), "{command:?}");
            assert_eq!(keymap.label(command), "", "{command:?} is palette only");
        }
        assert_eq!(Command::BrowserOpenExternal.name(), "browser_open_external");
    }

    #[test]
    fn move_tab_to_new_window_is_window_wide() {
        assert_eq!(Command::MoveTabToNewWindow.context(), None);
        assert_eq!(
            Command::from_name("move_tab_to_new_window"),
            Some(Command::MoveTabToNewWindow)
        );
    }

    #[test]
    fn an_open_menu_keeps_the_single_keys_of_every_view_for_itself() {
        let keymap = Keymap::defaults();
        let shielded: Vec<String> = keymap.menu_shielded().map(Keystroke::unparse).collect();
        let has = |keys: &str| shielded.iter().any(|shielded| shielded == keys);
        for keys in [
            "up",
            "down",
            "left",
            "right",
            "enter",
            "e",
            "shift-left",
            "shift-right",
            "s",
            "b",
        ] {
            assert!(has(keys), "{keys} must stay with the menu");
        }
        // Shortcuts keep working: they close the menu, then act.
        for keys in ["ctrl-enter", "ctrl-shift-p", "alt-1", "f2", "ctrl-alt-m"] {
            assert!(!has(keys), "{keys} must stay bound");
        }
    }

    /// SPEC §13: unbound keys reach the agent — Ctrl+C, Ctrl+R and Esc are never intercepted
    /// and encode to the bytes a terminal sends.
    #[test]
    fn agent_keys_are_unbound_and_reach_the_pty() {
        let keymap = Keymap::defaults();
        let mode = InputMode::default();
        for (keys, bytes) in [
            ("ctrl-c", vec![0x03]),
            ("ctrl-r", vec![0x12]),
            ("escape", vec![0x1b]),
        ] {
            let keystroke = keystroke(keys);
            // Ctrl+C only copies in a media view, where no terminal has focus.
            assert!(
                keymap
                    .command_for(&keystroke)
                    .is_none_or(|command| command.context() == Some(MEDIA_CONTEXT)),
                "{keys} is bound"
            );
            assert_eq!(
                key_to_bytes(&keystroke, mode, KeyEnv::current(false)),
                Some(bytes),
                "{keys}"
            );
        }
        // No default is a plain Ctrl+<letter>, except in a file pane (ADR 0028) and a browser
        // pane's address key, like a browser's: no terminal has focus there (SPEC §13).
        for (command, keys) in keymap.bindings() {
            let m = keys.modifiers;
            let plain_ctrl = m.control && !m.shift && !m.alt && keys.key.len() == 1;
            let letter = keys.key.chars().all(|c| c.is_ascii_alphabetic());
            assert!(
                !plain_ctrl
                    || !letter
                    || matches!(
                        command.context(),
                        Some(
                            EDITOR_CONTEXT
                                | FILE_PANE_CONTEXT
                                | BROWSER_CONTEXT
                                | MEDIA_CONTEXT
                                | DB_CONTEXT
                                | MEETING_CONTEXT
                        )
                    ),
                "{command:?}"
            );
        }
    }

    #[test]
    fn ctrl_w_closes_a_file_tab_in_the_editor_and_a_media_view() {
        let keymap = Keymap::defaults();
        assert_eq!(
            keymap.command_for(&keystroke("ctrl-w")),
            Some(Command::CloseFileTab)
        );
        assert_eq!(Command::CloseFileTab.context(), Some(FILE_PANE_CONTEXT));
        assert!(
            FILE_PANE_CONTEXT.contains(EDITOR_CONTEXT) && FILE_PANE_CONTEXT.contains(MEDIA_CONTEXT)
        );
        assert_eq!(keymap.label(Command::CloseFileTab), "Ctrl+W");
    }

    #[test]
    fn media_keys_work_in_a_media_view_only() {
        let keymap = Keymap::defaults();
        for (keys, command) in [
            ("ctrl-=", Command::MediaZoomIn),
            ("ctrl--", Command::MediaZoomOut),
            ("0", Command::MediaFitToggle),
        ] {
            assert_eq!(
                keymap.command_for(&keystroke(keys)),
                Some(command),
                "{keys}"
            );
            assert_eq!(command.context(), Some(MEDIA_CONTEXT));
        }
        assert_eq!(Command::MediaCopy.context(), Some(MEDIA_CONTEXT));
        assert_eq!(keymap.label(Command::MediaCopy), "Ctrl+C");
    }

    #[test]
    fn shift_enter_opens_the_floating_preview_as_a_pane() {
        let keymap = Keymap::defaults();
        assert_eq!(
            keymap.command_for(&keystroke("shift-enter")),
            Some(Command::MediaOpenAsPane)
        );
        assert_eq!(Command::MediaOpenAsPane.context(), Some(MEDIA_CONTEXT));
    }

    #[test]
    fn file_overrides_a_binding() {
        let (keymap, errors) = Keymap::parse("close_pane = \"ctrl-shift-q\"\n");
        assert_eq!(errors, []);
        assert_eq!(
            keymap.command_for(&keystroke("ctrl-shift-q")),
            Some(Command::ClosePane)
        );
        assert_eq!(keymap.command_for(&keystroke("ctrl-shift-x")), None);
        assert_eq!(keymap.label(Command::ClosePane), "Ctrl+Shift+Q");
    }

    #[test]
    fn bad_entries_keep_their_defaults() {
        let text = "nope = \"ctrl-1\"\nclose_tab = 5\nsplit_right = \"hyper-k\"\n\
                    split_down = \"\"\nnext_tab = \"ctrl-k ctrl-n\"\n\
                    close_pane = \"ctrl-shift-k\"\n";
        let (keymap, errors) = Keymap::parse(text);
        assert_eq!(errors.len(), 6, "{errors:?}");
        assert!(errors.contains(&KeymapError::UnknownCommand("nope".into())));
        assert!(errors.contains(&KeymapError::NotAString {
            command: "close_tab".into()
        }));
        assert!(errors.contains(&KeymapError::Duplicate {
            command: "close_pane".into(),
            keys: "ctrl-shift-k".into(),
            other: "add_workspace".into(),
        }));
        for name in ["split_right", "split_down", "next_tab"] {
            assert!(
                errors.iter().any(
                    |e| matches!(e, KeymapError::InvalidKeys { command, .. } if command == name)
                ),
                "{name}"
            );
        }
        let defaults = Keymap::defaults();
        for command in [
            Command::CloseTab,
            Command::SplitRight,
            Command::SplitDown,
            Command::NextTab,
            Command::ClosePane,
        ] {
            assert_eq!(keymap.label(command), defaults.label(command));
        }
    }

    /// ADR 0106 removed the widget bar; a file that still binds its command loads without an error.
    #[test]
    fn a_binding_of_the_retired_widget_bar_command_is_ignored() {
        let (keymap, errors) = Keymap::parse("toggle_widget_bar = \"ctrl-alt-f11\"\n");
        assert_eq!(errors, []);
        assert_eq!(keymap.command_for(&keystroke("ctrl-alt-f11")), None);
    }

    #[test]
    fn two_commands_can_swap_keys() {
        let text = "add_workspace = \"ctrl-shift-x\"\nclose_pane = \"ctrl-shift-k\"\n";
        let (keymap, errors) = Keymap::parse(text);
        assert_eq!(errors, []);
        assert_eq!(keymap.label(Command::AddWorkspace), "Ctrl+Shift+X");
        assert_eq!(keymap.label(Command::ClosePane), "Ctrl+Shift+K");
    }

    #[test]
    fn modifier_only_keys_are_invalid() {
        for keys in ["shift", "ctrl-", "ctrl-alt"] {
            let (_, errors) = Keymap::parse(&format!("close_pane = \"{keys}\"\n"));
            assert!(
                matches!(errors.as_slice(), [KeymapError::InvalidKeys { .. }]),
                "{keys}: {errors:?}"
            );
        }
    }

    #[test]
    fn broken_file_means_defaults() {
        let (keymap, errors) = Keymap::parse("close_pane = ");
        assert!(matches!(errors.as_slice(), [KeymapError::Syntax(_)]));
        assert_eq!(keymap.label(Command::ClosePane), "Ctrl+Shift+X");
    }

    #[test]
    fn missing_file_is_not_an_error() {
        let dir = tempfile::tempdir().unwrap();
        let (keymap, errors) = Keymap::load(&dir.path().join("keymap.toml"));
        assert_eq!(errors, []);
        assert_eq!(keymap.bindings().len(), keyed());
    }

    #[test]
    fn every_binding_becomes_a_gpui_key_binding() {
        let (keymap, _) = Keymap::parse("split_down = \"ctrl-alt--\"\n");
        let bindings = keymap.key_bindings(&gpui::DummyKeyboardMapper);
        // One binding per command, plus one `NoAction` shield per menu-shielded key.
        assert_eq!(bindings.len(), keyed() + keymap.menu_shielded().count());
    }

    /// gpui-pre-windows reports Ctrl+Shift+2 as `ctrl-@` (Shift folded into the digit, layout
    /// dependent; keyboard.rs `get_keystroke_key`). A binding kept as `ctrl-shift-2` never
    /// matches, so every shifted digit / `=` / `-` binding must be folded the same way.
    #[cfg(windows)]
    #[test]
    fn shifted_digit_bindings_are_folded_like_windows_reports_them() {
        let platform = gpui_platform::current_platform(true);
        let mapper = platform.keyboard_mapper();
        let keymap = Keymap::defaults();
        let bindings = keymap.key_bindings(mapper.as_ref());
        let mut checked = 0;
        for ((command, keystroke), binding) in keymap.bindings().iter().zip(&bindings) {
            let folded = keystroke.modifiers.shift
                && (keystroke.key.chars().all(|c| c.is_ascii_digit())
                    || keystroke.key == "="
                    || keystroke.key == "-");
            if !folded {
                continue;
            }
            let inner = binding.keystrokes()[0].inner();
            assert!(
                !inner.modifiers.shift,
                "{command:?} still needs Shift: {inner:?}"
            );
            assert_ne!(
                inner.key, keystroke.key,
                "{command:?} kept the unshifted key"
            );
            checked += 1;
        }
        assert!(
            checked >= 7,
            "Ctrl+Shift+1..5 and Alt+Shift+=/- are shifted defaults"
        );
    }

    #[test]
    fn template_parses_to_the_defaults_commented_or_not() {
        let text = template();
        let defaults = Keymap::defaults();
        let (keymap, errors) = Keymap::parse(&text);
        assert_eq!(errors, []);
        assert_eq!(keymap.bindings(), defaults.bindings());
        // One commented line per command; uncommented they round-trip to the defaults too.
        let lines: Vec<&str> = text
            .lines()
            .filter_map(|line| line.strip_prefix("# "))
            .filter(|line| line.contains(" = \""))
            .collect();
        assert_eq!(lines.len(), keyed());
        let (keymap, errors) = Keymap::parse(&lines.join("\n"));
        assert_eq!(errors, []);
        assert_eq!(keymap.bindings(), defaults.bindings());
    }

    #[test]
    fn edited_template_reports_a_duplicate() {
        let text = template().replace(
            "# close_pane = \"ctrl-shift-x\"",
            "close_pane = \"ctrl-shift-k\"",
        );
        let (keymap, errors) = Keymap::parse(&text);
        assert_eq!(
            errors,
            [KeymapError::Duplicate {
                command: "close_pane".into(),
                keys: "ctrl-shift-k".into(),
                other: "add_workspace".into(),
            }]
        );
        assert_eq!(keymap.label(Command::ClosePane), "Ctrl+Shift+X");
    }

    #[test]
    fn ensure_file_creates_the_template_once() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("mkrew").join("keymap.toml");
        ensure_file(&path, &template()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), template());
        let edited = "close_pane = \"ctrl-shift-q\"\n";
        std::fs::write(&path, edited).unwrap();
        ensure_file(&path, &template()).unwrap();
        assert_eq!(std::fs::read_to_string(&path).unwrap(), edited);
    }

    #[test]
    fn labels() {
        let keymap = Keymap::defaults();
        assert_eq!(keymap.label(Command::AddWorkspace), "Ctrl+Shift+K");
        assert_eq!(keymap.label(Command::Focus(Direction::Up)), "Alt+↑");
        assert_eq!(keymap.label(Command::NextTab), "Ctrl+Tab");
        assert_eq!(keymap.label(Command::SplitRight), "Alt+Shift+=");
        assert_eq!(keymap.label(Command::PageUp), "Shift+PgUp");
    }

    fn temp_keymap(text: Option<&str>) -> (tempfile::TempDir, std::path::PathBuf) {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("keymap.toml");
        if let Some(text) = text {
            std::fs::write(&path, text).unwrap();
        }
        (dir, path)
    }

    #[test]
    fn no_command_is_changed_at_defaults() {
        let keymap = Keymap::defaults_for(Os::Windows);
        for command in Command::all() {
            assert!(!keymap.changed(command), "{command:?}");
        }
    }

    #[test]
    fn a_page_reaches_global_and_browser_commands_only() {
        let keymap = Keymap::defaults_for(Os::Windows);
        let run = |keys| keymap.forwarded_command(&Keystroke::parse(keys).unwrap());
        for keys in ["shift-p", "x", "ctrl-enter", "shift-s", "a"] {
            assert_eq!(run(keys), None, "{keys}");
        }
        assert_eq!(run("alt-shift-b"), Some(Command::SplitBrowser));
        assert_eq!(run("ctrl-l"), Some(Command::BrowserAddress));
    }

    #[test]
    fn write_binding_sets_replaces_and_resets() {
        let (_dir, path) = temp_keymap(None);
        let (keymap, _) = write_binding(&path, Command::ClosePane, Some("ctrl-shift-q")).unwrap();
        assert_eq!(keymap.label(Command::ClosePane), "Ctrl+Shift+Q");
        assert!(keymap.changed(Command::ClosePane));
        let text = std::fs::read_to_string(&path).unwrap();
        assert!(
            text.starts_with("# Mkrew keyboard shortcuts"),
            "template written first"
        );
        assert!(
            text.contains("\nclose_pane = \"ctrl-shift-q\"\n"),
            "replaces the commented line"
        );
        assert!(!text.contains("# close_pane ="));
        write_binding(&path, Command::ClosePane, Some("ctrl-alt-shift-y")).unwrap();
        let (loaded, errors) = Keymap::load(&path);
        assert!(errors.is_empty());
        assert_eq!(loaded.label(Command::ClosePane), "Ctrl+Alt+Shift+Y");
        let (keymap, _) = write_binding(&path, Command::ClosePane, None).unwrap();
        assert!(!keymap.changed(Command::ClosePane));
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            template(),
            "back to the template"
        );
    }

    #[test]
    fn write_binding_keeps_comments_and_crlf() {
        let (_dir, path) = temp_keymap(Some("# mine\r\n"));
        write_binding(&path, Command::ClosePane, Some("ctrl-shift-q")).unwrap();
        assert_eq!(
            std::fs::read_to_string(&path).unwrap(),
            "# mine\r\nclose_pane = \"ctrl-shift-q\"\r\n"
        );
    }

    #[test]
    fn a_duplicate_or_invalid_binding_is_refused_and_nothing_written() {
        let (_dir, path) = temp_keymap(Some("# mine\n"));
        let taken = Command::AddWorkspace.default_keys();
        match write_binding(&path, Command::ClosePane, Some(&taken)) {
            Err(KeymapError::Duplicate { other, .. }) => assert_eq!(other, "add_workspace"),
            other => panic!("expected a duplicate, got {other:?}"),
        }
        assert!(matches!(
            write_binding(&path, Command::ClosePane, Some("ctrl-")),
            Err(KeymapError::InvalidKeys { .. })
        ));
        assert_eq!(std::fs::read_to_string(&path).unwrap(), "# mine\n");
    }

    #[test]
    fn an_old_problem_does_not_block_a_new_binding() {
        let (_dir, path) = temp_keymap(Some("open_keymap_settings = \"ctrl-,\"\n"));
        let (keymap, errors) =
            write_binding(&path, Command::ClosePane, Some("ctrl-shift-q")).unwrap();
        assert_eq!(keymap.label(Command::ClosePane), "Ctrl+Shift+Q");
        assert_eq!(
            errors,
            vec![KeymapError::UnknownCommand("open_keymap_settings".into())]
        );
        // A file that is not TOML at all is not edited.
        std::fs::write(&path, "close_pane = \n").unwrap();
        assert!(matches!(
            write_binding(&path, Command::Find, Some("ctrl-alt-shift-y")),
            Err(KeymapError::Syntax(_))
        ));
    }

    #[test]
    fn keys_label_matches_the_shortcut_text() {
        assert_eq!(keys_label("ctrl-shift-k"), "Ctrl+Shift+K");
        assert_eq!(keys_label("nonsense key"), "nonsense key");
    }

    #[test]
    fn a_clash_is_found_among_the_other_commands_only() {
        let keymap = Keymap::defaults();
        let mapper = gpui::DummyKeyboardMapper;
        let taken = Command::AddWorkspace.default_keys();
        assert_eq!(
            folded_clash(&keymap, Command::ClosePane, &taken, &mapper),
            Some(Command::AddWorkspace)
        );
        assert_eq!(
            folded_clash(&keymap, Command::AddWorkspace, &taken, &mapper),
            None
        );
        assert_eq!(
            folded_clash(&keymap, Command::ClosePane, "ctrl-alt-shift-y", &mapper),
            None
        );
    }

    /// Review finding: a key captured as Windows reports it (`ctrl-@`) must clash with the
    /// default written with Shift (`ctrl-shift-2`), or the dialog accepts a binding that GPUI
    /// resolves against the default by command order.
    #[cfg(windows)]
    #[test]
    fn a_captured_folded_key_clashes_with_the_shifted_default_it_shadows() {
        let platform = gpui_platform::current_platform(true);
        let mapper = platform.keyboard_mapper();
        let keymap = Keymap::defaults();
        let reported = gpui::KeyBinding::load(
            "ctrl-shift-2",
            Box::new(Run(Command::ShowBoard)),
            None,
            true,
            None,
            mapper.as_ref(),
        )
        .unwrap()
        .keystrokes()[0]
            .inner()
            .unparse();
        assert_ne!(reported, "ctrl-shift-2", "Windows folds the shifted digit");
        assert_eq!(
            folded_clash(&keymap, Command::AddWorkspace, &reported, mapper.as_ref()),
            Some(Command::ShowBoard)
        );
        assert_eq!(
            folded_clash(&keymap, Command::ShowBoard, &reported, mapper.as_ref()),
            None
        );
    }
}
