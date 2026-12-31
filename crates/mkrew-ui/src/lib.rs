//! Mkrew desktop app (SPEC §10). The binary `mkrew` is the GPUI shell; the library holds the
//! parts that are tested headlessly: design tokens, the IPC client, connect-or-spawn and the
//! terminal emulator/layout (plus the terminal pane view), the sidebar view-model and the
//! terminal tabs / split-tree models, the task board and its task, undo and follow-up
//! controls, conflict warnings, the Inbox, the session history dialog, the pane lifecycle
//! decisions, the keymap, the workspace menu, the "Open in Zed" command, the Docs view-model
//! and its review comments (with the "Send to agent" and "View changes" dialogs), the Markdown
//! render model of the Docs preview and its GPUI elements, and the Files view-model with its
//! editor buffer, its tree actions (new file / folder, add to `.gitignore`), its
//! syntax highlighting, the Git view-model and its base menu, the scoped
//! palette, the turn summaries, the peek popover, the broadcast and "Ask AI" dialogs, the in-app confirmation
//! dialog, the Files / Git worktree target, fan-out and token
//! usage, platform text input (IME, Unikey) for the fields and terminals, the Run button, voice
//! input (microphone and speech to text), the phone-access link, token and QR code and its
//! dialog model, the toast queue, the media previews of the Files view (image kinds, chunked
//! reads, decoded-image cache), the scroll bar of the Files editor and the Markdown preview, and
//! the taskbar / tray attention model, the in-app update (GitHub releases, install in place), and
//! the full quit and restart.

pub mod app_menu;
pub mod arrivals;
pub mod ask;
pub mod attention;
pub mod base_dialog;
pub mod board;
pub mod broadcast;
pub mod browser;
pub mod chat;
pub mod client;
pub mod clone_dialog;
pub mod comments;
pub mod composer;
pub mod confirm;
pub mod conflicts;
pub mod connect;
pub mod context_menu;
pub mod db_connect;
pub mod db_execute;
pub mod db_grid;
pub mod db_view;
pub mod desktop;
pub mod detached;
pub mod diagram;
pub mod dialog_focus;
pub mod doc_dialog;
pub mod docs;
pub mod documents;
pub mod drop_zone;
pub mod e2e_view;
pub mod editor;
pub mod exit;
pub mod fanout;
pub mod field;
pub mod files_view;
pub mod fix_dialog;
pub mod follow;
pub mod follow_up;
pub mod git_actions;
pub mod git_graph;
pub mod git_history;
pub mod git_summary;
pub mod git_view;
pub mod git_viewed;
pub mod glyph;
pub mod gutter;
pub mod highlight;
pub mod history;
pub mod icons;
pub mod ime;
pub mod inbox;
pub mod inspector;
pub mod jira;
pub mod jira_board;
pub mod keymap;
pub mod launch;
pub mod launcher;
pub mod lifecycle;
pub mod limits;
pub mod machine_dialog;
pub mod machine_notify;
pub mod machines;
pub mod markdown;
pub mod media;
pub mod meeting_float;
pub mod meeting_keywords;
pub mod meeting_view;
pub mod menu;
pub mod mk_install;
pub mod optimistic;
pub mod palette;
pub mod pane_text;
pub mod peek;
pub mod phone;
pub mod phone_dialog;
pub mod pick;
pub mod plan;
pub mod plan_dialog;
pub mod plus_row;
pub mod ports;
pub mod pr_view;
pub mod pressable;
pub mod preview;
pub mod preview_select;
pub mod prompt_picker;
pub mod prompts_page;
pub mod redraw;
pub mod review_view;
pub mod rich_copy;
pub mod router;
pub mod run;
pub mod run_setup;
pub mod schedule_dialog;
pub mod schedules;
pub mod scrollbar;
pub mod security_view;
pub mod settings_dialog;
pub mod sidebar;
pub mod slash_picker;
pub mod split;
pub mod status;
pub mod stt;
pub mod tabs;
pub mod task_dialog;
pub mod terminal;
pub mod text_box;
pub mod text_find;
pub mod theme;
pub mod theme_catalog;
pub mod theme_file;
pub mod thread_view;
pub mod thumbnail;
pub mod toast;
pub mod tools_view;
pub mod tsp;
pub mod tsp_picker;
pub mod turn;
pub mod turns_dialog;
pub mod ui_log;
pub mod undo_dialog;
pub mod update;
pub mod usage;
pub mod voice;
pub mod watches;
pub mod window_mode;
pub mod window_place;
pub mod workspace_menu;
pub mod worktree_dialog;
pub mod worktree_target;
pub mod wrap;
pub mod zed;
