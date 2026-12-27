# Title badge and tab groups Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Show the keyword of a title as a status-colored badge, and let tabs be put in named, colored, collapsible groups.

**Architecture:** A tab carries its whole group value (`TerminalTab.group`), so there is no second list to load or keep in step. One request, `tab.arrange`, writes positions and groups in one transaction. The UI decides every move in a pure model (`tabs/groups.rs`), and the shell only draws it and sends the result.

**Tech Stack:** Rust, GPUI, rusqlite, serde.

**Spec:** `docs/superpowers/specs/2026-12-27-title-badge-tab-groups-design.md`

## Global Constraints

- Never run `cargo build`, `cargo check`, `cargo clippy` or `cargo test` on this machine: drive C: is almost full and the user said no build and no test run. Only `cargo fmt --all` runs here.
- Every "Check" step that names CI is done once, in Task 6, and only if the user approved the push.
- Work in `.worktrees/tab-groups` on branch `feat/tab-groups`. Commit only your own hunks. No push, merge or release without the user's approval.
- Protocol 75, ADR 0139, migration `0029_tab_group.sql`. Check all three against every branch again before the merge.
- Colors, spacing, radius and font sizes come from `theme.rs`. No literals in components.
- Hover, active and pointer styles only through `.pressable*` and `.on_press`.
- No `unwrap` or `expect` outside tests. Plain dash, never an em dash.
- Commit author `tungnv975@gmail.com`, Conventional Commits, no co-author line.

## Review Focus

1. A tab whose group is collapsed and that is not the active one must never be a landing place for a drop from another window: slots count drawn chips only (test in Task 3).
2. Closing the active tab beside a collapsed group should show a visible tab, not one inside the collapsed group (test in Task 3).
3. A tab dropped on the edge of a group without changing its place must still join or leave it (test in Task 3).
4. Unpinning a tab whose old position is now inside a group must not split the group (test in Task 1).
5. Titles with non-ASCII text, such as `SỬA: lỗi`, must stay plain text and must not panic on a byte boundary (test in Task 2).

---

### Task 1: `tab.arrange` in the protocol, store and daemon

**Files:**
- Create: `crates/mkrew-store/migrations/0029_tab_group.sql`
- Modify: `crates/mkrew-protocol/src/lib.rs:25`, `crates/mkrew-protocol/src/message.rs`, `crates/mkrew-store/src/lib.rs`, `crates/mkrew-daemon/src/server.rs`
- Modify (new field in literals): `crates/mkrew-daemon/src/server/fork.rs:183`, `crates/mkrew-daemon/tests/daemon/task_runs.rs:49`, `crates/mkrew-ui/src/documents/tests.rs:1023`, `crates/mkrew-ui/src/tabs/tests.rs:7`
- Test: `crates/mkrew-protocol/src/message/tests.rs`, `crates/mkrew-store/src/tests.rs`, `crates/mkrew-daemon/tests/daemon/tabs_tasks.rs`

**Interfaces:**
- Produces: `TabGroup { id: Ulid, name: String, color: Option<String>, collapsed: bool }`, `TerminalTab.group: Option<TabGroup>`, `TabPlace { tab_id, position, group }`, `TabArrangeParams { project_id, tabs: Vec<TabPlace> }`, `Request::TabArrange`, `Store::arrange_tabs(&self, Ulid, &[TabPlace]) -> Result<Vec<TerminalTab>>`.
- `tab.move` stays until Task 3, so that the UI compiles after this task.

- [ ] **Step 1: Write the tests**

`message/tests.rs`: import `TabArrangeParams`, `TabGroup`, `TabPlace`; add to the request list:

```rust
        Request::TabArrange(TabArrangeParams {
            project_id: sid(),
            tabs: vec![TabPlace {
                tab_id: sid(),
                position: 1.5,
                group: Some(TabGroup {
                    id: sid(),
                    name: "Backend".into(),
                    color: Some("teal".into()),
                    collapsed: true,
                }),
            }],
        }),
```

and a test:

```rust
#[test]
fn a_tab_without_a_group_field_still_loads() {
    let tab: TerminalTab = serde_json::from_value(json!({
        "id": sid(), "project_id": sid(), "title": "T", "position": 1.0, "layout": null
    }))
    .unwrap();
    assert_eq!(tab.group, None);
}
```

`mkrew-store/src/tests.rs`: import `TabGroup`, `TabPlace` from `mkrew_protocol`.

```rust
fn group(name: &str) -> TabGroup {
    TabGroup {
        id: Ulid::new(),
        name: name.into(),
        color: Some("teal".into()),
        collapsed: false,
    }
}

fn place(tab: &TerminalTab, position: f64, group: Option<&TabGroup>) -> TabPlace {
    TabPlace {
        tab_id: tab.id,
        position,
        group: group.cloned(),
    }
}

#[test]
fn arranged_tabs_share_one_group_value_and_persist() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap().id;
    let a = store.create_tab(project, "a", None).unwrap();
    let b = store.create_tab(project, "b", None).unwrap();
    let mut api = group("api");
    let changed = store
        .arrange_tabs(project, &[place(&a, 0.0, Some(&api)), place(&b, 1.0, Some(&api))])
        .unwrap();
    assert_eq!(changed.len(), 2);

    // Renaming through one tab renames the group on every tab of it.
    api.name = "backend".into();
    let changed = store
        .arrange_tabs(project, &[place(&a, 0.0, Some(&api))])
        .unwrap();
    assert_eq!(changed.len(), 2);
    drop(store);
    let tabs = open(&dir).list_tabs(project).unwrap();
    assert!(tabs.iter().all(|tab| tab.group.as_ref() == Some(&api)));
}

#[test]
fn a_refused_arrange_writes_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap().id;
    let a = store.create_tab(project, "a", None).unwrap();
    let pinned = store.create_tab(project, "p", None).unwrap();
    store.set_tab_pinned(pinned.id, true).unwrap();
    let before = store.list_tabs(project).unwrap();

    let api = group("api");
    let odd = TabGroup {
        color: Some("mauve".into()),
        ..group("odd")
    };
    let mut stranger = a.clone();
    stranger.id = Ulid::new();
    for second in [
        place(&pinned, 1.0, Some(&api)),
        place(&stranger, 1.0, None),
        place(&a, 1.0, Some(&odd)),
    ] {
        let sent = [place(&a, 9.0, None), second];
        assert!(matches!(
            store.arrange_tabs(project, &sent),
            Err(StoreError::TabPlace(_))
        ));
    }
    assert_eq!(store.list_tabs(project).unwrap(), before);
}

#[test]
fn new_and_unpinned_tabs_keep_groups_whole() {
    let dir = tempfile::tempdir().unwrap();
    let store = open(&dir);
    let project = store.add_project(dir.path(), None).unwrap().id;
    let [a, b, c] = ["a", "b", "c"].map(|t| store.create_tab(project, t, None).unwrap());
    let api = group("api");
    // The strip: a and c in the group (0 and 2), b pinned with its old position 1 between.
    store.set_tab_pinned(b.id, true).unwrap();
    store
        .arrange_tabs(project, &[place(&a, 0.0, Some(&api)), place(&c, 2.0, Some(&api))])
        .unwrap();

    let inside = store.create_tab(project, "in", Some(0.5)).unwrap();
    assert_eq!(inside.group, Some(api.clone()));
    let after = store.create_tab(project, "after", None).unwrap();
    assert_eq!(after.group, None);

    let unpinned = store.set_tab_pinned(b.id, false).unwrap();
    assert_eq!(unpinned.group, None);
    assert!(unpinned.position > 2.0 && unpinned.position < after.position);

    // Pinning takes a tab out of its group; unpinning one that is not pinned changes nothing.
    assert_eq!(store.set_tab_pinned(c.id, true).unwrap().group, None);
    assert_eq!(store.set_tab_pinned(a.id, false).unwrap().group, Some(api));
}

#[test]
fn migration_0029_keeps_the_tabs_of_a_populated_database() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("mkrew.db");
    let [project, tab] = [Ulid::new(), Ulid::new()];
    {
        let conn = Connection::open(&path).unwrap();
        for sql in &MIGRATIONS[..28] {
            conn.execute_batch(sql).unwrap();
        }
        conn.pragma_update(None, "user_version", 28).unwrap();
        conn.execute(
            "INSERT INTO project (id, name, path, created_at) VALUES (?1, 'old', '/old', 0)",
            [project.to_string()],
        )
        .unwrap();
        conn.execute(
            "INSERT INTO terminal_tab (id, project_id, title, position, layout)
             VALUES (?1, ?2, 'T', 0, 'null')",
            [tab.to_string(), project.to_string()],
        )
        .unwrap();
    }
    let store = Store::open(&path).unwrap();
    assert_eq!(store.get_tab(tab).unwrap().group, None);
    // A value that cannot be read is no group, not a lost tab.
    store
        .conn
        .execute("UPDATE terminal_tab SET tab_group = 'nonsense'", [])
        .unwrap();
    assert_eq!(store.get_tab(tab).unwrap().group, None);
}
```

`tabs_tasks.rs`: replace the `Request::TabMove` call with

```rust
    let moved: Vec<TerminalTab> = client
        .call(Request::TabArrange(TabArrangeParams {
            project_id: project.id,
            tabs: vec![TabPlace {
                tab_id: renamed.id,
                position: second.position + 0.5,
                group: None,
            }],
        }))
        .into_result()
        .unwrap();
    client.wait_event(&Event::TabUpdated(moved[0].clone()));
```

and in `tests/daemon/main.rs` import `TabArrangeParams, TabPlace` instead of `TabMoveParams`.

- [ ] **Step 2: Protocol**

`PROTOCOL_VERSION` becomes `75`. In `message.rs`, after `TabPin` in `Request`:

```rust
    /// Moves tabs and sets their groups, all or nothing (ADR 0139). Returns the changed
    /// [`TerminalTab`]s, each also broadcast as `tab.updated`.
    #[serde(rename = "tab.arrange")]
    TabArrange(TabArrangeParams),
```

After `TabPinParams`:

```rust
/// `tab.arrange`.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabArrangeParams {
    pub project_id: Ulid,
    pub tabs: Vec<TabPlace>,
}

/// Where a tab goes and the group it is in there (`None`: no group).
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct TabPlace {
    pub tab_id: Ulid,
    pub position: f64,
    #[serde(default)]
    pub group: Option<TabGroup>,
}

/// A group of tabs (SPEC §10). Every tab of the group carries the same value; a group without
/// tabs does not exist.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TabGroup {
    pub id: Ulid,
    /// May be blank.
    pub name: String,
    /// One of [`WORKSPACE_COLORS`]; `None` = gray.
    #[serde(default)]
    pub color: Option<String>,
    #[serde(default)]
    pub collapsed: bool,
}
```

At the end of `TerminalTab`:

```rust
    /// The group the tab is in; never set on a pinned tab.
    #[serde(default)]
    pub group: Option<TabGroup>,
```

Add `group: None,` to every full `TerminalTab { .. }` literal listed in Files and in `message/tests.rs:806`.

- [ ] **Step 3: Store**

`0029_tab_group.sql`:

```sql
-- SPEC §5, ADR 0139: the tab's group as JSON {id, name, color, collapsed}; NULL = no group.
ALTER TABLE terminal_tab ADD COLUMN tab_group TEXT;
```

Append its `include_str!` to `MIGRATIONS`. In `lib.rs`:

- both tab SELECTs read `id, project_id, title, position, layout, pinned, tab_group`;
- `RawTab` gains `group: Option<String>` read with `row.get(6)?`;
- `into_tab` gains

```rust
            group: self.group.and_then(|json| {
                serde_json::from_str(&json)
                    .inspect_err(|e| tracing::warn!("tab group ignored: {e}"))
                    .ok()
            }),
```

- `StoreError` gains

```rust
    #[error("cannot arrange the tabs: {0}")]
    TabPlace(&'static str),
```

Free functions:

```rust
/// The group an unpinned tab at `position` would split: the tabs right before and after it are
/// both in that group.
fn group_at(tabs: &[TerminalTab], position: f64) -> Option<&TabGroup> {
    let others = || tabs.iter().filter(|tab| !tab.pinned);
    let before = others()
        .filter(|tab| tab.position < position)
        .max_by(|a, b| a.position.total_cmp(&b.position))?;
    let after = others()
        .filter(|tab| tab.position > position)
        .min_by(|a, b| a.position.total_cmp(&b.position))?;
    let group = before.group.as_ref()?;
    (after.group.as_ref()?.id == group.id).then_some(group)
}

/// `position`, or right after the group it would split.
fn outside_groups(tabs: &[TerminalTab], position: f64) -> f64 {
    let Some(group) = group_at(tabs, position) else {
        return position;
    };
    let last = (tabs.iter())
        .filter(|tab| tab.group.as_ref().is_some_and(|g| g.id == group.id))
        .map(|tab| tab.position)
        .fold(position, f64::max);
    let next = (tabs.iter())
        .filter(|tab| !tab.pinned && tab.position > last)
        .map(|tab| tab.position)
        .min_by(f64::total_cmp);
    next.map_or(last + 1.0, |next| f64::midpoint(last, next))
}

fn group_json(group: Option<&TabGroup>) -> Option<String> {
    group.map(|group| serde_json::json!(group).to_string())
}
```

`create_tab`: before building the tab,

```rust
        let group = group_at(&self.list_tabs(project_id)?, position).cloned();
```

put `group` in the struct and insert it as `tab_group` (`?5`, `group_json(tab.group.as_ref())`).

Replace `set_tab_pinned`:

```rust
    /// Pins or unpins the tab. A pinned tab is in no group. `position` stays, so unpinning puts
    /// the tab back in place, or right after a group formed around that place meanwhile.
    pub fn set_tab_pinned(&self, id: Ulid, pinned: bool) -> Result<TerminalTab> {
        let tab = self.get_tab(id)?;
        if tab.pinned == pinned {
            return Ok(tab);
        }
        let position = if pinned {
            tab.position
        } else {
            outside_groups(&self.list_tabs(tab.project_id)?, tab.position)
        };
        self.conn.execute(
            "UPDATE terminal_tab SET pinned = ?2, position = ?3, tab_group = NULL WHERE id = ?1",
            params![id.to_string(), pinned, position],
        )?;
        self.get_tab(id)
    }

    /// Moves tabs of a project and sets their groups, all or nothing. A group's name, color and
    /// collapsed flag go to every tab that is in it. Returns the tabs that changed.
    pub fn arrange_tabs(&self, project_id: Ulid, places: &[TabPlace]) -> Result<Vec<TerminalTab>> {
        let before = self.list_tabs(project_id)?;
        let mut after = before.clone();
        for place in places {
            let tab = (after.iter_mut().find(|tab| tab.id == place.tab_id))
                .ok_or(StoreError::TabPlace("a tab is not in this workspace"))?;
            if let Some(group) = &place.group {
                if tab.pinned {
                    return Err(StoreError::TabPlace("a pinned tab cannot be in a group"));
                }
                let known = |color: &String| WORKSPACE_COLORS.contains(&color.as_str());
                if !group.color.as_ref().is_none_or(known) {
                    return Err(StoreError::TabPlace("unknown group color"));
                }
            }
            tab.position = place.position;
            tab.group.clone_from(&place.group);
        }
        for group in places.iter().filter_map(|place| place.group.as_ref()) {
            for held in after.iter_mut().filter_map(|tab| tab.group.as_mut()) {
                if held.id == group.id {
                    held.clone_from(group);
                }
            }
        }
        let changed: Vec<TerminalTab> = (after.into_iter().zip(&before))
            .filter(|(tab, old)| tab != *old)
            .map(|(tab, _)| tab)
            .collect();
        let tx = self.conn.unchecked_transaction()?;
        for tab in &changed {
            tx.execute(
                "UPDATE terminal_tab SET position = ?2, tab_group = ?3 WHERE id = ?1",
                params![
                    tab.id.to_string(),
                    tab.position,
                    group_json(tab.group.as_ref())
                ],
            )?;
        }
        tx.commit()?;
        Ok(changed)
    }
```

- [ ] **Step 4: Daemon**

`server.rs`, after `Request::TabPin`:

```rust
            Request::TabArrange(params) => {
                let tabs = self.store().arrange_tabs(params.project_id, &params.tabs);
                for tab in tabs.iter().flatten() {
                    let _ = self.hub.events.send(Event::TabUpdated(tab.clone()));
                }
                (store_outcome(tabs), After::Continue)
            }
```

In `store_outcome`, add `StoreError::TabPlace(_)` to the `ErrorCode::InvalidRequest` arm. `grep -rn "StoreError::NotADirectory" crates` finds any other exhaustive match; add the variant there too.

- [ ] **Step 5: Format, read the diff, commit**

Run: `cargo fmt --all`. Check (CI): `cargo test -p mkrew-protocol -p mkrew-store`, `cargo test -p mkrew-daemon --test daemon tabs`.
Commit: `feat(daemon): tab.arrange moves tabs and keeps their groups`

---

### Task 2: Title badge

**Files:**
- Modify: `crates/mkrew-ui/src/history.rs` (after `title`), `crates/mkrew-ui/src/shell/widgets.rs` (after `tinted_chip`), `crates/mkrew-ui/src/shell/pane_render.rs` (`tab_chip`), `crates/mkrew-ui/src/shell/sidebar.rs` (`session_row`)
- Test: `crates/mkrew-ui/src/history.rs` tests module

**Interfaces:**
- Produces: `history::title_badge(&str) -> Option<(&str, &str)>`, `widgets::keyword_badge(&str, u32, &Theme) -> Div`, `Shell::pane_label` (used by Task 4).

- [ ] **Step 1: Write the test**

```rust
    #[test]
    fn only_an_upper_case_keyword_becomes_a_badge() {
        assert_eq!(
            title_badge("USAGE: Brainstorm the pane"),
            Some(("USAGE", "Brainstorm the pane"))
        );
        assert_eq!(title_badge("FIX-2:  a: b"), Some(("FIX-2", "a: b")));
        assert_eq!(title_badge("ABCDEFGHIJKL: x"), Some(("ABCDEFGHIJKL", "x")));
        for plain in [
            "Fix: login",
            "http://localhost",
            "USAGE:",
            "USAGE:  ",
            "USAGE:now",
            "A: b",
            "2X: b",
            "ABCDEFGHIJKLM: x",
            "TWO WORDS: x",
            "SỬA: lỗi",
            "",
        ] {
            assert_eq!(title_badge(plain), None, "{plain}");
        }
    }
```

- [ ] **Step 2: The split**

```rust
/// The keyword that leads a title and the rest, for `KEYWORD: rest`: 2 to 12 of `A-Z`, `0-9`,
/// `-` and `_`, a letter first. `None`: the title is drawn as it is.
pub fn title_badge(title: &str) -> Option<(&str, &str)> {
    let (keyword, rest) = title.split_once(": ")?;
    let rest = rest.trim();
    let fits = (2..=12).contains(&keyword.len())
        && keyword.starts_with(|c: char| c.is_ascii_uppercase())
        && (keyword.bytes())
            .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || matches!(b, b'-' | b'_'));
    (fits && !rest.is_empty()).then_some((keyword, rest))
}
```

- [ ] **Step 3: The widget**

```rust
/// The keyword of a title (`history::title_badge`), in the color of the agent's status. The
/// label is `text`: a status color is too light on its own tint. Gives way after the title.
pub(crate) fn keyword_badge(keyword: &str, color: u32, theme: &Theme) -> gpui::Div {
    div()
        .flex_shrink_1()
        .min_w_0()
        .px(px(space::XS))
        .rounded(px(radius::SMALL))
        .bg(theme.tint(color))
        .border(px(theme::BORDER_WIDTH))
        .border_color(rgb(color))
        .text_size(font_size::META)
        .font_weight(FontWeight(weight::MEDIUM))
        .text_color(rgb(theme.text))
        .truncate()
        .child(keyword.to_owned())
}
```

- [ ] **Step 4: Tab chips**

`render_tab_area` and `tab_chip` hold the same chain of labels. Move the part before `session_label` into one method and use it in both:

```rust
    /// What a pane that is not a session calls its tab: a file, the diff, a page, a database, a
    /// meeting, E2E or a finding. `None`: the session's title or the tab's own name.
    pub(crate) fn pane_label<'a>(
        &'a self,
        tab: &Tab,
        file: Option<&'a FileLabel>,
    ) -> Option<&'a str> {
        file.map(|file| file.name.as_str())
            .or_else(|| diff_label(tab))
            .or_else(|| {
                web_label(tab)
                    .and_then(|id| self.browsers.get(&id))
                    .map(|b| b.page.label())
            })
            .or_else(|| db_label(tab).map(|id| self.db_title(id)))
            .or_else(|| meeting_label(tab).map(|id| self.meeting_title(id)))
            .or_else(|| e2e_label(tab).map(|_| "E2E"))
            .or_else(|| finding_label(tab))
    }
```

Import `FileLabel` in `main.rs`. In `tab_chip`:

```rust
        let pane_label = self.pane_label(tab, file.as_ref());
        let label = pane_label.or_else(|| session_label(tab, self.sidebar.sessions()));
```

After `let title = label.unwrap_or(&tab.title);`:

```rust
        // Only a session's title or the user's own name has a keyword, never a file or a page.
        let badge = (pane_label.is_none())
            .then(|| history::title_badge(title))
            .flatten();
        let badge_color = match icons.status {
            Some(TabStatus::Working) => theme.status_working,
            Some(TabStatus::NeedsInput) => theme.status_needs_input,
            Some(TabStatus::Finished(_)) => theme.status_done,
            None => theme.text_subtle,
        };
        let shown_title = badge.map_or(title, |(_, rest)| rest);
```

Add `.children(badge.map(|(keyword, _)| keyword_badge(keyword, badge_color, theme)))` right before the title `div`, and draw `shown_title` there instead of `title`. The tooltip keeps `title`.

- [ ] **Step 5: Sidebar rows**

In `session_row`, after `name`:

```rust
    // A terminal row starts with its shell's name: no keyword there.
    let badge = (!row.shell)
        .then(|| history::title_badge(&name))
        .flatten()
        .map(|(keyword, rest)| (keyword.to_owned(), rest.to_owned()));
    let badge_color = match mark {
        Some(SessionState::Working) => theme.status_working,
        Some(SessionState::NeedsInput) => theme.status_needs_input,
        _ if unseen => theme.status_done,
        _ => theme.text_subtle,
    };
    let (keyword, name) = match badge {
        Some((keyword, rest)) => (Some(keyword), rest),
        None => (None, name),
    };
```

Replace the title `div` (the first child of the `flex_col`) with a row:

```rust
                    div()
                        .flex()
                        .items_center()
                        .gap(px(space::XS))
                        .children(
                            keyword.map(|keyword| keyword_badge(&keyword, badge_color, theme)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .truncate()
                                .text_size(font_size::BODY)
                                .when(selected || unseen, |el| {
                                    el.font_weight(FontWeight(if unseen {
                                        weight::SEMIBOLD
                                    } else {
                                        weight::MEDIUM
                                    }))
                                })
                                .child(name),
                        ),
```

- [ ] **Step 6: Format, read the diff, commit**

Check (CI): `cargo test -p mkrew-ui history`. Commit: `feat(ui): title keyword as a badge in the status color`

---

### Task 3: Group model, and the end of `tab.move`

**Files:**
- Create: `crates/mkrew-ui/src/tabs/groups.rs`
- Modify: `crates/mkrew-ui/src/tabs.rs`, `optimistic.rs`, `shell/reorder.rs`, `shell/detached_actions.rs`, `shell/tear_off.rs`, `shell/pane_drop.rs`, `shell/tabs.rs:536`
- Modify (remove `tab.move`): `crates/mkrew-protocol/src/message.rs` and its tests, `crates/mkrew-store/src/lib.rs` and its tests, `crates/mkrew-daemon/src/server.rs`
- Test: `crates/mkrew-ui/src/tabs/groups.rs`, `crates/mkrew-ui/src/tabs/tests.rs`

**Interfaces:**
- Consumes: Task 1 types.
- Produces, all on `Tabs`: `strip(pinned) -> Vec<StripItem<'_>>`, `strip_tab(pinned, index) -> Option<&Tab>`, `folded(&Tab) -> bool`, `groups() -> Vec<&TabGroup>`, `group_tabs(Ulid) -> Vec<Ulid>`, `new_group(Ulid) -> Option<(Ulid, TabArrangeParams)>`, `join_group(Ulid, Ulid)`, `leave_group(Ulid)`, `edit_group(Ulid, impl Fn(&mut TabGroup))`, `ungroup(Ulid)`, `drop_item(bool, usize, usize, bool)`, `settle(bool, usize, usize, bool, impl Fn(&Tab) -> bool) -> (usize, bool)`, each move returning `Option<TabArrangeParams>`; `Tab::group() -> Option<&TabGroup>`; free `most_urgent(impl Iterator<Item = TabStatus>) -> Option<TabStatus>`; `Edit::TabPlace(Ulid, f64, Option<TabGroup>)`; `Shell::arrange_tabs(TabArrangeParams, &'static str, &mut Window, &mut Context<Self>)`.

- [ ] **Step 1: Write the model tests** (at the end of `groups.rs`)

```rust
#[cfg(test)]
mod tests {
    use super::*;
    use mkrew_protocol::TerminalTab;

    /// Unpinned tabs `a`, `b`, .. at 1, 2, ..; each digit is a group, `-` is none.
    fn tabs(groups: &str) -> (Tabs, Vec<Ulid>) {
        let project = Ulid::new();
        let known: Vec<Ulid> = (0..10).map(|_| Ulid::new()).collect();
        let wires: Vec<TerminalTab> = (groups.chars().zip('a'..).zip(1..))
            .map(|((mark, name), at)| TerminalTab {
                id: Ulid::new(),
                project_id: project,
                title: name.to_string(),
                position: f64::from(at),
                layout: serde_json::Value::Null,
                pinned: false,
                group: mark.to_digit(10).map(|n| TabGroup {
                    id: known[n as usize],
                    name: n.to_string(),
                    color: None,
                    collapsed: false,
                }),
            })
            .collect();
        let ids = wires.iter().map(|wire| wire.id).collect();
        let mut tabs = Tabs::new(project);
        tabs.load(wires);
        (tabs, ids)
    }

    /// The strip as text: `a[0]` is tab a in group 0.
    fn shown(tabs: &Tabs) -> String {
        let one = |tab: &Tab| match tab.group() {
            Some(group) => format!("{}[{}]", tab.title, group.name),
            None => tab.title.clone(),
        };
        tabs.tabs().iter().map(one).collect::<Vec<_>>().join(" ")
    }

    fn send(tabs: &mut Tabs, sent: Option<TabArrangeParams>) {
        for place in sent.expect("something moves").tabs {
            tabs.swap(Edit::TabPlace(place.tab_id, place.position, place.group));
        }
    }

    fn collapse(tabs: &mut Tabs, group: Ulid) {
        let sent = tabs.edit_group(group, |group| group.collapsed = true);
        send(tabs, sent);
    }

    /// The strip index of a tab, labels counted.
    fn at(tabs: &Tabs, id: Ulid) -> usize {
        (tabs.strip(false).iter())
            .position(|item| matches!(item, StripItem::Tab(tab) if tab.id == id))
            .unwrap()
    }

    fn label(tabs: &Tabs, group: Ulid) -> usize {
        (tabs.strip(false).iter())
            .position(|item| matches!(item, StripItem::Label(held) if held.id == group))
            .unwrap()
    }

    fn drop(tabs: &mut Tabs, from: usize, target: usize, after: bool) {
        let sent = tabs.drop_item(false, from, target, after);
        send(tabs, sent);
    }

    #[test]
    fn the_tab_under_the_pointer_decides_the_group() {
        let (mut tabs, [a, b, c, d]) = four("-00-");
        let (from, to) = (at(&tabs, a), at(&tabs, b));
        drop(&mut tabs, from, to, true);
        assert_eq!(shown(&tabs), "b[0] a[0] c[0] d");
        // The same gap, but now beside the ungrouped tab: it leaves.
        let (from, to) = (at(&tabs, c), at(&tabs, d));
        drop(&mut tabs, from, to, false);
        assert_eq!(shown(&tabs), "b[0] a[0] c d");
        // Back in without moving; then nothing is left to change.
        let (from, to) = (at(&tabs, c), at(&tabs, a));
        drop(&mut tabs, from, to, true);
        assert_eq!(shown(&tabs), "b[0] a[0] c[0] d");
        assert_eq!(tabs.drop_item(false, from, to, true), None);
        assert_eq!(tabs.drop_item(false, from, from, true), None);
    }

    fn four(groups: &str) -> (Tabs, [Ulid; 4]) {
        let (tabs, ids) = tabs(groups);
        (tabs, ids.try_into().unwrap())
    }

    #[test]
    fn a_label_takes_a_tab_before_the_group_or_first_in_it() {
        let (mut tabs, [_, b, _, d]) = four("-00-");
        let group = tabs.tab(b).unwrap().group().unwrap().id;
        let (from, to) = (at(&tabs, d), label(&tabs, group));
        drop(&mut tabs, from, to, true);
        assert_eq!(shown(&tabs), "a d[0] b[0] c[0]");
        let (from, to) = (at(&tabs, d), label(&tabs, group));
        drop(&mut tabs, from, to, false);
        assert_eq!(shown(&tabs), "a d b[0] c[0]");
    }

    #[test]
    fn a_dragged_label_takes_its_group_and_never_splits_another() {
        let (mut tabs, [a, b, c, d]) = four("0011");
        let first = tabs.tab(a).unwrap().group().unwrap().id;
        let second = tabs.tab(c).unwrap().group().unwrap().id;
        let from = label(&tabs, first);
        let all = |_: &Tab| true;
        // Over the first half of group 1: before it, which is where group 0 is already.
        assert_eq!(
            tabs.settle(false, from, label(&tabs, second), false, all),
            (label(&tabs, second), false)
        );
        assert_eq!(tabs.drop_item(false, from, label(&tabs, second), false), None);
        let (to, after) = tabs.settle(false, from, at(&tabs, d), true, all);
        assert_eq!((to, after), (at(&tabs, d), true));
        drop(&mut tabs, from, to, after);
        assert_eq!(shown(&tabs), "c[1] d[1] a[0] b[0]");
        // Over its own tabs nothing is marked.
        let from = label(&tabs, first);
        assert_eq!(tabs.settle(false, from, at(&tabs, b), true, all), (from, false));
    }

    #[test]
    fn a_collapsed_group_shows_only_the_active_tab() {
        let (mut tabs, [a, b, c, d]) = four("-00-");
        let group = tabs.tab(b).unwrap().group().unwrap().id;
        tabs.activate(b);
        collapse(&mut tabs, group);
        let folded = |tabs: &Tabs| -> Vec<Ulid> {
            (tabs.tabs().iter())
                .filter(|tab| tabs.folded(tab))
                .map(|tab| tab.id)
                .collect()
        };
        assert_eq!(folded(&tabs), [c]);
        tabs.activate_offset(1, |_| false);
        assert_eq!(tabs.active().unwrap().id, d);
        assert_eq!(folded(&tabs), [b, c]);
        tabs.activate_offset(-1, |_| false);
        assert_eq!(tabs.active().unwrap().id, a);
        assert!(tabs.activate_nth(1, |_| false));
        assert_eq!(tabs.active().unwrap().id, d);
        // Closing it shows a tab that is on the strip.
        tabs.remove(d);
        assert_eq!(tabs.active().unwrap().id, a);
    }

    #[test]
    fn move_left_and_right_enter_and_leave_a_group() {
        let (mut tabs, [a, ..]) = four("-00-");
        tabs.activate(a);
        for want in [
            "a[0] b[0] c[0] d",
            "b[0] a[0] c[0] d",
            "b[0] c[0] a[0] d",
            "b[0] c[0] a d",
            "b[0] c[0] d a",
        ] {
            let sent = tabs.move_active(1, |_| false);
            send(&mut tabs, sent);
            assert_eq!(shown(&tabs), want);
        }
        assert_eq!(tabs.move_active(1, |_| false), None);
    }

    #[test]
    fn a_group_is_made_joined_left_and_dissolved() {
        let (mut tabs, [a, b, c, d]) = four("----");
        let (group, sent) = tabs.new_group(b).unwrap();
        send(&mut tabs, Some(sent));
        assert_eq!(tabs.groups()[0].color.as_deref(), Some(WORKSPACE_COLORS[0]));
        let sent = tabs.join_group(d, group);
        send(&mut tabs, sent);
        assert_eq!(tabs.group_tabs(group), [b, d]);
        assert_eq!(tabs.join_group(d, group), None);
        // The next group gets another color.
        let (other, sent) = tabs.new_group(a).unwrap();
        send(&mut tabs, Some(sent));
        assert_eq!(
            tabs.tab(a).unwrap().group().unwrap().color.as_deref(),
            Some(WORKSPACE_COLORS[1])
        );
        assert_eq!(tabs.group_tabs(other), [a]);
        let sent = tabs.leave_group(b);
        send(&mut tabs, sent);
        let order: Vec<Ulid> = tabs.tabs().iter().map(|tab| tab.id).collect();
        assert_eq!(order, [a, d, b, c]);
        let sent = tabs.ungroup(group);
        send(&mut tabs, sent);
        assert_eq!(tabs.group_tabs(group), Vec::<Ulid>::new());
        assert_eq!(tabs.leave_group(c), None);
    }

    #[test]
    fn a_drop_from_another_window_joins_only_between_two_tabs_of_a_group() {
        let (mut tabs, [a, b, c, d]) = four("-00-");
        let sent = tabs.move_tab_before(a, Some(c));
        send(&mut tabs, sent);
        assert_eq!(shown(&tabs), "b[0] a[0] c[0] d");
        let sent = tabs.move_tab_before(a, Some(b));
        send(&mut tabs, sent);
        assert_eq!(shown(&tabs), "a b[0] c[0] d");
        let sent = tabs.move_tab_before(a, Some(d));
        send(&mut tabs, sent);
        assert_eq!(shown(&tabs), "b[0] c[0] a d");
    }

    #[test]
    fn the_most_urgent_status_wins() {
        let id = Ulid::new();
        let all = [
            TabStatus::Working,
            TabStatus::Finished(id),
            TabStatus::NeedsInput,
        ];
        assert_eq!(most_urgent(all.into_iter()), Some(TabStatus::NeedsInput));
        assert_eq!(
            most_urgent(all[..2].iter().copied()),
            Some(TabStatus::Finished(id))
        );
        assert_eq!(most_urgent(std::iter::empty()), None);
    }
}
```

- [ ] **Step 2: The model** (top of `groups.rs`; in `tabs.rs` add `mod groups;` and `pub use groups::{StripItem, most_urgent};`)

```rust
//! Tab groups and every move along the strip (SPEC §10, ADR 0139). Pure: each move returns the
//! `tab.arrange` to send. A group's tabs sit side by side; the group's value is on each of them.

use mkrew_protocol::{TabArrangeParams, TabGroup, TabPlace, WORKSPACE_COLORS};
use ulid::Ulid;

use super::{Tab, TabStatus, Tabs};

/// One thing on the strip: a group's label (before its first tab) or a tab.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum StripItem<'a> {
    Label(&'a TabGroup),
    Tab(&'a Tab),
}

impl<'a> StripItem<'a> {
    fn group(self) -> Option<&'a TabGroup> {
        match self {
            StripItem::Label(group) => Some(group),
            StripItem::Tab(tab) => tab.group(),
        }
    }
}

/// What a collapsed group's label says of the tabs it hides: needs input, finished, working.
pub fn most_urgent(statuses: impl Iterator<Item = TabStatus>) -> Option<TabStatus> {
    statuses.min_by_key(|status| match status {
        TabStatus::NeedsInput => 0,
        TabStatus::Finished(_) => 1,
        TabStatus::Working => 2,
    })
}

impl Tab {
    /// The group the tab is in; a pinned tab is in none.
    pub fn group(&self) -> Option<&TabGroup> {
        self.group.as_ref().filter(|_| !self.pinned)
    }

    fn in_group(&self, group: Ulid) -> bool {
        self.group().is_some_and(|held| held.id == group)
    }
}

impl Tabs {
    fn row(&self, pinned: bool) -> impl Iterator<Item = &Tab> {
        self.tabs.iter().filter(move |tab| tab.pinned == pinned)
    }

    /// The pinned or the other tabs in order, a label before each group. Drags count in it, so
    /// tabs that are not drawn (folded, in another window) are in it too.
    pub fn strip(&self, pinned: bool) -> Vec<StripItem<'_>> {
        let mut items = Vec::new();
        let mut last = None;
        for tab in self.row(pinned) {
            let group = tab.group();
            if let Some(group) = group.filter(|group| last != Some(group.id)) {
                items.push(StripItem::Label(group));
            }
            last = group.map(|group| group.id);
            items.push(StripItem::Tab(tab));
        }
        items
    }

    /// The tab at `index` of [`Self::strip`]; `None` for a label.
    pub fn strip_tab(&self, pinned: bool, index: usize) -> Option<&Tab> {
        match self.strip(pinned).get(index)? {
            StripItem::Tab(tab) => Some(tab),
            StripItem::Label(_) => None,
        }
    }

    /// Hidden by its collapsed group. The active tab never is.
    pub fn folded(&self, tab: &Tab) -> bool {
        self.active != Some(tab.id) && tab.group().is_some_and(|group| group.collapsed)
    }

    /// The groups in strip order.
    pub fn groups(&self) -> Vec<&TabGroup> {
        (self.strip(false).into_iter())
            .filter_map(|item| match item {
                StripItem::Label(group) => Some(group),
                StripItem::Tab(_) => None,
            })
            .collect()
    }

    pub fn group_tabs(&self, group: Ulid) -> Vec<Ulid> {
        (self.tabs.iter())
            .filter(|tab| tab.in_group(group))
            .map(|tab| tab.id)
            .collect()
    }

    fn arranged(&self, tabs: Vec<TabPlace>) -> Option<TabArrangeParams> {
        (!tabs.is_empty()).then_some(TabArrangeParams {
            project_id: self.project_id,
            tabs,
        })
    }

    /// Puts `moved` (all pinned or all not) in `group` at place `at` among the other tabs of
    /// their row, evenly spaced between the neighbors.
    // ponytail: every move into one gap halves it; ~50 of them exhaust f64. Renumber the row if
    // that ever shows.
    fn place(
        &self,
        moved: &[Ulid],
        group: Option<&TabGroup>,
        at: usize,
    ) -> Option<TabArrangeParams> {
        let pinned = self.tab(*moved.first()?)?.pinned;
        let others: Vec<f64> = (self.row(pinned))
            .filter(|tab| !moved.contains(&tab.id))
            .map(|tab| tab.position)
            .collect();
        let at = at.min(others.len());
        let gaps = f64::from(u32::try_from(moved.len()).ok()? + 1);
        let before = at.checked_sub(1).map(|i| others[i]);
        let (start, step) = match (before, others.get(at)) {
            (Some(before), Some(after)) => (before, (after - before) / gaps),
            (Some(before), None) => (before, 1.0),
            (None, Some(after)) => (after - gaps, 1.0),
            (None, None) => (0.0, 1.0),
        };
        let places = (moved.iter().zip(1_u32..))
            .map(|(tab_id, n)| TabPlace {
                tab_id: *tab_id,
                position: start + step * f64::from(n),
                group: group.cloned(),
            })
            .collect();
        self.arranged(places)
    }

    /// `tab_id` goes right before or after `target`, into `group`. `None` if it is there.
    fn beside(
        &self,
        tab_id: Ulid,
        target: Ulid,
        after: bool,
        group: Option<&TabGroup>,
    ) -> Option<TabArrangeParams> {
        let tab = self.tab(tab_id)?;
        let own = self.row(tab.pinned).position(|other| other.id == tab_id)?;
        let at = (self.row(tab.pinned))
            .filter(|other| other.id != tab_id)
            .position(|other| other.id == target)?
            + usize::from(after);
        let same = tab.group().map(|group| group.id) == group.map(|group| group.id);
        if at == own && same {
            return None;
        }
        self.place(&[tab_id], group, at)
    }

    /// `tab_id` leaves its group on the left or the right side of it.
    fn leave_at(&self, tab_id: Ulid, right: bool) -> Option<TabArrangeParams> {
        let group = self.tab(tab_id)?.group()?.id;
        let mut rest = self.group_tabs(group);
        rest.retain(|id| *id != tab_id);
        match if right { rest.last() } else { rest.first() } {
            Some(edge) => self.beside(tab_id, *edge, right, None),
            // Alone in it: it stays where it is.
            None => {
                let own = self.row(false).position(|tab| tab.id == tab_id)?;
                self.place(&[tab_id], None, own)
            }
        }
    }

    /// "Remove from group": right after the group.
    pub fn leave_group(&self, tab_id: Ulid) -> Option<TabArrangeParams> {
        self.leave_at(tab_id, true)
    }

    /// "Add to new group": a group of this one tab, where the tab is (after the group it was
    /// in), in the first color no other group has. Returns the group's id too.
    pub fn new_group(&self, tab_id: Ulid) -> Option<(Ulid, TabArrangeParams)> {
        let tab = self.tab(tab_id).filter(|tab| !tab.pinned)?;
        let used: Vec<&str> = (self.groups().into_iter())
            .filter_map(|group| group.color.as_deref())
            .collect();
        let color = (WORKSPACE_COLORS.iter())
            .find(|color| !used.contains(color))
            .unwrap_or(&WORKSPACE_COLORS[0]);
        let group = TabGroup {
            id: Ulid::new(),
            name: String::new(),
            color: Some((*color).to_owned()),
            collapsed: false,
        };
        let rest = (tab.group())
            .map(|held| self.group_tabs(held.id))
            .unwrap_or_default();
        let sent = match rest.iter().rfind(|id| **id != tab_id) {
            Some(last) => self.beside(tab_id, *last, true, Some(&group)),
            None => {
                let own = self.row(false).position(|other| other.id == tab_id)?;
                self.place(&[tab_id], Some(&group), own)
            }
        };
        Some((group.id, sent?))
    }

    /// "Add to <group>": last in it. `None` for a pinned tab or one already in it.
    pub fn join_group(&self, tab_id: Ulid, group: Ulid) -> Option<TabArrangeParams> {
        let tab = self.tab(tab_id).filter(|tab| !tab.pinned)?;
        if tab.in_group(group) {
            return None;
        }
        let last = self.tab(*self.group_tabs(group).last()?)?;
        self.beside(tab_id, last.id, true, last.group())
    }

    fn regroup(
        &self,
        group: Ulid,
        change: impl Fn(&TabGroup) -> Option<TabGroup>,
    ) -> Option<TabArrangeParams> {
        let places = (self.tabs.iter())
            .filter(|tab| tab.in_group(group))
            .filter_map(|tab| {
                let next = change(tab.group()?);
                (next.as_ref() != tab.group()).then_some(TabPlace {
                    tab_id: tab.id,
                    position: tab.position,
                    group: next,
                })
            })
            .collect();
        self.arranged(places)
    }

    /// Renames, recolors, collapses or expands a group. `None` if nothing changes.
    pub fn edit_group(
        &self,
        group: Ulid,
        change: impl Fn(&mut TabGroup),
    ) -> Option<TabArrangeParams> {
        self.regroup(group, |held| {
            let mut next = held.clone();
            change(&mut next);
            Some(next)
        })
    }

    /// The tabs stay where they are, in no group.
    pub fn ungroup(&self, group: Ulid) -> Option<TabArrangeParams> {
        self.regroup(group, |_| None)
    }

    /// Item `from` of the strip dropped on the left or right (`after`) half of item `target`.
    /// The item under the pointer decides the group: a tab joins the group of the tab it lands
    /// beside, and a label's right half means first in its group.
    pub fn drop_item(
        &self,
        pinned: bool,
        from: usize,
        target: usize,
        after: bool,
    ) -> Option<TabArrangeParams> {
        let strip = self.strip(pinned);
        let onto = *strip.get(target)?;
        match (*strip.get(from)?, onto) {
            (StripItem::Tab(tab), StripItem::Tab(onto)) => {
                self.beside(tab.id, onto.id, after, onto.group())
            }
            (StripItem::Tab(tab), StripItem::Label(group)) => {
                let first = (self.group_tabs(group.id).into_iter()).find(|id| *id != tab.id);
                match first {
                    Some(first) => self.beside(tab.id, first, false, after.then_some(group)),
                    None if after => None,
                    None => self.leave_at(tab.id, false),
                }
            }
            (StripItem::Label(group), onto) => {
                let moved = self.group_tabs(group.id);
                let edge = match onto {
                    StripItem::Tab(tab) if tab.group().is_none() => tab.id,
                    _ => {
                        let other = self.group_tabs(onto.group()?.id);
                        *if after { other.last() } else { other.first() }?
                    }
                };
                let others: Vec<Ulid> = (self.row(false))
                    .map(|tab| tab.id)
                    .filter(|id| !moved.contains(id))
                    .collect();
                let at = others.iter().position(|id| *id == edge)? + usize::from(after);
                let own = self.row(false).position(|tab| tab.in_group(group.id))?;
                if at == own {
                    return None;
                }
                self.place(&moved, Some(group), at)
            }
        }
    }

    /// Where a drag over item `target` marks its gap: as it is for a tab. A dragged group never
    /// splits another one, so over it the mark goes to the nearer side: the label's left, or the
    /// right of the last item `drawn`. Over its own tabs it goes nowhere (`from`).
    pub fn settle(
        &self,
        pinned: bool,
        from: usize,
        target: usize,
        after: bool,
        drawn: impl Fn(&Tab) -> bool,
    ) -> (usize, bool) {
        let strip = self.strip(pinned);
        let (Some(StripItem::Label(own)), Some(onto)) = (strip.get(from), strip.get(target)) else {
            return (target, after);
        };
        let Some(group) = onto.group() else {
            return (target, after);
        };
        if group.id == own.id {
            return (from, false);
        }
        let inside = |item: &StripItem<'_>| match item {
            StripItem::Label(label) => label.id == group.id,
            StripItem::Tab(tab) => tab.in_group(group.id) && !self.folded(tab) && drawn(tab),
        };
        let first = strip.iter().position(inside).unwrap_or(target);
        let last = strip.iter().rposition(inside).unwrap_or(target);
        let crossed = target.saturating_sub(first) + usize::from(after);
        if crossed * 2 > last + 1 - first {
            (last, true)
        } else {
            (first, false)
        }
    }

    /// Move tab left / right (`by` -1 / 1): one place among the tabs on the strip (not
    /// `hidden`, not folded). A step past the edge of a group leaves it, a step onto a group
    /// enters it; a collapsed group is stepped over. `None` at either end.
    pub fn move_active(
        &self,
        by: isize,
        hidden: impl Fn(Ulid) -> bool,
    ) -> Option<TabArrangeParams> {
        let tab = self.active()?;
        let shown: Vec<&Tab> = (self.row(tab.pinned))
            .filter(|other| !hidden(other.id) && !self.folded(other))
            .collect();
        let at = shown.iter().position(|other| other.id == tab.id)?;
        let next = crate::sidebar::step_index(shown.len(), at, by).map(|i| shown[i]);
        let right = by > 0;
        if let Some(own) = tab.group()
            && !next.is_some_and(|next| next.in_group(own.id))
        {
            return self.leave_at(tab.id, right);
        }
        let next = next?;
        match (tab.group(), next.group()) {
            (None, Some(group)) => self.beside(tab.id, next.id, !right, Some(group)),
            (own, _) => self.beside(tab.id, next.id, right, own),
        }
    }

    /// Moves `tab_id` to the `to`-th place of its row. It joins a group only between two of its
    /// tabs. `None` if there is no other tab.
    pub fn move_tab(&self, tab_id: Ulid, to: usize) -> Option<TabArrangeParams> {
        let pinned = self.tab(tab_id)?.pinned;
        let others: Vec<&Tab> = (self.row(pinned))
            .filter(|tab| tab.id != tab_id)
            .collect();
        if others.is_empty() {
            return None;
        }
        let to = to.min(others.len());
        let before = to.checked_sub(1).and_then(|i| others[i].group());
        let after = others.get(to).and_then(|tab| tab.group());
        let group = before.filter(|group| after.is_some_and(|after| after.id == group.id));
        self.place(&[tab_id], group, to)
    }
}
```

In `tabs.rs`:

- `Tab` gains `/// Read it with `group()`: a pinned tab is in none.` `group: Option<TabGroup>`; `from_wire` and `apply` copy it (`tab.group = incoming.group;`).
- The private helper is `arranged`, because `Tabs::arrange` already lays out panes.
- Delete `move_tab` and `move_active` there; `move_tab_before` stays and returns `Option<TabArrangeParams>`.
- `swap`: the `TabPosition` arm becomes

```rust
            Edit::TabPlace(id, position, group) => {
                let tab = self.tab_mut(id)?;
                let position = replace(&mut tab.position, position);
                Edit::TabPlace(id, position, replace(&mut tab.group, group))
            }
```

- `activate_offset` and `activate_nth`: the first lines become `(self.tabs.iter()).filter(|tab| !hidden(tab.id) && !self.folded(tab)).map(|tab| tab.id)`, without the later `.filter(|id| !hidden(*id))`.
- `remove`: when the active tab closes, prefer a tab that is on the strip:

```rust
        if self.active == Some(tab_id) {
            let next = (self.tabs[index..].iter())
                .chain(self.tabs[..index].iter().rev())
                .find(|tab| !self.folded(tab))
                .or_else(|| self.tabs.get(index).or(self.tabs.last()));
            self.active = next.map(|tab| tab.id);
        }
```

- `sort`:

```rust
    /// Pinned tabs first, then by position (pinning leaves `position` alone, so unpinning puts
    /// a tab back). A group sits at the position of its first tab.
    fn sort(&mut self) {
        let mut starts: Vec<(Ulid, f64)> = Vec::new();
        for tab in &self.tabs {
            if let Some(group) = tab.group() {
                match starts.iter_mut().find(|(id, _)| *id == group.id) {
                    Some((_, start)) => *start = start.min(tab.position),
                    None => starts.push((group.id, tab.position)),
                }
            }
        }
        let place = |tab: &Tab| {
            let group = tab.group().map(|group| group.id);
            let start = starts.iter().find(|(id, _)| Some(*id) == group);
            (start.map_or(tab.position, |(_, start)| *start), group)
        };
        self.tabs.sort_by(|a, b| {
            let ((a_start, a_group), (b_start, b_group)) = (place(a), place(b));
            (b.pinned.cmp(&a.pinned))
                .then_with(|| a_start.total_cmp(&b_start))
                .then_with(|| a_group.cmp(&b_group))
                .then_with(|| a.position.total_cmp(&b.position))
                .then_with(|| a.id.cmp(&b.id))
        });
    }
```

`optimistic.rs`: `TabPosition(Ulid, f64)` becomes `/// A tab's place and its group there.` `TabPlace(Ulid, f64, Option<TabGroup>)`, and `Edit::TabPlace(id, _, _)` in `field`.

- [ ] **Step 3: Existing tests**

In `tabs/tests.rs` the helper becomes

```rust
/// Writes a move into the strip, as the shell does when it sends it.
fn moved(tabs: &mut Tabs, sent: Option<TabArrangeParams>) -> Option<TabPlace> {
    let place = sent?.tabs.pop()?;
    tabs.swap(Edit::TabPlace(
        place.tab_id,
        place.position,
        place.group.clone(),
    ))?;
    Some(place)
}
```

with `use mkrew_protocol::{TabArrangeParams, TabPlace};`. The assertions of the three move tests stay as they are.

- [ ] **Step 4: Shell callers**

`shell/reorder.rs`:

- `send_tab_move` becomes

```rust
    /// `tab.arrange`, shown at once.
    pub(crate) fn arrange_tabs(
        &mut self,
        params: TabArrangeParams,
        failure: &'static str,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let edits = (params.tabs.iter())
            .map(|place| Edit::TabPlace(place.tab_id, place.position, place.group.clone()))
            .collect();
        self.send_edit(edits, Request::TabArrange(params), failure, window, cx);
    }
```

  and its two callers (`move_active_tab`, `detached_actions.rs:213`) pass `"Cannot move the tab"`.

- `drop_reordered` handles tabs before the shared index maths, because a drop in the same gap can still change the group:

```rust
        let Some(reorder) = reorder
            .filter(|reorder| reorder.list == item.list && reorder.from == item.index)
        else {
            return;
        };
        if let ReorderList::Tabs(project_id, _) = item.list {
            if let Some(params) = self.tab_drop(reorder) {
                self.arrange_tabs(params, "Cannot move the tab", window, cx);
                self.sync_panes(window, cx);
            }
            return;
        }
        let Some(to) = reorder.to() else {
            return;
        };
```

  The `Tabs` arm of the match below becomes `ReorderList::Tabs(..) => {}`, `project_id` in the `if let` becomes `_`, and `drop_tab` is deleted.

- New helpers:

```rust
    /// What the tab strip drag `reorder` changes where it is.
    fn tab_drop(&self, reorder: Reorder) -> Option<TabArrangeParams> {
        let ReorderList::Tabs(project_id, pinned) = reorder.list else {
            return None;
        };
        (self.tabs.get(&project_id)?)
            .drop_item(pinned, reorder.from, reorder.target, reorder.after)
    }

    /// Whether a release here moves anything (the drop line shows).
    fn reorder_moves(&self, reorder: Reorder) -> bool {
        match reorder.list {
            ReorderList::Tabs(..) => self.tab_drop(reorder).is_some(),
            _ => reorder.to().is_some(),
        }
    }
```

- In `reorderable_shrinking`, `line` filters with `reorder.target == index && self.reorder_moves(*reorder)`. In `on_drag_move`:

```rust
                    let after = if horizontal {
                        position.x > center.x
                    } else {
                        position.y > center.y
                    };
                    let (target, after) = match list {
                        ReorderList::Tabs(project, pinned) => {
                            (shell.tabs.get(&project)).map_or((index, after), |tabs| {
                                tabs.settle(pinned, from, index, after, |tab| {
                                    !shell.is_detached_tab(project, tab.id)
                                })
                            })
                        }
                        _ => (index, after),
                    };
                    let next = Reorder {
                        list,
                        from,
                        target,
                        after,
                    };
```

Drag indexes now count strip items, so both lookups by index change:

- `tear_off.rs` `dragged_dock_tab`: `let tab = self.tabs.get(&project)?.strip_tab(pinned, reorder.from)?;`
- `pane_drop.rs` `dragged_tab`: `let tab = self.tabs.get(&project_id)?.strip_tab(pinned, item.index)?;`

Slots count drawn chips, so both filters also drop folded tabs:

- `tear_off.rs` `release_target`: `other.id != tab_id && !tabs.folded(other) && !self.is_detached_tab(project, other.id)`
- `detached_actions.rs` `move_tab_to`: the same condition.

`pane_render.rs` until Task 4: the index of a `DraggedItem` is the position of the tab in `tabs.strip(tab.pinned)`.
`shell/tabs.rs:536`: `Edit::TabPlace(..)`. Import `TabArrangeParams`, `TabGroup` in `main.rs`.

- [ ] **Step 5: Remove `tab.move`**

Delete `Request::TabMove`, `TabMoveParams`, its round-trip entry, the daemon arm and `Store::move_tab`. In the store test `tabs_are_ordered_edited_and_persist`, `store.move_tab(front.id, 5.0)` becomes `store.arrange_tabs(a.id, &[place(&front, 5.0, None)])`.
Run: `grep -rn "TabMove\b\|TabMoveParams\|TabPosition\|send_tab_move\|tab\.move" crates`. Expected: nothing.

- [ ] **Step 6: Format, read the diff, commit**

Check (CI): `cargo test -p mkrew-ui tabs`, `cargo test -p mkrew-ui optimistic`. Commit: `feat(ui): tab group model, tab.arrange replaces tab.move`

---

### Task 4: Groups on the strip

**Files:**
- Create: `crates/mkrew-ui/src/shell/tab_groups.rs`
- Modify: `crates/mkrew-ui/src/shell.rs` (`mod tab_groups;`), `shell/pane_render.rs` (`render_tab_area`, `tab_area_frame`), `theme.rs`, `main.rs` (`RenameTarget::Group(Ulid, Ulid)`: workspace, group; import `StripItem`, `most_urgent`)

**Interfaces:**
- Consumes: Task 2 `pane_label`; Task 3 `strip`, `folded`, `group_tabs`, `edit_group`, `most_urgent`, `arrange_tabs`.
- Produces: `Shell::render_group_label(..) -> Option<AnyElement>`, `Shell::toggle_tab_group(project, group, window, cx)`, `group_color(&TabGroup, &Theme) -> u32`, `Shell::open_group_menu` (body in Task 5).

- [ ] **Step 1: Token**, beside `TAB_CHIP_HEIGHT`:

```rust
/// The line in a tab group's color under its tabs.
pub const TAB_GROUP_LINE: f32 = 2.0;
```

- [ ] **Step 2: The label** (`shell/tab_groups.rs`)

```rust
//! Tab groups on the strip (SPEC §10, ADR 0139): the label, its menu and what they do. Which
//! tab goes where is decided in `mkrew_ui::tabs`.

use crate::*;

/// The group's color; gray without one.
pub(crate) fn group_color(group: &TabGroup, theme: &Theme) -> u32 {
    (group.color.as_deref())
        .and_then(|name| theme.workspace_color(name))
        .unwrap_or(theme.text_subtle)
}

/// The line under a tab of a group. It starts in the gap before the tab, so a group's line has
/// no holes.
pub(crate) fn group_line(color: u32) -> gpui::Div {
    div()
        .absolute()
        .left(px(-space::XS - theme::BORDER_WIDTH))
        .right(px(-theme::BORDER_WIDTH))
        .bottom(px(-space::XS))
        .h(px(theme::TAB_GROUP_LINE))
        .bg(rgb(color))
}

impl Shell {
    /// The label before a group's tabs: a dot in its color and its name. Collapsed, also how
    /// many tabs it has and the most urgent state among the hidden ones. `None` while every tab
    /// of the group is in another window. `index`: its place in `Tabs::strip`.
    pub(crate) fn render_group_label(
        &self,
        project_id: Ulid,
        tabs: &Tabs,
        group: &TabGroup,
        index: usize,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        let id = group.id;
        let here: Vec<&Tab> = (tabs.group_tabs(id).into_iter())
            .filter(|tab_id| !self.is_detached_tab(project_id, *tab_id))
            .filter_map(|tab_id| tabs.tab(tab_id))
            .collect();
        if here.is_empty() {
            return None;
        }
        if let Some(renaming) = (self.renaming.as_ref())
            .filter(|r| matches!(r.target, RenameTarget::Group(_, renamed) if renamed == id))
        {
            return Some(self.render_rename(&renaming.draft, theme, cx));
        }
        let status = most_urgent(
            (here.iter())
                .filter(|tab| tabs.folded(tab))
                .filter_map(|tab| tab_icons(tab, self.sidebar.sessions(), &self.viewed).status),
        );
        let (mark, words) = match status {
            Some(TabStatus::NeedsInput) => (
                Some(icon_svg(Icon::Bell, theme::TAB_ICON_SIZE, theme.status_needs_input)
                    .into_any_element()),
                ", needs input",
            ),
            Some(TabStatus::Finished(_)) => (
                Some(icon_svg(Icon::CircleCheck, theme::TAB_ICON_SIZE, theme.status_done)
                    .into_any_element()),
                ", finished, not viewed yet",
            ),
            Some(TabStatus::Working) => (
                Some(status_dot(theme.status_working, false).into_any_element()),
                ", working",
            ),
            None => (None, ""),
        };
        let count = here.len();
        let name = if group.name.is_empty() {
            "Unnamed group"
        } else {
            &group.name
        };
        let tip = format!(
            "{name}\n{count} {}{words}",
            if count == 1 { "tab" } else { "tabs" }
        );
        let color = group_color(group, theme);
        let (fg, fill) = theme.avatar_colors(color, theme.chrome);
        let label = div()
            .id(SharedString::from(format!("tab-group-{id}")))
            .flex_none()
            .flex()
            .items_center()
            .gap(px(space::XS))
            .h(theme::rems_px(theme::TAB_CHIP_HEIGHT))
            .px(px(space::S))
            .rounded(px(radius::MEDIUM))
            .bg(rgb(fill))
            .text_size(font_size::META)
            .font_weight(FontWeight(weight::MEDIUM))
            .text_color(rgb(fg))
            .pressable_on(Look::Chip, fill, theme)
            .on_press(
                true,
                cx.listener(move |shell, _, window, cx| {
                    shell.toggle_tab_group(project_id, id, window, cx);
                }),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |shell, event: &MouseDownEvent, window, cx| {
                    shell.open_group_menu(project_id, id, event.position, window, cx);
                }),
            )
            .tooltip(tooltip(theme, &tip, ""))
            .child(status_dot(color, false))
            .when(!group.name.is_empty(), |el| {
                el.child(
                    div()
                        .max_w(theme::rems_px(theme::TITLE_CHIP_MAX_WIDTH))
                        .pb(px(theme::TEXT_LIFT * 2.0))
                        .truncate()
                        .child(group.name.clone()),
                )
            })
            .when(group.collapsed, |el| {
                el.child(
                    div()
                        .pb(px(theme::TEXT_LIFT * 2.0))
                        .text_color(rgb(theme.text_muted))
                        .child(count.to_string()),
                )
            })
            .children(mark);
        let item = DraggedItem {
            list: ReorderList::Tabs(project_id, false),
            index,
            title: name.to_owned().into(),
        };
        Some(self.reorderable(label.into_any_element(), item, true, space::XS, theme, cx))
    }

    /// Changes a group on every tab of it, at once and in the daemon.
    pub(crate) fn edit_tab_group(
        &mut self,
        project_id: Ulid,
        group: Ulid,
        change: impl Fn(&mut TabGroup),
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let params =
            (self.tabs.get(&project_id)).and_then(|tabs| tabs.edit_group(group, change));
        if let Some(params) = params {
            self.arrange_tabs(params, "Cannot change the group", window, cx);
        }
    }

    pub(crate) fn toggle_tab_group(
        &mut self,
        project_id: Ulid,
        group: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let flip = |group: &mut TabGroup| group.collapsed = !group.collapsed;
        self.edit_tab_group(project_id, group, flip, window, cx);
    }
}
```

- [ ] **Step 3: The strip**

`render_tab_area`: replace `drawn`, `pinned_count`, `chips` and `active_slot` with

```rust
        let mut chips: Vec<gpui::AnyElement> = Vec::new();
        // `slot` counts the tab chips drawn (drops from other windows), `active_child` every
        // element of the row (scrolling): labels are in the row but take no slot.
        let mut slot = 0;
        let mut active_child = None;
        for pinned in [true, false] {
            for (index, item) in tabs.strip(pinned).into_iter().enumerate() {
                let tab = match item {
                    StripItem::Label(group) => {
                        chips.extend(
                            self.render_group_label(project_id, tabs, group, index, theme, cx),
                        );
                        continue;
                    }
                    StripItem::Tab(tab) => tab,
                };
                if tabs.folded(tab) || self.is_detached_tab(project_id, tab.id) {
                    continue;
                }
                let is_active = active == Some(tab.id);
                if is_active {
                    active_child = Some(chips.len());
                }
                let shown = is_active && view == View::Terminals;
                let recorder = record_strip(strip.clone(), Some(slot));
                chips.push(self.render_strip_tab(
                    project_id, tab, index, shown, recorder, theme, cx,
                ));
                slot += 1;
            }
        }
        // The key is the scroll target only: the active tab, while Terminals shows.
        let scroll_to = active_child
            .filter(|_| view == View::Terminals)
            .map(|index| (SharedString::from(format!("tab/{active:?}")), index));
```

and move the old closure body into

```rust
    /// One tab of the strip, draggable; `index` is its place in `Tabs::strip`.
    #[allow(clippy::too_many_arguments)]
    fn render_strip_tab(
        &self,
        project_id: Ulid,
        tab: &Tab,
        index: usize,
        shown: bool,
        recorder: impl IntoElement,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> gpui::AnyElement {
        let tab_id = tab.id;
        // The tab's own rename field takes its place, also while its pane is renamed.
        if let Some(renaming) = self.tab_renaming(tab) {
            return self.render_rename(&renaming.draft, theme, cx);
        }
        // A file or the focused pane's title stands in for a default tab name.
        let file = file_label(tab, self.documents.get(&project_id));
        let label = (self.pane_label(tab, file.as_ref()))
            .or_else(|| session_label(tab, self.sidebar.sessions()));
        let item = DraggedItem {
            list: ReorderList::Tabs(project_id, tab.pinned),
            index,
            title: label.unwrap_or(&tab.title).to_owned().into(),
        };
        let select = move |shell: &mut Shell| {
            if let Some(tabs) = shell.tabs.get_mut(&project_id) {
                tabs.activate(tab_id);
            }
        };
        let line = tab.group().map(|group| group_line(group_color(group, theme)));
        let chip = self
            .tab_chip(project_id, tab, shown, None, select, theme, cx)
            .children(line)
            .child(recorder);
        let fresh = self.arrivals.fresh(("tab", tab_id), Instant::now());
        let chip = arrive(
            SharedString::from(format!("tab-arrive-{tab_id}")),
            fresh,
            chip,
        );
        self.reorderable_shrinking(
            chip,
            item,
            true,
            space::XS,
            Some(theme::TAB_MIN_WIDTH),
            theme,
            cx,
        )
    }
```

`tab_area_frame`: the scrolled row clips, so give the line room: `.py(px(space::XS))` on `tab-area-scroll`. The row stays centered in the title bar.
Import `group_color` and `group_line` with `use super::tab_groups::{group_color, group_line};`.

- [ ] **Step 4: Rename target**

`RenameTarget` gains `/// A tab group's name: its workspace and the group.` `Group(Ulid, Ulid)`. `tab_renaming`: `RenameTarget::NewEntry(_) | RenameTarget::Group(..) => false`. `finish_rename`:

```rust
                RenameTarget::Group(project_id, group) => {
                    let name = draft.as_str().trim().to_owned();
                    let rename = |group: &mut TabGroup| group.name.clone_from(&name);
                    self.edit_tab_group(project_id, group, rename, window, cx);
                }
```

- [ ] **Step 5: Format, read the diff, commit with Task 5** (the label's right click needs the menu).

---

### Task 5: Menus and palette

**Files:**
- Modify: `crates/mkrew-ui/src/context_menu.rs`, `main.rs`, `shell/connection.rs:376`, `shell/focus.rs` (`close_menus`), `shell/menu_render.rs` (`menu_open`, `open_menu_rows`), `shell/space_render.rs`, `shell/menus.rs` (`tab_menu_rows`), `shell/tab_groups.rs`, `palette.rs`, `shell/navigation.rs`
- Test: `crates/mkrew-ui/src/palette/tests.rs`

**Interfaces:**
- Consumes: Tasks 3 and 4.
- Produces: `GroupMenu { project_id, group, position }`, `Shell.group_menu: Option<GroupMenu>`, `Extra::{TabGroupNew, TabGroupLeave, TabGroupToggle}`, `palette::Context.{tab_groupable, tab_grouped}`.

- [ ] **Step 1: Palette test**: add `tab_groupable: false, tab_grouped: false` to the `context` literal, and to `gated`:

```rust
        (
            Extra::TabGroupNew,
            Context {
                tab_groupable: true,
                ..terminals
            },
        ),
        (
            Extra::TabGroupLeave,
            Context {
                tab_grouped: true,
                ..terminals
            },
        ),
        (
            Extra::TabGroupToggle,
            Context {
                tab_grouped: true,
                ..terminals
            },
        ),
```

- [ ] **Step 2: Palette**

Add the three variants after `TabPin` in the enum and in the `ALL` list. Titles: `"Tab: Add to new group"`, `"Tab: Remove from group"`, `"Tab: Collapse / Expand group"`. Availability:

```rust
            Self::TabGroupNew => in_view(View::Terminals) && context.tab_groupable,
            Self::TabGroupLeave | Self::TabGroupToggle => {
                in_view(View::Terminals) && context.tab_grouped
            }
```

`Context` gains:

```rust
    /// The active tab can join a group: a Space window, and the tab is not pinned.
    pub tab_groupable: bool,
    /// The active tab of a Space window is in a group.
    pub tab_grouped: bool,
```

`navigation.rs`, before `let context`:

```rust
        let grouping = (self.tab_scope(window).filter(|_| window_key.is_none()))
            .and_then(|(project, tab_id)| self.tabs.get(&project)?.tab(tab_id));
        let tab_groupable = grouping.is_some_and(|tab| !tab.pinned);
        let tab_grouped = grouping.is_some_and(|tab| tab.group().is_some());
```

and beside `Extra::TabPin` in the main match:

```rust
                    Extra::TabGroupNew | Extra::TabGroupLeave | Extra::TabGroupToggle => {
                        let active = (self.tabs.get(&project_id))
                            .and_then(Tabs::active)
                            .map(|tab| (tab.id, tab.group().map(|group| group.id)));
                        match (extra, active) {
                            (Extra::TabGroupNew, Some((tab_id, _))) => {
                                self.new_tab_group(project_id, tab_id, window, cx);
                            }
                            (Extra::TabGroupLeave, Some((tab_id, _))) => {
                                self.leave_tab_group(project_id, tab_id, window, cx);
                            }
                            (_, Some((_, Some(group)))) => {
                                self.toggle_tab_group(project_id, group, window, cx);
                            }
                            _ => {}
                        }
                    }
```

- [ ] **Step 3: Menu state**

`context_menu.rs`:

```rust
/// The open menu of a tab group's label, at `position` (window coordinates).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct GroupMenu {
    pub project_id: Ulid,
    pub group: Ulid,
    pub position: Point<Pixels>,
}
```

`Shell.group_menu: Option<GroupMenu>`, set to `None` in `connection.rs` and in `close_menus`; `|| self.group_menu.is_some()` in `menu_open`; in `open_menu_rows`:

```rust
        if let Some(menu) = self.group_menu {
            return self.group_menu_rows(menu);
        }
```

`space_render.rs`, after the tab menu block:

```rust
                    .children(
                        self.group_menu
                            .filter(|_| {
                                self.view(self.space_host(window)) == View::Terminals
                                    && !self.modal_open()
                                    && self.menu_host == host
                            })
                            .and_then(|menu| self.render_group_menu(menu, &theme, cx)),
                    )
```

- [ ] **Step 4: Actions and rows** (`shell/tab_groups.rs`, in `impl Shell`)

```rust
    pub(crate) fn open_group_menu(
        &mut self,
        project_id: Ulid,
        group: Ulid,
        position: Point<Pixels>,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        self.begin_menu(window, cx);
        self.group_menu = Some(GroupMenu {
            project_id,
            group,
            position,
        });
        self.finish_menu(window.last_input_was_keyboard(), window, cx);
    }

    /// The group menu; `None` once the group is gone.
    pub(crate) fn group_menu_rows(&self, menu: GroupMenu) -> Option<Rows> {
        let GroupMenu {
            project_id, group, ..
        } = menu;
        let tabs = self.tabs.get(&project_id)?;
        let held = (tabs.groups().into_iter()).find(|held| held.id == group)?;
        Some(vec![
            MenuItem::new(
                "Rename",
                act(move |shell, window, cx| {
                    shell.start_group_rename(project_id, group, window, cx);
                }),
            )
            .row(),
            MenuItem::new(
                if held.collapsed { "Expand" } else { "Collapse" },
                act(move |shell, window, cx| {
                    shell.toggle_tab_group(project_id, group, window, cx);
                }),
            )
            .row(),
            MenuRow::Separator,
            MenuRow::Heading("Change color".into()),
            MenuRow::swatches(
                held.color.as_deref(),
                act_swatch(move |shell, color, window, cx| {
                    let recolor = |group: &mut TabGroup| group.color = color.map(str::to_owned);
                    shell.edit_tab_group(project_id, group, recolor, window, cx);
                }),
            ),
            MenuRow::Separator,
            MenuItem::new(
                "Ungroup",
                act(move |shell, window, cx| {
                    let params =
                        (shell.tabs.get(&project_id)).and_then(|tabs| tabs.ungroup(group));
                    if let Some(params) = params {
                        shell.arrange_tabs(params, "Cannot ungroup the tabs", window, cx);
                    }
                }),
            )
            .row(),
            MenuItem::new(
                "Close group",
                act(move |shell, window, cx| {
                    shell.close_tab_group(project_id, group, window, cx);
                }),
            )
            .row(),
        ])
    }

    pub(crate) fn render_group_menu(
        &self,
        menu: GroupMenu,
        theme: &Theme,
        cx: &mut Context<'_, Self>,
    ) -> Option<gpui::AnyElement> {
        Some(render_menu(
            self.menu_state(),
            "group-menu",
            self.group_menu_rows(menu)?,
            None,
            Place::At(menu.position),
            theme,
            cx,
        ))
    }

    /// The rows of the tab menu about groups; none for a pinned tab.
    pub(crate) fn tab_group_rows(&self, project_id: Ulid, tab_id: Ulid) -> Rows {
        let Some(tabs) = self.tabs.get(&project_id) else {
            return Vec::new();
        };
        let Some(tab) = tabs.tab(tab_id).filter(|tab| !tab.pinned) else {
            return Vec::new();
        };
        let own = tab.group().map(|group| group.id);
        let mut rows: Rows = vec![
            MenuRow::Separator,
            MenuItem::new(
                "Add to new group",
                act(move |shell, window, cx| shell.new_tab_group(project_id, tab_id, window, cx)),
            )
            .row(),
        ];
        for group in (tabs.groups().into_iter()).filter(|group| Some(group.id) != own) {
            let id = group.id;
            let name = if group.name.is_empty() {
                "Unnamed group"
            } else {
                &group.name
            };
            rows.push(
                MenuItem::new(
                    format!("Add to {name}"),
                    act(move |shell, window, cx| {
                        let params = (shell.tabs.get(&project_id))
                            .and_then(|tabs| tabs.join_group(tab_id, id));
                        if let Some(params) = params {
                            shell.arrange_tabs(params, "Cannot group the tab", window, cx);
                        }
                    }),
                )
                .row(),
            );
        }
        if own.is_some() {
            rows.push(
                MenuItem::new(
                    "Remove from group",
                    act(move |shell, window, cx| {
                        shell.leave_tab_group(project_id, tab_id, window, cx);
                    }),
                )
                .row(),
            );
        }
        rows
    }

    /// A new group of this tab, with its name being typed.
    pub(crate) fn new_tab_group(
        &mut self,
        project_id: Ulid,
        tab_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let made = (self.tabs.get(&project_id)).and_then(|tabs| tabs.new_group(tab_id));
        if let Some((group, params)) = made {
            self.arrange_tabs(params, "Cannot group the tab", window, cx);
            self.start_group_rename(project_id, group, window, cx);
        }
    }

    pub(crate) fn leave_tab_group(
        &mut self,
        project_id: Ulid,
        tab_id: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let params = (self.tabs.get(&project_id)).and_then(|tabs| tabs.leave_group(tab_id));
        if let Some(params) = params {
            self.arrange_tabs(params, "Cannot take the tab out of its group", window, cx);
        }
    }

    /// Edits the group's name in place of its label. Nothing without the group (not connected).
    fn start_group_rename(
        &mut self,
        project_id: Ulid,
        group: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let name = (self.tabs.get(&project_id))
            .and_then(|tabs| tabs.groups().into_iter().find(|held| held.id == group))
            .map(|held| held.name.clone());
        let Some(name) = name else {
            return;
        };
        self.renaming = Some(Renaming {
            target: RenameTarget::Group(project_id, group),
            draft: name.into(),
        });
        window.focus(&self.rename_focus, cx);
        cx.notify();
    }

    /// Closes the group's tabs in this window, with one question for running agents.
    fn close_tab_group(
        &mut self,
        project_id: Ulid,
        group: Ulid,
        window: &mut Window,
        cx: &mut Context<'_, Self>,
    ) {
        let closing = (self.tabs.get(&project_id).into_iter())
            .flat_map(|tabs| tabs.group_tabs(group))
            .filter(|tab_id| !self.is_detached_tab(project_id, *tab_id))
            .map(|tab_id| (project_id, tab_id))
            .collect();
        self.close_tabs(closing, window, cx);
    }
```

`tab_menu_rows`, right after the `rows` vector is built:

```rust
        if self.menu_host.space().is_some()
            && let Some(project_id) = project_id
        {
            rows.extend(self.tab_group_rows(project_id, tab_id));
        }
```

- [ ] **Step 5: Format, read the diff, commit**

Check (CI): `cargo test -p mkrew-ui palette`. Commit: `feat(ui): tab groups with labels, drag, menus and palette`

---

### Task 6: Docs, review and the compile check

**Files:**
- Create: `docs/decisions/0139-tab-groups.md`
- Modify: `docs/SPEC.md` §5, §7, §10, §11, §14, `docs/HUMAN_CHECKS.md`, `docs/PROGRESS.md`

- [ ] **Step 1: ADR 0139**, in the shape of ADR 0138: protocol 74 to 75 (`tab.arrange` added, `tab.move` removed), migration 0029. Context: many tabs, no way to order them by topic. Decision: the group value lives on each tab; one all-or-nothing request; the store keeps the copies equal and groups whole; the tab under the pointer decides the group; the active tab stays drawn in a collapsed group. Rejected: a group table, UI-only groups (spec 3.5). Consequences: no groups across workspaces or in detached strips; renaming a group broadcasts one event per tab.
- [ ] **Step 2: SPEC**: §5 one line for `0029_tab_group.sql`; §7 a `tab.arrange` row, and the `tab.pin` row says "`position` is left alone unless a group formed around it"; §10 "Terminals" replaces `tab.move` and describes groups, both menus and drags; §11 the title badge and its colors; §14 the label and the line.
- [ ] **Step 3: HUMAN_CHECKS**: "To verify - 2026-12-27 Title badge and tab groups (ADR 0139)" with the four checks of spec section 5, dark and light. Say there that the code was not compiled or tested locally, and what CI showed.
- [ ] **Step 4: PROGRESS**: one line at the top of the notes.
- [ ] **Step 5: Static checks**

Run: `cargo fmt --all --check`. Expected: no output.
Run: `git diff master | grep -nE '^\+.*(\.hover\(|\.active\(|\.cursor_pointer\(\)|0x[0-9A-Fa-f]{6})'`. Expected: nothing.
Read the whole branch diff once against the spec.

- [ ] **Step 6: Commit** `docs: tab groups (ADR 0139)`, then one fresh final review of the branch.
- [ ] **Step 7: CI, only if the user approved it**: push `feat/tab-groups`, open a draft pull request to `master`, wait with `gh run watch`. Fix what clippy or a test reports, push again, until both systems are green. Without approval, report that nothing was compiled.
- [ ] **Step 8:** Ask before the merge and before the release.
