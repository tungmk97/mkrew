//! The body of a database pane (ADR 0123).

use mkrew_ui::db_view::ConnState;

use crate::*;

impl Shell {
    /// The pane's body: what it is doing with its connection (Task 11 replaces this with the
    /// header, the Browse toolbar, the grid and the footer).
    pub(crate) fn render_db_pane(
        &self,
        _project_id: Ulid,
        id: Ulid,
        _is_focused: bool,
        theme: &Theme,
        _window: &Window,
        _cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let name = self.db_title(id);
        let ui = self.dbs.get(&id);
        let sentence = match ui.map(|ui| &ui.model.conn) {
            None | Some(ConnState::Connecting) => format!("Connecting to {name}…"),
            Some(ConnState::NeedsPassword) => format!("Enter the password for {name}."),
            Some(ConnState::Removed) => "Connection removed.".to_owned(),
            Some(ConnState::Failed(message)) => message.clone(),
            Some(ConnState::Ready) => match ui.and_then(|ui| ui.model.table.as_ref()) {
                Some(table) => table.name.clone(),
                None => "No tables in this database.".to_owned(),
            },
        };
        empty_state(theme, None, Some("Database"), sentence.into(), None)
            .size_full()
            .into_any_element()
    }
}
