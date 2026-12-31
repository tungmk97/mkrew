//! What the status tick moves outside the panes and the right panel: the running arc of a tab
//! or a sidebar row and the meeting clock of the title bar (ADR 0141). The window roots and the
//! sidebar observe it; a notify of it leaves every cached pane and panel as painted.

pub(crate) struct ChromeTick;
