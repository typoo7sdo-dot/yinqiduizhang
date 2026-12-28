use super::*;

fn one(text: &str) -> Row {
    let mut result = parse(&[text.into()], "2028-02").expect("layout");
    assert_eq!(result.len(), 1);
    result.pop().unwrap()
}

#[test]
fn non_statements_are_not_account_sources() {
    for input in [
        "Bank Report - Reconciled\nDate From : 01/02/2028\nBank Balance: 100.00",
        "余额日期 历史余额 直联银行",
        "现金收支管理表\n余额",
    ] {
        assert!(parse(&[input.into()], "").unwrap().is_empty());
    }
    assert!(parse(
        &["Deposit Advice\nUOB branch\nAvailable Balance 33.00".into()],
        ""
    )
    .is_none());
}

#[test]
fn boc_closing_with_zero_and_yen_precision() {
    let text="中国银行东京分行\nSTATEMENT OF ACCOUNT/账户明细单\nAccount No./账号:000990010\nCurrency/币种:JPY\n起始日期:20240201\n截止日期:20240229\n上期余额:1,200\n本期余额:0\n借方发生额合计:1,300 贷方发生额合计:100";
    let r = one(text);
    assert_eq!(r.account, "000990010");
    assert_eq!(r.date, "2024-02-29");
    assert_eq!(r.balance, "0");
    assert_eq!(r.proof.computed, "0");
    assert!(r.issues.is_empty());
    let bad = one(&text.replace("1,300", "1,299"));
    assert!(bad.balance.is_empty());
    assert_eq!(bad.proof.closing, "0");
    assert_eq!(bad.proof.computed, "1");
    assert!(!bad.issues.is_empty());
}

#[test]
fn igtb_binds_currency_in_the_summary_not_transaction_order() {
    let t="iGTB Account Activity\nAccount No: 000900010 Country/Region: MALAYSIA\nBank Of China Overseas Branch A/C Currency: MYR\nDebit/Credit: ALL\nMinimum Amount: -------- Maximum Amount: --------\nTransaction Date-Start Date: 01 Apr 2028 Transaction Date-End Date: 30 Apr 2028\nGross Credit Amount: MYR 10.01 Gross Debit Amount: MYR 12.00\nOpening Ledger Balance: MYR 7.00 Closing Ledger Balance: MYR 5.01";
    assert_eq!(one(t).balance, "5.01");
    assert!(!one(&t.replace("MYR 10.01", "USD 10.01")).issues.is_empty());
    assert!(!one(&t.replace("ALL", "CR")).issues.is_empty());
}

#[test]
fn ocbc_ledger_beats_available_and_conflicting_pages_do_not_mix() {
    let t="Daily Statement of Account - Details\nFrom 01 Apr 2028 To 30 Apr 2028\nAccount Number 0012345678 - MYR Opening Balance 10.00 01-Apr-2028\nAccount Name Demo Ledger Balance 9.00 30-Apr-2028\nDebits 1 Amount 2.00 Available Balance 6.00 30-Apr-2028\nCredits 1 Amount 1.00 Total Hold Amount 3.00\nBIC Code OCBCMYKLXXX";
    let r = one(t);
    assert!(r.issues.is_empty());
    assert_eq!(r.balance, "9.00");
    assert_eq!(r.company, "Demo");
    let repeated = parse(
        &[
            t.into(),
            t.replace("Demo", "D emo.")
                .replace("Account Number ", "AccountNumber"),
        ],
        "",
    )
    .unwrap();
    assert_eq!(repeated[0].company, "Demo");
    assert!(repeated[0].issues.is_empty());
    let different = parse(&[t.into(), t.replace("Demo", "Demo Corp")], "").unwrap();
    assert!(different[0].company.is_empty());
    assert!(!different[0].issues.is_empty());
    let rs = parse(&[t.into(), t.replace("0012345678", "0099001199")], "").unwrap();
    assert!(rs[0].account.is_empty());
    assert!(!rs[0].issues.is_empty());
    assert!(one(&t.replace("9.00", "9.01")).balance.is_empty());
}

#[test]
fn mufg_excludes_customer_and_print_date() {
    let r=one("三菱ＵＦＪ銀行\n全明細\n契約者番号 333444555\n照会口座 支店 普通 0000123 テスト\n照会期間 2028.2.1～2028.2.29\n操作日時 2028.3.1\n取引前残高 2,000 円 入金 1 件 30 円\n取引後残高 2,020 円 支払 1 件 10 円");
    assert!(r.issues.is_empty());
    assert_eq!(r.currency, "JPY");
    assert_eq!(r.balance, "2020");
    assert_eq!(r.account, "0000123");
    assert_eq!(r.date, "2028-02-29");
}

#[test]
fn mizuho_carry_is_checked_even_when_totals_look_good() {
    let t="MIZUHO SingleAccountStatementsSummary (990010)\nAccountNo.: 003330000\nRegisteredAccountName: Test\nCurrency: USD\nDate: From 01/04/2028-To30/04/2028 Page:001/001\nDate Open/Close/Current Balance\n01/04/2028 Open 80.00\n01/04/2028 Close 70.00\n03/04/2028 Open 70.00\n03/04/2028 Close 120.00\nDebitTotalAmount = 10.00 CreditTotalAmount = 50.00";
    assert!(one(t).issues.is_empty());
    assert!(!one(&t.replace("Open 70", "Open 71")).issues.is_empty());
    assert!(!one(&t.replace("MIZUHO", "")).account_issue.is_empty());
}

#[test]
fn uob_check_every_movement_and_ignore_current_amount() {
    let t="Account Activities\nCompany Available Balance\nDemo MYR 99.99\nAccount Ledger Balance\n0009123456 Demo MYR 77.77\nAccount Branch UOBM\nWithdrawal and Deposit 01/04/2028 - 30/04/2028\n2 records (Note: filters applied)\nStatement Date Ledger Balance(MYR)\n01/04/2028 10.00 0.00 11.00\n20/04/2028 transfer 0.00 2.00 9.00\nTotal Deposits(MYR) Total Withdrawals(MYR)\n10.00 2.00\n1 of 1";
    let r = one(t);
    assert_eq!(r.balance, "9.00");
    assert_eq!(r.proof.opening, "");
    assert!(r.issues.is_empty());
    for changed in [
        t.replace("2 records", "3 records"),
        t.replace("11.00", "11.01"),
        t.replace("20/04", "20/05"),
        t.replace("Withdrawals(MYR)", "Withdrawals(SGD)"),
    ] {
        assert!(one(&changed).balance.is_empty());
    }
    let no = one(&format!(
        "{}0 records (Note: none)\nNo Records Found",
        t.split("2 records").next().unwrap()
    ));
    assert_eq!(no.balance, "77.77");
    assert!(!no.issues.is_empty());
}

#[test]
fn hsbc_month_slice_requires_explicit_crossing_and_review() {
    let t="Account Statement\nPage 1 of 1\nStatement Date 01MAR2028\nAccount Number 001-222111-032\nCurrency SGD\nDate Details Withdrawals Deposits Balance\n31JAN2028 BALANCE BROUGHT FORWARD 10.00\n29FEB2028 REF A\nCR 3.00 13.00\n01MAR2028 REF B\nDR 2.50 10.50\nWITHDRAWALS 2.50DR AS AT 01MAR2028\nDEPOSITS 3.00 BALANCE CARRIED FORWARD 10.50\nEND OF STATEMENT\nSingapore Deposit Insurance Corporation\nHongkong and Shanghai Banking Corporation";
    let r = one(t);
    assert_eq!(r.date, "2028-02-29");
    assert_eq!(r.balance, "13.00");
    assert_eq!(r.proof.credit, "3.00");
    assert!(!r.issues.is_empty());
    for other in ["", "2028-01", "2028-03"] {
        let source = parse(&[t.into()], other).unwrap().remove(0);
        assert_eq!(source.date, "2028-03-01");
        assert_eq!(source.balance, "10.50");
        assert!(!source.issues.is_empty());
    }
    let broken = one(&t.replace("3.00 13.00", "4.00 13.00"));
    assert_eq!(broken.date, "2028-03-01");
    assert!(!broken.issues.is_empty());
}

#[test]
fn rhb_without_currency_stays_a_candidate_not_an_assumed_local_account() {
    let r=one("Transaction History Inquiry\nAccount Number\n000012345678 / Demo\nFrom To\n01-07-2028 31-07-2028\nOPENING 24.00\nBALANCE\n16-07- Example 30.00 54.00\n17-07- Example 7.00 47.00\nView Page 1 of 1\nhttps://reflex.rhbgroup.com/history?token=sample");
    assert_eq!(r.balance, "47.00");
    assert!(r.currency.is_empty());
    assert!(r.evidence.iter().all(|l| !l.contains("token")));
    assert!(!r.issues.is_empty());
}

#[test]
fn invalid_amounts_and_duplicates_are_not_coerced() {
    assert_eq!(money("1,234.23DR"), Some(Decimal::new(-123423, 2)));
    for t in ["3,1.22", "1.234", "12.00.00", "-", "-80DR", "9..00"] {
        assert_eq!(money(t), None);
    }
}

#[test]
fn different_currency_or_account_on_continuation_never_auto_approved() {
    let pages=[
        "Bank of China (Malaysia) Berhad\nPenyata Akaun Semasa\nAccount No./账号:0088212345\nCurrency/币种:MYR\n起始日期:20240201\n截止日期:20240229\nCurrent Deposit Corp MYR 40.10\n上期余额:0.00".to_string(),
        "Account No./Account No.:0088212345\n本期余额:40.10\n借方发生额合计:0.00 贷方发生额合计:40.10".to_string()
    ];
    let parse_rows = |p: &[String]| parse(p, "").unwrap().remove(0);
    assert!(parse_rows(&pages).issues.is_empty());
    let mut copied = pages.clone();
    copied[1] = copied[1].replace("0088212345", "0000001234");
    assert!(!parse_rows(&copied).issues.is_empty());
    copied = pages.clone();
    copied[0] = copied[0].replace("MYR 40.10", "CNY 40.10");
    assert!(!parse_rows(&copied).issues.is_empty());
}
