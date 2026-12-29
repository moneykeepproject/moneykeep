//! app-desktop.md revision 45 (tests 251–262): searching and sorting the Accounts page.
//! Test 263 (no commands) is in mk-ui's `balances_kept`; the screenshots of test 264 are
//! the `r45_screens` example.
#![allow(clippy::unwrap_used, clippy::panic, clippy::indexing_slicing)]

use crate::common::*;
use mk_ui::{AccountsSortConfig, UserConfig};
use mk_views::testing::{Key, Modifiers, Role, vec2};
use serde_json::json;

type H = mk_views::testing::Harness;

const FIND: &str = "Find an account";
const ICON: &str = "Search accounts";

/// (name, number, parent, amount): expense accounts; an amount spends from Bank, ""
/// makes a heading.
type Row<'a> = (&'a str, &'a str, &'a str, &'a str);

fn add(h: &mut H, rows: &[Row]) {
    for (name, code, parent, amount) in rows {
        let mut a = json!({"name": name, "type": "expense"});
        if !code.is_empty() {
            a["code"] = json!(code);
        }
        if !parent.is_empty() {
            a["parent"] = json!(parent);
        }
        if amount.is_empty() {
            a["placeholder"] = json!(true);
        }
        let made = cmd(h, "account.create", a);
        if !matches!(*amount, "" | "0") {
            let back = amount
                .strip_prefix('-')
                .map_or_else(|| format!("-{amount}"), str::to_owned);
            cmd(
                h,
                "txn.create",
                json!({"date": "2026-10-01", "payee": "Sample", "splits": [
                    {"account": made["id"], "value": amount},
                    {"account": "Bank", "value": back}]}),
            );
        }
    }
}

fn book_with(rows: &[Row], config: UserConfig) -> (H, TestBook) {
    let (app, book) = new_book_app_with(config);
    let mut h = harness(app);
    // Tall enough to show every row.
    h.set_size(vec2(1280.0, 1600.0));
    cmd(
        &mut h,
        "account.create",
        json!({"name": "Bank", "type": "asset", "subtype": "bank"}),
    );
    add(&mut h, rows);
    show(&mut h);
    (h, book)
}

fn book(rows: &[Row]) -> (H, TestBook) {
    book_with(rows, iso_config())
}

fn show(h: &mut H) {
    h.state_mut().open_view_spec("accounts");
    h.run_steps(2);
}

const HOUSE: [Row; 4] = [
    ("Rent", "5000", "", "900"),
    ("Utilities", "6000", "", ""),
    ("Water", "6020", "Utilities", "40"),
    ("Electricity", "6010", "Utilities", "75"),
];

/// The rows on the page from the top: (own name, shown balance).
fn rows(h: &H) -> Vec<(String, String)> {
    let mut found: Vec<(f32, String)> = h
        .query_all_by_label_contains("Balance of ")
        .filter(|n| n.rect().height() > 0.0)
        .map(|n| (n.rect().top(), n.label().unwrap()))
        .collect();
    found.sort_by(|a, b| a.0.total_cmp(&b.0));
    found
        .into_iter()
        .map(|(_, l)| {
            let (full, shown) = l
                .trim_start_matches("Balance of ")
                .rsplit_once(": ")
                .unwrap();
            let name = full.rsplit(':').next().unwrap();
            (name.to_owned(), shown.to_owned())
        })
        // Every book has it.
        .filter(|r: &(String, String)| r.0 != "Opening Balances")
        .collect()
}

fn names(h: &H) -> Vec<String> {
    rows(h).into_iter().map(|r| r.0).collect()
}

/// The accessible names of the headings that sort, table by table. (Every book has the
/// Equity table, for its opening balances account.)
fn headings(h: &H) -> Vec<String> {
    h.query_all_by_role(Role::ColumnHeader)
        .filter_map(|n| n.label())
        .filter(|l| l.starts_with("Sort by"))
        .collect()
}

/// Click the heading `by` of the table numbered `table` from the top.
fn sort(h: &mut H, by: &str, table: usize) {
    h.query_all_by_role(Role::ColumnHeader)
        .filter(|n| {
            n.label()
                .is_some_and(|l| l.starts_with(&format!("Sort by {by}")))
        })
        .nth(table)
        .unwrap_or_else(|| panic!("{by} {table}: {:?}", headings(h)))
        .click();
    h.run_steps(2);
}

fn search(h: &mut H, text: &str) {
    if !has(h, FIND) {
        click(h, ICON);
        h.run_steps(2);
    }
    h.get_by_label(FIND).set_text(text);
    h.run_steps(2);
}

/// 251: number order, and accounts without a number last both ways.
#[test]
fn at251_numbers_sort_as_numbers() {
    let (mut h, _b) = book(&[
        ("Unnumbered", "", "", "0"),
        ("Tenth", "1010.10", "", "0"),
        ("Low", "900", "", "0"),
        ("Main", "1010", "", "0"),
        ("Letter", "A20", "", "0"),
        ("Fifth", "1010.5", "", "0"),
    ]);
    assert_eq!(
        names(&h),
        [
            "Bank",
            "Low",
            "Main",
            "Fifth",
            "Tenth",
            "Letter",
            "Unnumbered"
        ]
    );
    sort(&mut h, "number", 0);
    assert_eq!(
        names(&h),
        [
            "Bank",
            "Letter",
            "Tenth",
            "Fifth",
            "Main",
            "Low",
            "Unnumbered"
        ]
    );
    assert!(has(&h, "Account number of Tenth: 1010.10"));
}

/// 252: one choice for every table, whichever table's heading is clicked.
#[test]
fn at252_one_order_for_every_table() {
    let (mut h, _b) = book(&[
        ("beta", "1", "", "0"),
        ("Alpha", "2", "", "0"),
        ("Gamma", "3", "", "0"),
    ]);
    cmd(
        &mut h,
        "account.create",
        json!({"name": "Attic savings", "type": "asset", "subtype": "bank"}),
    );
    h.run_steps(2);
    sort(&mut h, "name", 0);
    assert_eq!(
        names(&h),
        ["Attic savings", "Bank", "Alpha", "beta", "Gamma"]
    );
    let up = [
        "Sort by number",
        "Sort by name, sorted ascending",
        "Sort by balance",
    ];
    assert_eq!(headings(&h), [up, up, up].concat());
    sort(&mut h, "name", 2);
    assert_eq!(
        names(&h),
        ["Bank", "Attic savings", "Gamma", "beta", "Alpha"]
    );
    let down = [
        "Sort by number",
        "Sort by name, sorted descending",
        "Sort by balance",
    ];
    assert_eq!(headings(&h), [down, down, down].concat());
}

/// 253: sub-accounts stay under their heading.
#[test]
fn at253_sub_accounts_follow_their_heading() {
    let (mut h, _b) = book(&HOUSE);
    assert_eq!(
        names(&h),
        ["Bank", "Rent", "Utilities", "Electricity", "Water"]
    );
    sort(&mut h, "number", 0);
    assert_eq!(
        names(&h),
        ["Bank", "Utilities", "Water", "Electricity", "Rent"]
    );
}

/// 254: signed amounts, ties A to Z both ways, a heading by its total.
#[test]
fn at254_balances_sort_as_amounts() {
    let (mut h, _b) = book(&[
        ("Big", "", "", "1010"),
        ("Refunds", "", "", "-250"),
        ("Middle", "", "", "900"),
        ("Zero b", "", "", "0"),
        ("Zero a", "", "", "0"),
        ("Heading", "", "", ""),
        ("Part one", "", "Heading", "500"),
        ("Part two", "", "Heading", "450"),
    ]);
    sort(&mut h, "balance", 0);
    let shown: Vec<_> = rows(&h).into_iter().skip(1).collect();
    let row = |n: &str, b: &str| (n.to_owned(), b.to_owned());
    assert_eq!(
        shown,
        [
            row("Refunds", "-250.00"),
            row("Zero a", "0.00"),
            row("Zero b", "0.00"),
            row("Middle", "900.00"),
            row("Heading", "950.00"),
            row("Part two", "450.00"),
            row("Part one", "500.00"),
            row("Big", "1,010.00"),
        ]
    );
    sort(&mut h, "balance", 0);
    assert_eq!(
        names(&h)[1..],
        [
            "Big", "Heading", "Part one", "Part two", "Middle", "Zero a", "Zero b", "Refunds"
        ]
    );
}

/// 255: without account numbers there is no Number column, and the order is by name.
#[test]
fn at255_no_numbers_no_number_column() {
    let (mut h, _b) = book(&[("beta", "", "", "0"), ("Alpha", "", "", "0")]);
    assert_eq!(names(&h), ["Bank", "Alpha", "beta"]);
    let up = ["Sort by name, sorted ascending", "Sort by balance"];
    assert_eq!(headings(&h), [up, up, up].concat());
    sort(&mut h, "name", 0);
    assert_eq!(names(&h), ["Bank", "beta", "Alpha"]);
    cmd(
        &mut h,
        "account.update",
        json!({"account": "beta", "code": "10"}),
    );
    h.run_steps(2);
    assert_eq!(headings(&h).len(), 9);
    // A search that leaves no number does not take the column away.
    search(&mut h, "alpha");
    assert_eq!(names(&h), ["Alpha"]);
    assert_eq!(headings(&h).len(), 3);
}

/// 256: the order is kept in the settings, for every book.
#[test]
fn at256_the_order_is_remembered() {
    let (mut h, _b) = book(&HOUSE);
    let rail = |h: &mut H| {
        open_pane(h, "Categories");
        let r = labels_containing(h, "Account ");
        open_pane(h, "Categories");
        r.into_iter()
            .filter(|l| !l.starts_with("Account number"))
            .collect::<Vec<_>>()
    };
    let before = rail(&mut h);
    assert!(before.len() >= 3, "{before:?}");
    show(&mut h);
    sort(&mut h, "balance", 0);
    sort(&mut h, "balance", 0);
    assert_eq!(rail(&mut h), before);
    let config = h.state().config.clone();
    assert_eq!(
        config.accounts_sort,
        AccountsSortConfig {
            column: "balance".into(),
            descending: true
        }
    );
    // After a restart, in another book.
    let stored: UserConfig =
        serde_json::from_value(serde_json::to_value(&config).unwrap()).unwrap();
    let small: [Row; 2] = [("Low", "1", "", "5"), ("High", "2", "", "50")];
    let (h, _b) = book_with(&small, stored);
    assert_eq!(names(&h), ["Bank", "High", "Low"]);
    // A column this version doesn't know, and a config from before this revision.
    let mut odd = iso_config();
    odd.accounts_sort = AccountsSortConfig {
        column: "colour".into(),
        descending: true,
    };
    let (h, _b) = book_with(&small, odd);
    assert_eq!(names(&h), ["Bank", "Low", "High"]);
    let mut old = serde_json::to_value(iso_config()).unwrap();
    old.as_object_mut().unwrap().remove("accounts_sort");
    let old: UserConfig = serde_json::from_value(old).unwrap();
    assert_eq!(old.accounts_sort, AccountsSortConfig::default());
}

/// 256: Reset MoneyKeep settings brings the default order back.
#[test]
fn at256_reset_settings_clears_the_order() {
    let mut config = iso_config();
    config.accounts_sort = AccountsSortConfig {
        column: "name".into(),
        descending: true,
    };
    let (mut app, _book) = new_book_app_with(config);
    app.set_today("2026-11-09");
    app.set_settings_folder("/home/owner/.config/MoneyKeep");
    let mut h = harness(app);
    h.state_mut().open_view_spec("settings");
    h.run();
    h.get_by_role_and_label(Role::Tab, "Advanced").click();
    h.run_steps(3);
    h.get_by_role_and_label(Role::Button, "Reset MoneyKeep settings…")
        .click();
    h.run_steps(3);
    type_into(&mut h, "Type RESET to confirm", "RESET");
    h.run_steps(2);
    h.get_by_role_and_label(Role::Button, "Reset").click();
    h.run_steps(3);
    h.state_mut()
        .finish_settings_reset(Ok("/home/owner/old.json".into()));
    h.run_steps(3);
    assert_eq!(
        h.state().config.accounts_sort,
        AccountsSortConfig::default()
    );
}

/// 257: the icon is right of the title; it and Ctrl+F open the field with focus.
#[test]
fn at257_the_search_opens_from_the_icon_and_ctrl_f() {
    let (mut h, _b) = book(&HOUSE);
    for m in ["classes", "locations"] {
        cmd(&mut h, "module.enable", json!({"module": m}));
    }
    h.run_steps(2);
    let title = h
        .query_all_by(|n| n.tag() == "heading" && n.label().as_deref() == Some("Accounts"))
        .next()
        .unwrap()
        .rect();
    let icon = h.get_by_label(ICON).rect();
    let gap = icon.left() - title.right();
    assert!((0.0..24.0).contains(&gap), "{title:?} {icon:?}");
    assert!((icon.center().y - title.center().y).abs() < 6.0);
    assert!(!has(&h, FIND));

    click(&mut h, ICON);
    h.run_steps(2);
    assert!(h.get_by_label(FIND).is_focused());
    let field = h.get_by_label(FIND).rect();
    assert!(
        field.left() >= icon.right() && field.width() >= 180.0,
        "{field:?}"
    );
    // Pressing the icon again empties and closes it.
    search(&mut h, "rent");
    click(&mut h, ICON);
    h.run_steps(2);
    assert!(!has(&h, FIND));
    assert_eq!(names(&h).len(), 5);

    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run_steps(2);
    assert!(h.get_by_label(FIND).is_focused());
    assert_eq!(value(&h, FIND), "");
    // Ctrl+F again selects the text: typing replaces it.
    search(&mut h, "rent");
    h.state_mut().blur_for_tests();
    h.run_steps(2);
    assert!(!h.get_by_label(FIND).is_focused());
    h.key_press_modifiers(Modifiers::COMMAND, Key::F);
    h.run_steps(2);
    assert!(h.get_by_label(FIND).is_focused());
    h.type_keys("water");
    h.run_steps(2);
    assert_eq!(value(&h, FIND), "water");
    assert_eq!(names(&h), ["Utilities", "Water"]);

    // Not on another tab, where Ctrl+F does nothing here.
    h.get_by_role_and_label(Role::Tab, "Classes").click();
    h.run_steps(2);
    assert!(!has(&h, ICON) && !has(&h, FIND));
    h.get_by_role_and_label(Role::Tab, "Chart of accounts")
        .click();
    h.run_steps(2);
    assert_eq!(value(&h, FIND), "water");
}

/// 258: what matches, with the rows above and below; balances stay whole.
#[test]
fn at258_a_search_shows_matches_in_their_place() {
    let (mut h, _b) = book(&HOUSE);
    for text in ["elec", "6010", "6010 elec", " ELEC "] {
        search(&mut h, text);
        assert_eq!(names(&h), ["Utilities", "Electricity"], "{text:?}");
        assert_eq!(rows(&h)[0].1, "115.00", "{text:?}");
    }
    search(&mut h, "utilities");
    assert_eq!(names(&h), ["Utilities", "Electricity", "Water"]);
    search(&mut h, "6010 water");
    assert_eq!(names(&h), [""; 0]);
    search(&mut h, "  ");
    assert_eq!(names(&h).len(), 5);
}

/// 259: only the tables with a match, archived accounts too, and the empty line.
#[test]
fn at259_tables_without_a_match_go() {
    let (mut h, _b) = book(&HOUSE);
    cmd(
        &mut h,
        "account.create",
        json!({"name": "Old water", "type": "income"}),
    );
    cmd(&mut h, "account.archive", json!({"account": "Old water"}));
    h.run_steps(2);
    search(&mut h, "rent");
    assert_eq!(names(&h), ["Rent"]);
    assert_eq!(headings(&h).len(), 3);
    search(&mut h, "old");
    assert_eq!(names(&h), ["Old water"]);
    search(&mut h, " zzz ");
    assert!(has(&h, "No accounts match “zzz”."), "{:?}", h.all_labels());
    assert!(headings(&h).is_empty());
}

/// 260: ×, Escape, and Escape with a dialog open.
#[test]
fn at260_clearing_the_search() {
    let (mut h, _b) = book(&HOUSE);
    assert!(!has(&h, "Clear search"));
    search(&mut h, "rent");
    click(&mut h, "Clear search");
    h.run_steps(2);
    assert_eq!(value(&h, FIND), "");
    assert!(h.get_by_label(FIND).is_focused());
    assert!(!has(&h, "Clear search"));

    h.type_keys("rent");
    h.run_steps(2);
    assert_eq!(names(&h), ["Rent"]);
    key(&mut h, Key::Escape);
    h.run_steps(2);
    assert_eq!(value(&h, FIND), "");
    assert_eq!(names(&h).len(), 5);
    key(&mut h, Key::Escape);
    h.run_steps(2);
    assert!(!has(&h, FIND));
    // The icon has the focus: Space opens the field again.
    h.type_keys(" ");
    h.run_steps(2);
    assert!(has(&h, FIND));

    search(&mut h, "rent");
    open_actions(&mut h, "Rent", "Edit…");
    assert!(has(&h, "Account name"));
    key(&mut h, Key::Escape);
    h.run_steps(2);
    assert!(!has(&h, "Account name"));
    assert_eq!(value(&h, FIND), "rent");
    assert_eq!(names(&h), ["Rent"]);
}

fn open_actions(h: &mut H, account: &str, entry: &str) {
    click(h, &format!("Actions for {account}"));
    h.run_steps(2);
    click(h, entry);
    h.run_steps(2);
}

/// 261: how long a search lasts.
#[test]
fn at261_the_search_lasts_while_the_book_is_open() {
    let (mut h, b) = book(&HOUSE);
    search(&mut h, "rent");
    open_actions(&mut h, "Rent", "Open register");
    assert!(!has(&h, FIND));
    click(&mut h, "Back");
    h.run_steps(2);
    assert_eq!(value(&h, FIND), "rent");
    assert_eq!(names(&h), ["Rent"]);

    click(&mut h, "New account…");
    h.run_steps(2);
    type_into(&mut h, "Account name", "Holiday fund");
    h.get_by_role_and_label(Role::Button, "Create account")
        .click();
    h.run_steps(3);
    assert_eq!(names(&h).len(), 6, "{:?}", names(&h));

    search(&mut h, "rent");
    let path = b.path.to_str().unwrap().to_owned();
    h.state_mut().close_book();
    h.state_mut().open_book(&path);
    show(&mut h);
    assert!(!has(&h, FIND));
    assert_eq!(names(&h).len(), 6);
}

/// 262: the first table's headings with the keyboard.
#[test]
fn at262_headings_with_the_keyboard() {
    let (mut h, _b) = book(&HOUSE);
    // From the search icon, Tab goes through the page.
    click(&mut h, ICON);
    h.run_steps(2);
    let mut reached = Vec::new();
    for _ in 0..40 {
        key(&mut h, Key::Tab);
        let on = h
            .query_all_by_role(Role::ColumnHeader)
            .find(mk_views::testing::Node::is_focused)
            .map(|n| (n.item_id().to_owned(), n.label().unwrap()));
        if let Some(on) = on
            && !reached.contains(&on)
        {
            reached.push(on);
        }
    }
    let labels: Vec<&str> = reached.iter().map(|r| r.1.as_str()).collect();
    assert_eq!(
        labels,
        [
            "Sort by number, sorted ascending",
            "Sort by name",
            "Sort by balance"
        ]
    );

    let name = |h: &H| {
        h.query_all_by_role(Role::ColumnHeader)
            .find(mk_views::testing::Node::is_focused)
            .and_then(|n| n.label())
    };
    for _ in 0..60 {
        if name(&h).as_deref() == Some("Sort by name") {
            break;
        }
        key(&mut h, Key::Tab);
    }
    key(&mut h, Key::Enter);
    h.run_steps(2);
    assert_eq!(name(&h).as_deref(), Some("Sort by name, sorted ascending"));
    assert_eq!(
        names(&h)[1..],
        ["Rent", "Utilities", "Electricity", "Water"]
    );
    h.type_keys(" ");
    h.run_steps(2);
    assert_eq!(name(&h).as_deref(), Some("Sort by name, sorted descending"));
    assert_eq!(
        names(&h)[1..],
        ["Utilities", "Water", "Electricity", "Rent"]
    );
}
