//! The plain-words title of every change (history-page.md, "Titles").

use serde_json::Value;

use super::entry::Entry;
use super::values::{s, words};

/// Shown for a command that has no title. A test keeps every changing command of the
/// registry, and every session and migration record, out of it.
pub(crate) const OTHER: &str = "Other change";

/// The title of an entry; for an undo or a redo, `of` is the entry it reversed or
/// re-applied.
pub(crate) fn title(e: &Entry, of: Option<&Entry>) -> String {
    let inner = || of.map_or_else(|| OTHER.to_owned(), |o| title(o, None));
    match e.head.command.as_str() {
        "history.undo" => format!("Undid: {}", inner()),
        "history.redo" => format!("Redid: {}", inner()),
        c if c.starts_with("migration.") => "Updated book for a new version of MoneyKeep".into(),
        c => special(c, e)
            .or_else(|| fixed(c).map(str::to_owned))
            .or_else(|| pattern(c, e))
            .unwrap_or_else(|| OTHER.to_owned()),
    }
}

fn noun(prefix: &str, e: &Entry) -> Option<&'static str> {
    Some(match prefix {
        "account" => "account",
        "txn" => "transaction",
        "party" => {
            if e.only_vendor() {
                "vendor"
            } else {
                "customer"
            }
        }
        "item" => "item",
        "tax_rate" => "sales tax rate",
        "invoice" => "invoice",
        "estimate" => "estimate",
        "payment" => "customer payment",
        "deposit" => "deposit",
        "credit_memo" => "credit memo",
        "vendor_credit" => "vendor credit",
        "bill" => "bill",
        "bill_payment" => "bill payment",
        "po" => "purchase order",
        "class" => "class",
        "location" => "location",
        "fund" => "fund",
        "template" => "document template",
        "expense" => "expense",
        "receipt" => "receipt",
        "vehicle" => "vehicle",
        "trip" => "trip",
        "saved_trip" => "saved trip",
        "saved_txn" => "saved transaction",
        "mileage_rate" => "mileage rate",
        "subscription" => {
            if e.recurring_bill() {
                "recurring bill"
            } else {
                "subscription"
            }
        }
        "project" => "project",
        "budget" => "budget",
        "dashboard" => "dashboard",
        "schedule" => {
            if e.recurring_invoice() {
                "recurring invoice"
            } else {
                "scheduled transaction"
            }
        }
        "rule" => "import rule",
        "security" => "security",
        _ => return None,
    })
}

/// "Added invoice", "Made item inactive", "Applied credit memo".
fn pattern(command: &str, e: &Entry) -> Option<String> {
    let (prefix, verb) = command.split_once('.')?;
    let noun = noun(prefix, e)?;
    let past = match verb {
        "create" => "Added",
        "update" => "Changed",
        "delete" => "Deleted",
        "void" => "Voided",
        "duplicate" => "Copied",
        "apply" => "Applied",
        "unapply" => "Removed applied",
        "set_active" => {
            let on = e.body.args.get("active").and_then(Value::as_bool);
            let state = if on == Some(false) {
                "inactive"
            } else {
                "active"
            };
            return Some(format!("Made {noun} {state}"));
        }
        _ => return None,
    };
    Some(format!("{past} {noun}"))
}

/// Titles that depend on what the entry holds.
fn special(command: &str, e: &Entry) -> Option<String> {
    let args = &e.body.args;
    let result = &e.body.result;
    let either = |key: &str| {
        let a = s(args, key);
        if a.is_empty() { s(result, key) } else { a }
    };
    let count = |v: &Value, key: &str| v.get(key).and_then(Value::as_array).map_or(0, Vec::len);
    let pick = |yes: bool, a: &str, b: &str| Some(if yes { a } else { b }.to_owned());
    match command {
        "txn.set_reconcile" => {
            let mut states: Vec<&str> = args
                .get("splits")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .map(|x| s(x, "state"))
                .collect();
            states.sort_unstable();
            states.dedup();
            let title = match states.as_slice() {
                ["c"] => "Marked cleared",
                ["n"] => "Marked uncleared",
                ["r"] => "Marked reconciled",
                _ => "Changed cleared status",
            };
            Some(title.into())
        }
        "opening.started_from_zero" => {
            let off = result.get("opening_none").and_then(Value::as_bool) == Some(false)
                || args.get("on").and_then(Value::as_bool) == Some(false);
            pick(
                off,
                "Removed started from zero",
                "Marked account as started from zero",
            )
        }
        "inv.ignore_row" => pick(
            args.get("ignored").and_then(Value::as_bool) == Some(false),
            "Brought back brokerage activity",
            "Ignored brokerage activity",
        ),
        "estimate.set_status" => Some(format!("Marked estimate {}", words(either("status")))),
        "project.set_status" => Some(format!("Marked project {}", words(either("status")))),
        "subscription.set_status" => {
            let what = noun("subscription", e)?;
            Some(format!("Marked {what} {}", words(either("status"))))
        }
        "po.set_status" => Some(
            match either("status") {
                "closed" => "Closed purchase order",
                "cancelled" | "canceled" => "Cancelled purchase order",
                _ => "Opened purchase order",
            }
            .into(),
        ),
        "bill.pay" => pick(count(result, "applied") > 1, "Paid bills", "Paid bill"),
        "bill.pay_many" => pick(count(args, "bills") == 1, "Paid bill", "Paid bills"),
        "schedule.pause" if e.recurring_invoice() => Some("Paused recurring invoice".into()),
        "schedule.resume" if e.recurring_invoice() => Some("Resumed recurring invoice".into()),
        "connect.link_account" => pick(
            s(args, "account").trim().is_empty(),
            "Ignored bank account",
            "Linked bank account",
        ),
        "book.set_closing_date" => pick(
            s(args, "date").is_empty(),
            "Removed closing date",
            "Set closing date",
        ),
        c if c.starts_with("capture.") && c != "capture.collect" => {
            Some("Changed phone capture setup".into())
        }
        _ => None,
    }
}

fn fixed(command: &str) -> Option<&'static str> {
    Some(match command {
        "txn.unvoid" => "Restored transaction",
        "txn.reverse" => "Reversed transaction",
        "txn.set_project" => "Set project on transactions",
        "txn.set_vendor" => "Linked transaction to vendor",
        "account.move" => "Moved account",
        "account.archive" => "Archived account",
        "account.unarchive" => "Unarchived account",
        "chart.add" => "Added accounts from a chart",
        "opening.apply" => "Set opening balance",
        "opening.inv_apply" => "Set opening holdings",
        "opening.set_basis" => "Set cost basis of opening holding",
        "import.stage" => "Read file for import",
        "import.commit" => "Added import to books",
        "import.discard" => "Closed import without adding it",
        "import.refresh" => "Checked import again",
        "import.set_row" | "import.set_inv_row" => "Changed a row in an import",
        "import.map_account" => "Chose account for import",
        "import.map_name" => "Matched a name in an import",
        "import.set_security" => "Chose security for import",
        "import.add_holding_row" => "Added a holdings row to an import",
        "import.create_lists" => "Added lists from an import",
        "csv.profile_save" => "Saved CSV import profile",
        "csv.profile_import" => "Imported CSV import profile",
        "csv.profile_delete" => "Deleted CSV import profile",
        "inv_profile.save" => "Saved investment import profile",
        "inv_profile.delete" => "Deleted investment import profile",
        "definition.install" => "Installed definition file",
        "definition.uninstall" => "Removed definition file",
        "rule.reorder" => "Changed order of import rules",
        "reconcile.start" => "Started reconciling",
        "reconcile.select" => "Ticked while reconciling",
        "reconcile.unselect" => "Unticked while reconciling",
        "reconcile.finish" => "Finished reconciling",
        "reconcile.cancel" => "Cancelled reconciling",
        "reconcile.undo_last" => "Undid last reconciliation",
        "inv.buy" | "inv.bond_buy" => "Bought investment",
        "inv.sell" | "inv.bond_sell" => "Sold investment",
        "inv.dividend" => "Recorded dividend",
        "inv.interest" => "Recorded interest",
        "inv.fee" => "Recorded investment fee",
        "inv.reinvest" => "Reinvested dividend",
        "inv.return_of_capital" => "Recorded return of capital",
        "inv.shares_in" => "Moved shares in",
        "inv.shares_out" => "Moved shares out",
        "inv.transfer_lots" => "Moved holdings between accounts",
        "inv.split" => "Recorded stock split",
        "inv.merger" => "Recorded merger",
        "inv.spinoff" => "Recorded spin-off",
        "inv.symbol_change" => "Changed symbol",
        "inv.cash_in_lieu" => "Recorded cash for a fractional share",
        "inv.bond_interest" => "Recorded bond interest",
        "inv.bond_redeem" => "Recorded redemption",
        "inv.bond_reminders" => "Added interest reminders",
        "inv.option_buy" => "Bought options",
        "inv.option_sell" => "Sold options",
        "inv.option_write" => "Wrote options",
        "inv.option_cover" => "Bought back written options",
        "inv.option_exercise" => "Exercised options",
        "inv.option_assigned" => "Recorded assigned options",
        "inv.option_expire" => "Recorded expired options",
        "inv.crypto_swap" => "Swapped coins",
        "inv.crypto_reward" => "Recorded coin reward",
        "inv.crypto_fee" => "Recorded coin fee",
        "inv.update" => "Changed investment transaction",
        "inv.record_row" => "Recorded brokerage activity",
        "inv.link_row" => "Linked brokerage activity to a transaction",
        "inv.dismiss_kind_hint" | "connect.dismiss" => "Dismissed a notice",
        "security.link_wash_group" => "Linked similar securities",
        "security.unlink_wash_group" => "Unlinked similar securities",
        "price.set" => "Set price",
        "price.import" => "Imported prices",
        "invoice.finalize" => "Opened invoice",
        "estimate.convert" => "Turned estimate into invoice",
        "payment.receive" => "Received customer payment",
        "customer.refund" => "Refunded customer",
        "late_fee.assess" => "Charged late fees",
        "sales_tax.pay" => "Paid sales tax",
        "vendor.refund_received" => "Received vendor refund",
        "po.receive" => "Received purchase order",
        "fund.release" => "Released restricted funds",
        "fund.transfer" => "Moved money between funds",
        "template.set_logo" => "Set template logo",
        "template.clear_logo" => "Removed template logo",
        "budget.set_line"
        | "budget.set_month"
        | "budget.remove_line"
        | "budget.apply_suggestion" => "Changed budget",
        "saved_txn.enter" => "Added transaction",
        "saved_txn.from_txn" => "Added saved transaction",
        "schedule.enter" => "Entered scheduled transaction",
        "schedule.run_due" => "Entered scheduled transactions",
        "schedule.skip" => "Skipped scheduled transaction",
        "schedule.pause" => "Paused scheduled transaction",
        "schedule.resume" => "Resumed scheduled transaction",
        "schedule.from_txn" => "Added scheduled transaction",
        "schedule.from_invoice" => "Added recurring invoice",
        "expense.post" => "Posted expense",
        "expense.mark_reported" => "Marked expenses as reported",
        "expense.record_reimbursement" => "Recorded reimbursement",
        "receipt.add" => "Added receipt",
        "receipt.link" => "Attached receipt",
        "receipt.unlink" => "Detached receipt",
        "vehicle.set_odometer" => "Set odometer readings",
        "mileage_rate.set" => "Set mileage rate",
        "mileage.reapply_rates" => "Applied mileage rates again",
        "trip.post" => "Posted trip",
        "subscription.answer" => "Answered a suggestion",
        "subscription.restore_suggestion" => "Brought back a suggestion",
        "subscription.still_active" => "Confirmed subscription is active",
        "subscription.add_charge" => "Added subscription charge",
        "subscription.remove_charge" => "Removed subscription charge",
        "subscription.set_reason" => "Noted reason for a price change",
        "subscription.review_answer" => "Reviewed subscription",
        "subscription.make_bill" => "Made a bill from a subscription",
        "subscription.dismiss_alert" | "project.dismiss_alert" => "Dismissed an alert",
        "project.set_fund_on_tagged" => "Set fund on project transactions",
        "project.billable_lines" => "Prepared billable costs",
        "connect.add" => "Added connection",
        "connect.add_manual_account" => "Added account to connection",
        "connect.sync" | "connect.answer_challenge" => "Synced bank feed",
        "connect.set_label" => "Renamed connection",
        "connect.set_ofx_profile" => "Changed connection settings",
        "connect.enable" => "Turned connection on",
        "connect.disable" => "Turned connection off",
        "connect.disconnect" => "Disconnected",
        "connect.resume" => "Finished setting up connection",
        "connect.delete_credential" => "Deleted unused sign-in",
        "processor.set" => "Changed payment processor settings",
        "capture.collect" => "Collected from phones",
        "dashboard.reorder" => "Changed dashboard order",
        "dashboard.move_blocks" => "Changed dashboard layout",
        "dashboard.set_startup" => "Set startup dashboard",
        "dashboard.reset_home" => "Reset Home",
        "dashboard.add_block" => "Added dashboard block",
        "dashboard.update_block" => "Changed dashboard block",
        "dashboard.remove_block" => "Removed dashboard block",
        "module.enable" => "Turned feature on",
        "module.disable" => "Turned feature off",
        "setting.set" | "module.set_setting" => "Changed setting",
        "book.create" => "Created book",
        "book.update_profile" => "Changed book name or look",
        "book.set_icon_image" | "book.set_picture" => "Set book picture",
        "book.clear_icon_image" => "Removed book picture",
        "book.encrypted" => "Protected book with a password",
        "book.password_changed" => "Changed password",
        "book.recovery_key_changed" => "Changed recovery key",
        "book.decrypted" => "Removed password protection",
        crate::ai_access::CHANGED_RECORD => "Changed AI assistant access",
        crate::ai_access::SESSION_ALLOWED_RECORD => "Allowed AI assistant",
        _ => return None,
    })
}
