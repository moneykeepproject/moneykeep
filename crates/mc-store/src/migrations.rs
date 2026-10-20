//! Ordered, append-only schema migrations.
//!
//! Never edit a migration that has shipped; add a new one. The schema version is
//! stored in SQLite's `user_version` pragma and each applied migration is also
//! recorded in `schema_migration` for diagnostics.

pub(crate) struct Migration {
    pub version: i64,
    pub name: &'static str,
    pub sql: &'static str,
}

pub(crate) const MIGRATIONS: &[Migration] = &[
    Migration {
        version: 1,
        name: "book, settings, audit log",
        sql: r#"
CREATE TABLE schema_migration (
    version     INTEGER PRIMARY KEY,
    name        TEXT NOT NULL,
    applied_at  TEXT NOT NULL
);

-- Exactly one row: the book this file holds.
CREATE TABLE book (
    id              TEXT PRIMARY KEY,
    name            TEXT NOT NULL,
    base_currency   TEXT NOT NULL,
    created_at      TEXT NOT NULL,
    closing_date    TEXT,
    singleton       INTEGER NOT NULL DEFAULT 1 UNIQUE CHECK (singleton = 1)
);

-- Per-book module toggles and module settings, as typed JSON values.
CREATE TABLE book_setting (
    module      TEXT NOT NULL,
    key         TEXT NOT NULL,
    value_json  TEXT NOT NULL,
    changed_by  TEXT NOT NULL,
    changed_at  TEXT NOT NULL,
    PRIMARY KEY (module, key)
);

-- Append-only record of every state-changing command.
CREATE TABLE audit_log (
    seq         INTEGER PRIMARY KEY AUTOINCREMENT,
    at          TEXT NOT NULL,
    actor       TEXT NOT NULL,
    command     TEXT NOT NULL,
    args_json   TEXT NOT NULL,
    result_json TEXT NOT NULL
);

CREATE TRIGGER audit_log_no_update BEFORE UPDATE ON audit_log
BEGIN SELECT RAISE(ABORT, 'audit_log is append-only'); END;

CREATE TRIGGER audit_log_no_delete BEFORE DELETE ON audit_log
BEGIN SELECT RAISE(ABORT, 'audit_log is append-only'); END;
"#,
    },
    Migration {
        version: 2,
        name: "accounts, transactions, splits",
        sql: r#"
-- Chart of accounts. Name rules (trimmed, no ':', unique among siblings ignoring
-- case) are enforced by the command layer.
CREATE TABLE account (
    id          TEXT PRIMARY KEY,
    name        TEXT NOT NULL,
    type        TEXT NOT NULL CHECK (type IN ('asset','liability','equity','income','expense')),
    subtype     TEXT NOT NULL,
    parent_id   TEXT REFERENCES account (id),
    commodity   TEXT NOT NULL,
    code        TEXT UNIQUE,
    description TEXT,
    placeholder INTEGER NOT NULL DEFAULT 0 CHECK (placeholder IN (0, 1)),
    archived    INTEGER NOT NULL DEFAULT 0 CHECK (archived IN (0, 1)),
    created_at  TEXT NOT NULL
);
CREATE INDEX account_parent ON account (parent_id);

-- Amounts are exact decimals stored as text; dates are YYYY-MM-DD text.
CREATE TABLE txn (
    id          TEXT PRIMARY KEY,
    date        TEXT NOT NULL,
    currency    TEXT NOT NULL,
    payee       TEXT,
    number      TEXT,
    memo        TEXT,
    status      TEXT NOT NULL CHECK (status IN ('posted', 'voided')),
    void_reason TEXT,
    reverses    TEXT,
    entered_at  TEXT NOT NULL
);
CREATE INDEX txn_order ON txn (date, entered_at, id);

CREATE TABLE split (
    txn_id      TEXT NOT NULL REFERENCES txn (id) ON DELETE CASCADE,
    idx         INTEGER NOT NULL,
    account_id  TEXT NOT NULL REFERENCES account (id),
    value       TEXT NOT NULL,
    quantity    TEXT NOT NULL,
    memo        TEXT,
    reconcile   TEXT NOT NULL CHECK (reconcile IN ('n', 'c', 'r')),
    PRIMARY KEY (txn_id, idx)
);
CREATE INDEX split_account ON split (account_id);

-- An account "has had a split" if it has a live split or appears here: a split that
-- was removed by an edit or a delete. `seq` is the audit entry that removed it, so
-- undoing that entry can remove exactly these rows.
CREATE TABLE account_usage (
    account_id  TEXT NOT NULL REFERENCES account (id),
    txn_id      TEXT NOT NULL,
    seq         INTEGER
);
CREATE INDEX account_usage_account ON account_usage (account_id);
CREATE INDEX account_usage_seq ON account_usage (seq);

-- The default "Opening Balances" account of the book.
ALTER TABLE book ADD COLUMN opening_account_id TEXT REFERENCES account (id);

-- Books created before this migration get their default account now.
INSERT INTO account (id, name, type, subtype, commodity, created_at)
SELECT lower(hex(randomblob(4)) || '-' || hex(randomblob(2)) || '-4' ||
             substr(hex(randomblob(2)), 2) || '-8' || substr(hex(randomblob(2)), 2) || '-' ||
             hex(randomblob(6))),
       'Opening Balances', 'equity', 'opening-balances', base_currency, created_at
FROM book;
UPDATE book SET opening_account_id = (SELECT id FROM account LIMIT 1);
"#,
    },
    Migration {
        version: 3,
        name: "audit snapshots and undo links",
        sql: r#"
-- Adding columns does not touch existing rows' content; rows stay append-only.
ALTER TABLE audit_log ADD COLUMN before_json TEXT;
ALTER TABLE audit_log ADD COLUMN after_json TEXT;
ALTER TABLE audit_log ADD COLUMN undoes INTEGER REFERENCES audit_log (seq);
ALTER TABLE audit_log ADD COLUMN redoes INTEGER REFERENCES audit_log (seq);
CREATE INDEX audit_log_undoes ON audit_log (undoes);
CREATE INDEX audit_log_actor ON audit_log (actor, seq);
"#,
    },
    Migration {
        version: 4,
        name: "import, rules, CSV profiles, statements, reconciliation",
        sql: r#"
-- Fingerprint of the downloaded row a split came from or was matched to.
ALTER TABLE split ADD COLUMN import_fingerprint TEXT;
CREATE INDEX split_fingerprint ON split (account_id, import_fingerprint);

-- Import and reconciliation entities are JSON documents with an indexed group key
-- (batch id or account id) and an order key. The command layer owns their shape.
CREATE TABLE import_batch (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE import_row (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE import_account_map (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE statement (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE csv_profile (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE rule (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE reconciliation (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE INDEX import_row_grp ON import_row (grp, ord);
CREATE INDEX statement_grp ON statement (grp, ord);
CREATE INDEX reconciliation_grp ON reconciliation (grp, ord);
"#,
    },
    Migration {
        version: 5,
        name: "schedules, schedule occurrences, budgets",
        sql: r#"
-- JSON documents like the import tables. Occurrences are grouped by schedule id;
-- only entered and skipped occurrences are stored.
CREATE TABLE schedule (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE schedule_occurrence (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE budget (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE INDEX schedule_occurrence_grp ON schedule_occurrence (grp, ord);
"#,
    },
    Migration {
        version: 6,
        name: "securities, prices, investment transaction metadata",
        sql: r#"
-- JSON documents like the other module tables. Prices are grouped by security id and
-- ordered by date; investment metadata is keyed by transaction id and grouped by
-- security id. Lots are derived data and are not stored.
CREATE TABLE security (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE price (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE inv_txn (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE INDEX price_grp ON price (grp, ord);
CREATE INDEX inv_txn_grp ON inv_txn (grp, ord);
"#,
    },
    Migration {
        version: 7,
        name: "investment import rows, security mappings, investment profiles",
        sql: r#"
-- Staged investment rows are grouped by batch id; security mappings are keyed by the
-- file's source security key; investment profiles by their lower-cased name.
CREATE TABLE inv_import_row (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE import_security_map (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE TABLE inv_profile (id TEXT PRIMARY KEY, grp TEXT, ord INTEGER NOT NULL DEFAULT 0, json TEXT NOT NULL);
CREATE INDEX inv_import_row_grp ON inv_import_row (grp, ord);
"#,
    },
];

/// Latest schema version this build understands.
pub(crate) fn latest_version() -> i64 {
    MIGRATIONS.last().map_or(0, |m| m.version)
}
