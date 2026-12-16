use crate::{
    bank,
    engine::{self, Pages},
    Doc, Record,
};

const STATEMENT: &str = "Name: Example Date: 03-Nov-2026, 09:34
Account Summary
Account Number    0001234567890    Branch    EGH ECOBANK EAST AIRPORT
Account Type    Current Account    Currency    USD
Total Debit    USD1,200.00    Total Credit    USD30.00
Opening Balance    USD1,500.00    Closing Balance    USD330.00
Statement From Date    01-10-2026    Statement To Date    31-10-2026
Account Statement
Transaction Date Description Reference Number Value Date Payments Deposits Balance
22-Oct-2026    Transfer    REF0102    22-Oct-2026    USD1,200.00    USD330.00";

fn records(pages: &[&str]) -> Vec<Record> {
    let mut doc = Doc {
        kind: "bank".into(),
        selected: true,
        ..Default::default()
    };
    let parsed = Pages {
        texts: pages.iter().map(|v| v.to_string()).collect(),
        ..Default::default()
    };
    engine::rows(&mut doc, 0, "2026-10", Ok(parsed), &Default::default())
}

#[test]
fn statement_labels_supply_the_cutoff_not_the_print_or_transaction_day() {
    let rows = records(&[STATEMENT]);
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(r.account, "0001234567890");
    assert_eq!(r.currency, "USD");
    assert_eq!(r.bank, "ECOBANK");
    assert_eq!(r.date, "2026-10-31");
    assert_eq!(r.opening_balance.as_deref(), Some("1500.00"));
    assert_eq!(r.amounts, ["330.00"]);
    assert_eq!(r.state, "auto", "{:?}", r.issues);
    assert!(r.evidence.iter().any(|v| v.contains("STATEMENT TO DATE")));
}

#[test]
fn statement_accepts_continuation_pages_and_adjacent_labels() {
    let first = STATEMENT
        .replace("USD", "GHS")
        .replace("Statement To Date", "\nStatement To Date:");
    let rows = records(&[
        &first,
        "continued\n15-Oct-2026 Deposit GHS30.00 GHS1,530.00",
        "3 03 Nov 2026, 09:34",
    ]);
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!((r.page, r.end_page), (1, 3));
    assert_eq!(r.date, "2026-10-31");
    assert_eq!(r.currency, "GHS");
    assert_eq!(r.amounts, ["330.00"]);
    assert!(r.ready(), "{:?}", r.issues);
    assert!(r.evidence.iter().any(|v| v.contains("STATEMENT TO DATE")));
}

#[test]
fn statement_missing_wrong_or_inconsistent_evidence_needs_review() {
    for page in [
        STATEMENT.replace("Statement To Date", "Payment Date"),
        STATEMENT.replace("31-10-2026", "28-10-2026"),
        STATEMENT.replace("01-10-2026", "01-11-2026"),
        STATEMENT.replace("USD30.00", "USD29.99"),
    ] {
        let r = records(&[&page]).remove(0);
        assert!(!r.ready());
    }
    let wrong_month = bank::parse(&[STATEMENT.into()], "2026-11");
    assert!(wrong_month[0].date.is_empty());
    assert!(wrong_month[0].amounts[0].is_empty());
}

const HEADER: &str = "Account Balances Report
Report Date/Time: 11/03/2026 09:39:29 AM
Financial Institution    : Ecobank Ghana
Sn    Account Number    Account Name    Opening Available    Opening Ledger    Total Credits    Total Debits Account Type";
const ROW: &str="0000123456789    EXAMPLE LTD    USD 501.10    USD 1,002.20    USD 0.00    USD 0.00 Current Account";

#[test]
fn duplicate_serials_give_one_ledger_candidate_without_promoting_it() {
    let page = format!("{HEADER}\n1    {ROW}\nTREASURY MARGIN\nACCOUNT\n2    {ROW}\n--- End Of Report ---\nPage 1 of 1");
    let rows = records(&[&page]);
    assert_eq!(rows.len(), 1);
    let r = &rows[0];
    assert_eq!(r.layout, "ecobank-opening");
    assert_eq!(r.account, "0000123456789");
    assert_eq!(r.currency, "USD");
    assert_eq!(r.candidates, ["1002.20"]);
    assert_eq!(r.report_date, "2026-11-03");
    assert_eq!(r.state, "pending");
    assert_eq!(r.amounts, [""]);
    assert!(r.date.is_empty() && r.opening_balance.is_none());
    assert_eq!(
        r.evidence
            .iter()
            .filter(|line| line.contains("0000123456789"))
            .count(),
        2
    );
}

#[test]
fn inconsistent_or_incomplete_repeated_rows_never_supply_a_single_candidate() {
    for other in [
        ROW.replace("1,002.20", "1,002.21"),
        ROW.replace("USD", "GHS"),
        ROW.replace("USD 501.10", ""),
        ROW.replace("USD 1,002.20", "GHS 1,002.20"),
    ] {
        let page = format!("{HEADER}\n1 {ROW}\n2 {other}");
        let rows = records(&[&page]);
        assert_eq!(rows.len(), 1);
        assert!(rows[0].candidates.is_empty());
        assert!(!rows[0].ready() && rows[0].amounts[0].is_empty());
    }
}

#[test]
fn distinct_opening_accounts_keep_separate_amounts_and_zero() {
    let second = ROW
        .replace("0000123456789", "0000123456790")
        .replace("USD", "GHS")
        .replace("1,002.20", "0.00");
    let page = format!("{HEADER}\n1 {ROW}\n2 {second}");
    let rows = records(&[&page]);
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].candidates, ["1002.20"]);
    assert_eq!(rows[1].currency, "GHS");
    assert_eq!(rows[1].candidates, ["0.00"]);
    assert!(rows.iter().all(|r| r.date.is_empty() && !r.ready()));
}
