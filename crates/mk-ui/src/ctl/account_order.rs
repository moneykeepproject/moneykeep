//! The Accounts page's order and search (app-desktop.md revision 45): which rows of a
//! table show, and in what order. Works on what was read for the page; no command.

use std::cmp::Ordering;
use std::collections::HashMap;

use mk_core::Decimal;
use serde_json::Value;

use super::util::Json;
use crate::AccountsSortConfig;
use crate::base::accounts::at_scale;

/// The columns that sort.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum SortBy {
    Number,
    Name,
    Balance,
}

impl SortBy {
    const ALL: [SortBy; 3] = [SortBy::Number, SortBy::Name, SortBy::Balance];

    /// The word in the config and in the headings' accessible names.
    pub(crate) fn key(self) -> &'static str {
        match self {
            SortBy::Number => "number",
            SortBy::Name => "name",
            SortBy::Balance => "balance",
        }
    }
}

/// The page's order.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Sort {
    pub by: SortBy,
    pub descending: bool,
}

impl Sort {
    pub(crate) fn from_config(c: &AccountsSortConfig) -> Self {
        SortBy::ALL
            .into_iter()
            .find(|b| b.key() == c.column)
            .map_or(
                Self {
                    by: SortBy::Number,
                    descending: false,
                },
                |by| Self {
                    by,
                    descending: c.descending,
                },
            )
    }

    pub(crate) fn to_config(self) -> AccountsSortConfig {
        AccountsSortConfig {
            column: self.by.key().to_owned(),
            descending: self.descending,
        }
    }

    /// The order shown: without a Number column, sorting by number is by name.
    pub(crate) fn shown(self, numbered: bool) -> Self {
        if self.by == SortBy::Number && !numbered {
            Self {
                by: SortBy::Name,
                descending: false,
            }
        } else {
            self
        }
    }

    /// The order after a click on the heading `by`.
    pub(crate) fn clicked(self, by: SortBy) -> Self {
        Self {
            by,
            descending: self.by == by && !self.descending,
        }
    }
}

/// An account in a table, with what it is sorted and searched by.
#[derive(Debug, Clone)]
pub(crate) struct Entry<'a> {
    pub account: &'a Value,
    pub id: &'a str,
    pub number: &'a str,
    /// The balance as the page shows it.
    pub shown: String,
    balance: Decimal,
    name: String,
    /// Index of the nearest ancestor with a row in the same table.
    parent: Option<usize>,
}

/// The table rows for `members`, in their given order. `list` is the whole chart.
pub(crate) fn entries<'a>(
    list: &'a [Value],
    members: &[&'a Value],
    balances: &[(String, String)],
) -> Vec<Entry<'a>> {
    if members.is_empty() {
        return Vec::new();
    }
    let above: HashMap<&str, &str> = list
        .iter()
        .map(|a| (a.str("id"), a.str("parent")))
        .collect();
    let at: HashMap<&str, usize> = members
        .iter()
        .enumerate()
        .map(|(i, a)| (a.str("id"), i))
        .collect();
    let amounts: HashMap<&str, &str> = balances
        .iter()
        .map(|(id, b)| (id.as_str(), b.as_str()))
        .collect();
    members
        .iter()
        .map(|a| {
            let id = a.str("id");
            // A chart is never deeper than it has accounts.
            let parent = std::iter::successors(above.get(id), |p| above.get(**p))
                .take(list.len())
                .find_map(|p| at.get(p).copied());
            let shown = at_scale(amounts.get(id).copied().unwrap_or("0"), a.str("commodity"));
            Entry {
                account: a,
                id,
                number: a.str("code").trim(),
                balance: shown.parse().unwrap_or_default(),
                shown,
                name: a.str("name").to_lowercase(),
                parent,
            }
        })
        .collect()
}

/// The rows to show: the ones `find` leaves, siblings in the order `sort`, each
/// followed by the rows below it.
pub(crate) fn arrange<'e, 'a>(
    entries: &'e [Entry<'a>],
    sort: Sort,
    find: &str,
) -> Vec<&'e Entry<'a>> {
    let shown = found(entries, find);
    let mut below: HashMap<Option<usize>, Vec<(usize, &Entry)>> = HashMap::new();
    for (i, e) in entries
        .iter()
        .enumerate()
        .filter(|(i, _)| shown.contains(i))
    {
        below.entry(e.parent).or_default().push((i, e));
    }
    for siblings in below.values_mut() {
        siblings.sort_by(|(_, a), (_, b)| compare(a, b, sort));
        // The next row is taken from the end.
        siblings.reverse();
    }
    let mut out = Vec::with_capacity(entries.len());
    let mut open = vec![None];
    while let Some(parent) = open.last().copied() {
        match below.get_mut(&parent).and_then(Vec::pop) {
            Some((i, e)) => {
                out.push(e);
                open.push(Some(i));
            }
            None => {
                open.pop();
            }
        }
    }
    out
}

/// The rows a search leaves: the matches, the rows above them and the rows below them.
fn found(entries: &[Entry], find: &str) -> std::collections::HashSet<usize> {
    let find = find.to_lowercase();
    let words: Vec<&str> = find.split_whitespace().collect();
    let hits: Vec<bool> = entries
        .iter()
        .map(|e| {
            let number = e.number.to_lowercase();
            words
                .iter()
                .all(|w| e.name.contains(w) || number.contains(w))
        })
        .collect();
    let hit = |i: usize| hits.get(i).copied().unwrap_or(false);
    let mut out = std::collections::HashSet::new();
    for i in 0..entries.len() {
        // From the row up to the top of its table.
        let line: Vec<usize> = std::iter::successors(Some(i), |i| entries.get(*i)?.parent)
            .take(entries.len())
            .collect();
        if hit(i) {
            out.extend(line);
        } else if line.into_iter().any(hit) {
            out.insert(i);
        }
    }
    out
}

fn compare(a: &Entry, b: &Entry, sort: Sort) -> Ordering {
    let way = |o: Ordering| if sort.descending { o.reverse() } else { o };
    let names = a.name.cmp(&b.name);
    match sort.by {
        SortBy::Name => way(names),
        SortBy::Balance => way(a.balance.cmp(&b.balance)).then(names),
        // Without a number: last in both directions.
        SortBy::Number => match (a.number.is_empty(), b.number.is_empty()) {
            (false, false) => way(numbers(a.number, b.number)).then(names),
            (x, y) => x.cmp(&y).then(names),
        },
    }
}

/// Account numbers piece by piece: runs of digits as whole numbers, other characters
/// one by one, digits first.
fn numbers(a: &str, b: &str) -> Ordering {
    let (mut x, mut y) = (a, b);
    loop {
        let (p, q) = (digits(x), digits(y));
        let o = match (x.chars().next(), y.chars().next()) {
            (None, None) => return a.chars().count().cmp(&b.chars().count()),
            (None, Some(_)) => return Ordering::Less,
            (Some(_), None) => return Ordering::Greater,
            (Some(c), Some(d)) => match (p.is_empty(), q.is_empty()) {
                (false, false) => {
                    let (m, n) = (p.trim_start_matches('0'), q.trim_start_matches('0'));
                    m.len().cmp(&n.len()).then_with(|| m.cmp(n))
                }
                (true, true) => c.to_lowercase().cmp(d.to_lowercase()),
                (no_x, no_y) => no_x.cmp(&no_y),
            },
        };
        if o.is_ne() {
            return o;
        }
        (x, y) = (after(x, p), after(y, q));
    }
}

/// The run of digits `s` starts with.
fn digits(s: &str) -> &str {
    let end = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
    s.get(..end).unwrap_or_default()
}

/// `s` without its first piece: the run `digits`, or one character.
fn after<'s>(s: &'s str, digits: &str) -> &'s str {
    let mut rest = s.chars();
    if digits.is_empty() {
        rest.next();
        rest.as_str()
    } else {
        s.get(digits.len()..).unwrap_or_default()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]
mod tests {
    use super::*;
    use serde_json::json;

    /// (id, parent, number, name, balance)
    type Row<'a> = (&'a str, &'a str, &'a str, &'a str, &'a str);

    fn names(rows: &[Row], by: SortBy, descending: bool, find: &str) -> Vec<String> {
        let list: Vec<Value> = rows
            .iter()
            .map(
                |r| json!({"id": r.0, "parent": r.1, "code": r.2, "name": r.3, "commodity": "USD"}),
            )
            .collect();
        let balances: Vec<(String, String)> =
            rows.iter().map(|r| (r.0.into(), r.4.into())).collect();
        // "out" is an account with no row in the table.
        let members: Vec<&Value> = list.iter().filter(|a| a.str("name") != "out").collect();
        let entries = entries(&list, &members, &balances);
        arrange(&entries, Sort { by, descending }, find)
            .iter()
            .map(|e| e.account.str("name").to_owned())
            .collect()
    }

    #[test]
    fn numbers_compare_piece_by_piece() {
        let order = [
            "7",
            "007",
            "900",
            "1010",
            "1010.5",
            "1010.10",
            "1010a",
            "99999999999999999999",
            "A3",
            "a20",
        ];
        for (i, a) in order.iter().enumerate() {
            for (j, b) in order.iter().enumerate() {
                assert_eq!(numbers(a, b), i.cmp(&j), "{a} {b}");
            }
        }
        assert_eq!(numbers("A20", "a20"), Ordering::Equal);
    }

    #[test]
    fn siblings_sort_and_keep_their_rows_below() {
        let rows = [
            ("u", "", "6000", "Utilities", "30"),
            ("w", "u", "6020", "Water", "10"),
            ("e", "u", "6010", "Electricity", "20"),
            ("r", "", "5000", "Rent", "25"),
            ("m", "", "", "misc", "25"),
        ];
        assert_eq!(
            names(&rows, SortBy::Number, false, ""),
            ["Rent", "Utilities", "Electricity", "Water", "misc"]
        );
        assert_eq!(
            names(&rows, SortBy::Number, true, ""),
            ["Utilities", "Water", "Electricity", "Rent", "misc"]
        );
        assert_eq!(
            names(&rows, SortBy::Name, false, ""),
            ["misc", "Rent", "Utilities", "Electricity", "Water"]
        );
        // Equal balances stay A to Z.
        assert_eq!(
            names(&rows, SortBy::Balance, true, ""),
            ["Utilities", "Electricity", "Water", "misc", "Rent"]
        );
    }

    #[test]
    fn a_row_belongs_to_its_nearest_ancestor_in_the_table() {
        let rows = [
            ("a", "", "", "Top", "0"),
            ("x", "a", "", "out", "0"),
            ("b", "x", "", "Below", "0"),
            ("c", "", "", "Alone", "0"),
        ];
        assert_eq!(
            names(&rows, SortBy::Name, true, ""),
            ["Top", "Below", "Alone"]
        );
    }

    #[test]
    fn a_search_shows_matches_with_what_is_above_and_below() {
        let rows = [
            ("u", "", "6000", "Utilities", "30"),
            ("e", "u", "6010", "Electricity", "20"),
            ("w", "u", "6020", "Water", "10"),
            ("r", "", "5000", "Rent", "25"),
        ];
        let find = |t| names(&rows, SortBy::Number, false, t);
        assert_eq!(find("ELEC"), ["Utilities", "Electricity"]);
        assert_eq!(find("6010 elec"), ["Utilities", "Electricity"]);
        assert_eq!(find("util"), ["Utilities", "Electricity", "Water"]);
        assert_eq!(find("6010 water"), [""; 0]);
        assert_eq!(find("  ").len(), 4);
    }

    #[test]
    fn stored_orders() {
        let of = |column: &str, descending| {
            Sort::from_config(&AccountsSortConfig {
                column: column.into(),
                descending,
            })
        };
        let first = Sort::from_config(&AccountsSortConfig::default());
        assert_eq!((first.by, first.descending), (SortBy::Number, false));
        assert_eq!(of("colour", true), first);
        let s = of("balance", true);
        assert_eq!(Sort::from_config(&s.to_config()), s);
        // No Number column: by name, and a click on Name reverses.
        let s = of("number", true).shown(false);
        assert_eq!((s.by, s.descending), (SortBy::Name, false));
        assert!(s.clicked(SortBy::Name).descending);
        assert!(!s.clicked(SortBy::Balance).descending);
    }
}
