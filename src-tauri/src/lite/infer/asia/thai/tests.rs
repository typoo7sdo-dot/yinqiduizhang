use super::*;
fn one(s: &str) -> Row {
    let mut rows = parse(&[s.into()]).expect("known layout");
    assert_eq!(rows.len(), 1);
    rows.remove(0)
}
#[test]
fn hsbc_sheet_keeps_text_account_and_closing_pair() {
    let s="Account number\tClosing ledger balance\tBIC\tCurrency\tAccount name\tClosing ledger brought forward from\tCurrent ledger balance\n000010-2\t-20.35\tHSBCTHBK\tTHB\tDemo Co\t31/03/2024\t99.00";
    let r = one(s);
    assert_eq!(
        (&*r.account, &*r.balance, &*r.date),
        ("000010-2", "-20.35", "2024-03-31")
    );
    assert_eq!(r.proof.closing, "-20.35");
    assert!(r.issues.is_empty());
    let conflict = one(&format!(
        "{s}\n000010-2\t-20.36\tHSBCTHBK\tTHB\tDemo Co\t31/03/2024\t99.00"
    ));
    assert!(conflict.balance.is_empty());
    assert_eq!(conflict.candidates.len(), 2);
    assert!(!conflict.issues.is_empty());
}
#[test]
fn hsbc_descending_period_rechecks_each_line_not_current_ledger() {
    let s="|    Statement details\nAccount number    000-999-001  From 03 Apr 2024\nBIC    HSBCTHBK\nCurrency    THB\nCurrent ledger balance    70.00\nSpecified date range    01 Mar 2024 to 31 Mar 2024\nBalance as at close 28 Mar 2024    4.75\nA    28 Mar 2024    -5.25    4.75 13:00    28 Mar 2024\nBalance brought forward 28 Mar 2024    10.00\n02 Apr 2024 | Account number 000-999-001    Page    1    of    1";
    let r = one(s);
    assert_eq!(
        (&*r.date, &*r.balance, &*r.proof.debit),
        ("2024-03-31", "4.75", "5.25")
    );
    assert!(r.issues.is_empty(), "{:?}", r.issues);
    assert!(!one(&s.replace("-5.25", "-5.26")).issues.is_empty());
    assert!(!one(&s.replace("of    1", "of    2")).issues.is_empty());
}
#[test]
fn no_account_never_promotes_remittance_or_movement_to_a_statement() {
    let s="Date\tTime/Ent.Date\tDescription\tWithdrawal\tDeposit\tOutstanding Balance\n05-Mar-2024\t12:00\tTo 9990001\t10\t\t83.10\n06-Mar-2024\t13:30\tFrom BBL 808080\t\t9\t92.10";
    let r = one(s);
    assert!(r.account.is_empty() && r.bank.is_empty() && !r.issues.is_empty());
    assert_eq!((&*r.balance, &*r.date), ("92.10", "2024-03-06"));
    let bad = one(&format!("{s}\n12-XXX-2024\t13:00\ttext\t\t9\t101.10"));
    assert!(bad.balance.is_empty());
    assert!(
        parse(&["Deposit to UOB 1234567\nAccount Number\nMovement Details THB".into()]).is_none()
    );
}
#[test]
fn bangkok_snapshot_does_not_substitute_the_requested_month_or_available() {
    let s="FCD Account Balance Summary\n(As at 03/04/2024 17:00)\nAccount Number    Ledger Balance    Account Balance\n00110022    One Co.    0.00    150.00    03/04/2024    USD\n00110023    Two Ltd.    -2.50    100.00    02/04/2024    CNY\nBangkok Bank Public Company Limited";
    let v = parse(&[s.into()]).unwrap();
    assert_eq!(v.len(), 2);
    assert_eq!(
        (&*v[0].balance, &*v[1].balance, &*v[1].date),
        ("0.00", "-2.50", "2024-04-03")
    );
    assert!(v.iter().all(|r| !r.issues.is_empty()));
}
#[test]
fn igtb_splits_explicit_accounts_and_fails_closed_on_unbalanced_or_filtered_summary() {
    let s="Account No: 000001 國家/地區 Country/Region: THAILAND\nAccount Type: Bank Of China Overseas Branch A/C Currency: THB\nDebit/Credit: ALL\nTransaction Date-Start Date: 01 Mar 2024 Transaction Date-End Date: 31 Mar 2024\nMinimum Amount: -------- Maximum Amount: --------\nGross Credit Amount: THB 3.00 Gross Debit Amount: THB 5.00\nOpening Ledger Balance: THB 2.00 Closing Ledger Balance: THB 0.00";
    let rows = parse(&[
        s.into(),
        "Transaction Records".into(),
        s.replace("000001", "000002").replace("5.00", "5.01"),
    ])
    .unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(rows[0].balance, "0.00");
    assert_eq!(rows[1].account, "000002");
    assert_eq!(rows[1].page, 3);
    assert!(rows[0].issues.is_empty());
    assert!(rows[1].balance.is_empty() && !rows[1].issues.is_empty());
    assert!(!one(&s.replace("ALL", "Debit")).issues.is_empty());
    assert!(
        !one(&s.replace("Closing Ledger Balance: THB", "Closing Ledger Balance: CNY"))
            .issues
            .is_empty()
    );
}
#[test]
fn mizuho_book_not_pending_and_ocbc_ledger_not_available() {
    let s="Mizuho Bank, Ltd. Bangkok Branch\nOutstanding Balance as of    31/03/2024\nAccount Number    CCY    Balance Book    Pending Ref.No.\nH001000    JPY    123,000.00\nRemark Pending Fund";
    let r = one(s);
    assert_eq!(
        (&*r.account, &*r.currency, &*r.balance),
        ("H001000", "JPY", "123000.00")
    );
    let s = "OCBC";
    let p=format!("Daily Statement of Account - Details\nFrom 01 Mar 2024 To 31 Mar 2024\nAccount Number    00008765 - THB    Opening Balance    20.00    01-Mar-2024\nAccount Name    Demo    Ledger Balance    12.00    31-Mar-2024\nDebits    1    Amount    10.00    Available Balance    100.00\nCredits    3    Amount    2.00    Total Hold Amount    -\n{s}");
    assert_eq!(one(&p).proof.computed, "12.00");
    assert!(one(&p).issues.is_empty());
    assert!(one(&p.replace("12.00", "12.01")).balance.is_empty());
}
#[test]
fn kbank_zero_activity_still_has_opening_and_closing_balances() {
    let s="Account Number 111-2-33221-4\nPeriod    01/03/2024 - 31/03/2024\nEnding Balance    99.65\nTotal Withdrawal 0 Items    0.00\nTotal Deposit 0 Items    0.00\nEnt.Date    (THB)\n01-03-24    Beginning Balance    99.65\nIssued by K-Cash Connect Plus";
    assert!(one(&s.replace("Ent.Date    (THB)", "TT REMIT (USD)"))
        .currency
        .is_empty());
    assert!(!one(&s.replace("01/03/2024", "31/02/2024"))
        .issues
        .is_empty());
    assert!(!one(&s.replace("01/03/2024", "01/04/2024"))
        .issues
        .is_empty());

    let r = one(s);
    assert_eq!(r.balance, "99.65");
    assert_eq!(r.proof.debit, "0.00");
    assert_eq!(
        one(&s.replace("Number ", "Number6    ")).account,
        "111-2-33221-4"
    );
    assert!(one(&s.replace("111-2", "1111-2")).account.is_empty());
    assert!(r.issues.is_empty());
    assert!(
        one(&s.replace("Beginning Balance    99.65", "Beginning Balance    99.66"))
            .balance
            .is_empty()
    );
}

#[test]
fn uob_prefers_last_statement_date_over_header_and_next_month_timestamp() {
    let first="UOB\nAccount Details\nCompany ID:    EXAMPLE    Account Number:    0001230000\nAccount Name:    Demo    Ledger Balance:    300.00\nAccount Currency:    THB\nMovement Details - From: 01 Mar 2024 To: 31 Mar 2024";
    let last="31/03/2024 31/03/2024 31/03/2024 Receipt 4.78 0.00 14.78\n31/03/2024 31/03/2024 01/04/2024 Interest tax 0.00 0.09 14.69\nTotal in Account Currency    4.78    0.09";
    let rows = parse(&[first.into(), last.into()]).unwrap();
    let r = &rows[0];
    assert_eq!(
        (&*r.date, &*r.balance, &*r.proof.credit, &*r.proof.debit),
        ("2024-03-31", "14.69", "4.78", "0.09")
    );
    assert_eq!(r.candidates, ["14.69", "300.00"]);
    assert!(!r.issues.is_empty());
    assert!(r.proof.computed.is_empty());
    let rows = parse(&[first.into(), last.replace("14.69", "?")]).unwrap();
    assert!(rows[0].balance.is_empty());
}
