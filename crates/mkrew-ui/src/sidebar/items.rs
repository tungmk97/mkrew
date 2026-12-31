//! The full sidebar as one flat list (ADR 0152): open workspaces with their rows, a divider,
//! then the collapsed and the empty ones. Pure; `shell/sidebar.rs` draws the items.

use std::collections::HashSet;

use ulid::Ulid;

use super::{Row, SessionRow, Sidebar, WorkspaceRow};
use crate::run;

/// What the icon of a session's row says.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RowStatus {
    /// Asks for input, or finished and not viewed since.
    NeedsYou,
    Working,
    /// Finished and viewed.
    Done,
    Idle,
}

impl RowStatus {
    /// The icon in words, for screen readers.
    pub fn label(self) -> &'static str {
        match self {
            Self::NeedsYou => "needs you",
            Self::Working => "working",
            Self::Done => "done",
            Self::Idle => "idle",
        }
    }
}

/// One row of the full sidebar.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum SidebarItem {
    WorkspaceHeader(WorkspaceRow),
    Session(SessionRow),
    /// The head of a workspace's run commands.
    Runs {
        project_id: Ulid,
        count: usize,
        folded: bool,
    },
    /// The `index`-th run command of an unfolded [`SidebarItem::Runs`].
    Run {
        project_id: Ulid,
        index: usize,
        row: run::Row,
    },
    /// Between the open workspaces and the rest.
    Divider,
    /// A workspace drawn as its header only; an empty one too, under an open `EmptyGroup`.
    CollapsedWorkspace(WorkspaceRow),
    EmptyGroup {
        count: usize,
        open: bool,
    },
}

impl SidebarItem {
    /// Names the item among those drawn, so the list keeps its place when others come and go.
    pub fn key(&self) -> String {
        match self {
            Self::WorkspaceHeader(row) => format!("open-{}", row.project_id),
            Self::Session(row) => format!("session-{}", row.session_id),
            Self::Runs { project_id, .. } => format!("runs-{project_id}"),
            Self::Run {
                project_id, row, ..
            } => format!("run-{project_id}-{}", row.name),
            Self::Divider => "divider".to_owned(),
            Self::CollapsedWorkspace(row) => format!("collapsed-{}", row.project_id),
            Self::EmptyGroup { .. } => "empty".to_owned(),
        }
    }
}

/// The rows of a view, sorted into the places the full sidebar draws them in.
#[derive(Debug, Clone, Default)]
pub struct Placed {
    /// Open workspaces, each followed by its sessions.
    open: Vec<Row>,
    collapsed: Vec<WorkspaceRow>,
    /// Workspaces of the "N empty workspaces" line ([`WorkspaceRow::parked`]).
    empty: Vec<WorkspaceRow>,
    filtering: bool,
}

impl Sidebar {
    /// Sorts `rows` ([`Sidebar::view`]) for the full sidebar while `active` is the shown
    /// workspace.
    pub fn place(&self, rows: Vec<Row>, active: Option<Ulid>) -> Placed {
        let filtering = self.filtering();
        let mut placed = Placed {
            filtering,
            ..Placed::default()
        };
        for row in rows {
            match row {
                Row::Workspace(row) if row.parked(active == Some(row.project_id), filtering) => {
                    placed.empty.push(row);
                }
                Row::Workspace(row) if !row.expanded => placed.collapsed.push(row),
                Row::NoSessions { .. } => {}
                row => placed.open.push(row),
            }
        }
        placed
    }
}

impl Placed {
    /// The workspaces and sessions from top to bottom (`empty_open`: the empty ones are
    /// listed): what ↑/↓ and Alt+1…9 walk.
    pub fn rows(self, empty_open: bool) -> Vec<Row> {
        let mut rows = self.open;
        rows.extend(self.collapsed.into_iter().map(Row::Workspace));
        if empty_open {
            rows.extend(self.empty.into_iter().map(Row::Workspace));
        }
        rows
    }

    /// The list as drawn. `runs` gives a workspace's run commands, `folded` the workspaces
    /// whose Runs row is closed. A filter lists sessions only.
    pub fn items(
        self,
        empty_open: bool,
        runs: impl Fn(Ulid) -> Vec<run::Row>,
        folded: &HashSet<Ulid>,
    ) -> Vec<SidebarItem> {
        let mut items = Vec::new();
        // Run commands close their workspace.
        let close =
            |items: &mut Vec<SidebarItem>, project: Option<Ulid>| {
                let Some(project_id) = project.filter(|_| !self.filtering) else {
                    return;
                };
                let rows = runs(project_id);
                if rows.is_empty() {
                    return;
                }
                let folded = folded.contains(&project_id);
                items.push(SidebarItem::Runs {
                    project_id,
                    count: rows.len(),
                    folded,
                });
                if !folded {
                    items.extend(rows.into_iter().enumerate().map(|(index, row)| {
                        SidebarItem::Run {
                            project_id,
                            index,
                            row,
                        }
                    }));
                }
            };
        let mut project = None;
        for row in self.open {
            match row {
                Row::Workspace(row) => {
                    close(&mut items, project.replace(row.project_id));
                    items.push(SidebarItem::WorkspaceHeader(row));
                }
                Row::Session(row) => items.push(SidebarItem::Session(row)),
                Row::NoSessions { .. } => {}
            }
        }
        close(&mut items, project);
        if !items.is_empty() && !(self.collapsed.is_empty() && self.empty.is_empty()) {
            items.push(SidebarItem::Divider);
        }
        items.extend((self.collapsed.into_iter()).map(SidebarItem::CollapsedWorkspace));
        if !self.empty.is_empty() {
            items.push(SidebarItem::EmptyGroup {
                count: self.empty.len(),
                open: empty_open,
            });
            if empty_open {
                items.extend(self.empty.into_iter().map(SidebarItem::CollapsedWorkspace));
            }
        }
        items
    }
}
