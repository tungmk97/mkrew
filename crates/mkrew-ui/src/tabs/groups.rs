//! Tab groups and every move along the strip (SPEC §10, ADR 0140). Pure: each move returns the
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

/// What a collapsed group's label says of the tabs it hides: the state to notice first.
pub fn most_urgent(statuses: impl Iterator<Item = TabStatus>) -> Option<TabStatus> {
    statuses.min_by_key(|status| match status {
        TabStatus::NeedsInput => 0,
        TabStatus::Finished(_) => 1,
        TabStatus::Failed => 2,
        TabStatus::Working => 3,
        TabStatus::Done => 4,
        TabStatus::Idle => 5,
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
        match self.strip(pinned).get(index).copied()? {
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
        let color = (WORKSPACE_COLORS.into_iter())
            .find(|color| !used.contains(color))
            .unwrap_or(WORKSPACE_COLORS[0]);
        let group = TabGroup {
            id: Ulid::new(),
            name: String::new(),
            color: Some(color.to_owned()),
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
                        let edge = if after { other.last() } else { other.first() };
                        *edge?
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
    /// tabs; after one that is folded nobody sees the group's inside, so it goes before the
    /// group. `None` if there is no other tab.
    pub fn move_tab(&self, tab_id: Ulid, to: usize) -> Option<TabArrangeParams> {
        let pinned = self.tab(tab_id)?.pinned;
        let others: Vec<&Tab> = (self.row(pinned)).filter(|tab| tab.id != tab_id).collect();
        if others.is_empty() {
            return None;
        }
        let to = to.min(others.len());
        let before = to.checked_sub(1).map(|i| others[i]);
        let after = others.get(to).and_then(|tab| tab.group());
        let group = (before.and_then(Tab::group))
            .filter(|group| after.is_some_and(|after| after.id == group.id));
        if let Some(group) = group
            && before.is_some_and(|before| self.folded(before))
        {
            let first = others.iter().position(|tab| tab.in_group(group.id))?;
            return self.place(&[tab_id], None, first);
        }
        self.place(&[tab_id], group, to)
    }
}

#[cfg(test)]
mod tests {
    use mkrew_protocol::TerminalTab;

    use super::*;
    use crate::optimistic::Edit;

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
        assert_eq!(
            tabs.drop_item(false, from, label(&tabs, second), false),
            None
        );
        let (to, after) = tabs.settle(false, from, at(&tabs, d), true, all);
        assert_eq!((to, after), (at(&tabs, d), true));
        drop(&mut tabs, from, to, after);
        assert_eq!(shown(&tabs), "c[1] d[1] a[0] b[0]");
        // Over its own tabs nothing is marked.
        let from = label(&tabs, first);
        assert_eq!(
            tabs.settle(false, from, at(&tabs, b), true, all),
            (from, false)
        );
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
    fn a_drop_from_another_window_stays_out_of_a_collapsed_group() {
        let (mut tabs, [_, b, c, d]) = four("-00-");
        let group = tabs.tab(b).unwrap().group().unwrap().id;
        tabs.activate(c);
        collapse(&mut tabs, group);
        // Only c of the group is on the strip: before it is before the group.
        let sent = tabs.move_tab_before(d, Some(c));
        send(&mut tabs, sent);
        assert_eq!(shown(&tabs), "a d b[0] c[0]");
    }

    #[test]
    fn a_tab_torn_off_shows_one_on_the_strip_next() {
        let (mut tabs, [a, b, c, d]) = four("--00");
        let group = tabs.tab(c).unwrap().group().unwrap().id;
        tabs.activate(b);
        collapse(&mut tabs, group);
        tabs.activate_skipping(|id| id == b);
        assert_eq!(tabs.active().unwrap().id, a);
        // Nothing else is left: a folded one is better than none.
        tabs.activate_skipping(|id| id == a || id == b);
        assert_eq!(tabs.active().unwrap().id, c);
        assert!(!tabs.folded(tabs.tab(c).unwrap()) && tabs.folded(tabs.tab(d).unwrap()));
    }

    #[test]
    fn the_most_urgent_status_wins() {
        let id = Ulid::new();
        // From the least to the most urgent: each one wins over those before it.
        let all = [
            TabStatus::Idle,
            TabStatus::Done,
            TabStatus::Working,
            TabStatus::Failed,
            TabStatus::Finished(id),
            TabStatus::NeedsInput,
        ];
        for last in 1..=all.len() {
            assert_eq!(
                most_urgent(all[..last].iter().copied()),
                Some(all[last - 1])
            );
        }
        assert_eq!(most_urgent(std::iter::empty()), None);
    }
}
