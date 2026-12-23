//! Which rows just came into a list, so only those fade in (SPEC §14). Loading a list,
//! scrolling or filtering it brings nothing new. Pure: the caller passes the time.

use std::collections::{HashMap, HashSet};
use std::hash::{BuildHasher, BuildHasherDefault, DefaultHasher, Hash};
use std::time::{Duration, Instant};

use crate::theme::motion;

/// How long a row counts as new: its first frame may come a little after its data.
const FRESH: Duration = Duration::from_millis(2 * motion::SLOW.as_millis() as u64);

/// Scopes and rows are kept as hashes: a collision would only add or drop one fade.
#[derive(Debug, Default)]
pub struct Arrivals {
    lists: HashMap<u64, HashSet<u64>>,
    at: HashMap<u64, Instant>,
}

fn key(value: impl Hash) -> u64 {
    BuildHasherDefault::<DefaultHasher>::default().hash_one(value)
}

impl Arrivals {
    /// The rows `scope` lists now. Those it did not list before are new, except in the first
    /// list of the scope (an empty one does not count as a list yet).
    pub fn list<R: Hash>(
        &mut self,
        scope: impl Hash,
        rows: impl IntoIterator<Item = R>,
        now: Instant,
    ) {
        self.at.retain(|_, at| now.duration_since(*at) < FRESH);
        let rows: HashSet<u64> = rows.into_iter().map(key).collect();
        let scope = key(scope);
        match self.lists.get_mut(&scope) {
            Some(known) => {
                for row in rows.difference(known) {
                    self.at.insert(*row, now);
                }
                *known = rows;
            }
            None if rows.is_empty() => {}
            None => {
                self.lists.insert(scope, rows);
            }
        }
    }

    /// `row` was opened by hand: what it shows is new.
    pub fn open(&mut self, row: impl Hash, now: Instant) {
        self.at.insert(key(row), now);
    }

    pub fn fresh(&self, row: impl Hash, now: Instant) -> bool {
        (self.at.get(&key(row))).is_some_and(|at| now.duration_since(*at) < FRESH)
    }

    /// `scope` is not followed any more: its next list is a first list again.
    pub fn forget(&mut self, scope: impl Hash) {
        self.lists.remove(&key(scope));
    }

    /// Another connection: its first lists are not news.
    pub fn clear(&mut self) {
        self.lists.clear();
        self.at.clear();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_rows_added_to_a_known_list_are_new() {
        let now = Instant::now();
        let mut arrivals = Arrivals::default();
        arrivals.list("cards", [0u8; 0], now);
        arrivals.list("cards", [1u8, 2], now);
        assert!(!arrivals.fresh(1u8, now), "the first list");
        arrivals.list("cards", [1u8, 2, 3], now);
        assert!(arrivals.fresh(3u8, now));
        assert!(!arrivals.fresh(1u8, now));
        arrivals.list("other", [9u8], now);
        assert!(!arrivals.fresh(9u8, now), "another scope's first list");
    }

    #[test]
    fn a_row_is_new_for_a_moment_and_again_when_it_comes_back() {
        let now = Instant::now();
        let mut arrivals = Arrivals::default();
        arrivals.list("rows", [1u8], now);
        arrivals.list("rows", [1u8, 2], now);
        let later = now + FRESH;
        assert!(!arrivals.fresh(2u8, later));
        arrivals.list("rows", [1u8], later);
        arrivals.list("rows", [1u8, 2], later);
        assert!(arrivals.fresh(2u8, later));
    }

    #[test]
    fn a_forgotten_list_starts_over() {
        let now = Instant::now();
        let mut arrivals = Arrivals::default();
        arrivals.list("rows", [1u8], now);
        arrivals.forget("rows");
        arrivals.list("rows", [1u8, 2], now);
        assert!(!arrivals.fresh(2u8, now));
        arrivals.list("rows", [1u8, 2, 3], now);
        assert!(arrivals.fresh(3u8, now));
    }

    #[test]
    fn a_new_connection_starts_over_and_an_opened_row_is_new() {
        let now = Instant::now();
        let mut arrivals = Arrivals::default();
        arrivals.list("rows", [1u8], now);
        arrivals.clear();
        arrivals.list("rows", [1u8, 2], now);
        assert!(!arrivals.fresh(2u8, now));
        arrivals.open("folder", now);
        assert!(arrivals.fresh("folder", now) && !arrivals.fresh("folder", now + FRESH));
    }
}
