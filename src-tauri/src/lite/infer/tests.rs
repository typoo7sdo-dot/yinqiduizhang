use super::*;

fn rows(text: &str) -> Vec<Row> {
    extract(
        &Doc {
            kind: "bank".into(),
            ..Default::default()
        },
        &Pages {
            texts: vec![text.into()],
            ..Default::default()
        },
    )
    .unwrap()
}

fn one(text: &str) -> Row {
    let mut v = rows(text);
    assert_eq!(v.len(), 1);
    v.remove(0)
}

fn registered(id: &str, account: &str) -> Account {
    Account {
        id: id.into(),
        account: account.into(),
        bank: "ECOBANK".into(),
        currency: "USD".into(),
        ..Account::default()
    }
}
fn taught(r: &Row, account: &Account) -> Rule {
    Rule {
        id: "remembered".into(),
        format: r.format.clone(),
        bank: r.bank.clone(),
        currency: r.currency.clone(),
        raw_account: r.raw_account.clone(),
        hint: r.hint.clone(),
        account_id: account.id.clone(),
        ..Rule::default()
    }
}
const APRIL:&str="Ecobank\nAccount Number 000001001\nCurrency USD\nStatement From Date 01-04-2025 Statement To Date 30-04-2025\nOpening Balance USD10.50 Closing Balance USD0.00\nPrinted on 01-05-2025";
const MAY:&str="Ecobank\nAccount Number 000001001\nCurrency USD\nStatement From Date 01-05-2025 Statement To Date 31-05-2025\nOpening Balance USD0.00 Closing Balance USD1,000.00\nPrinted on 01-06-2025";

#[test]
fn final_date_is_not_the_print_day_and_memory_never_copies_values() {
    let a = one(APRIL);
    let mut b = one(MAY);
    assert_eq!(a.status, "auto", "{:?}", a.issues);
    assert_eq!(
        (&*a.account, &*a.date, &*a.balance),
        ("000001001", "2025-04-30", "0.00")
    );
    assert_eq!(a.format, b.format);
    let account = registered("one", "000001222");
    let rule = taught(&a, &account);
    suggest(&mut b, &[account], &[rule]);
    assert_eq!(
        (&*b.account, &*b.date, &*b.balance, &*b.matched),
        ("000001222", "2025-05-31", "1000.00", "one")
    );
    assert_eq!(b.status, "auto", "{:?}", b.issues);
    assert_eq!(b.raw_account, "000001001");
}

#[test]
fn same_layout_different_number_does_not_inherit_owner_or_other_currency() {
    let a = one(APRIL);
    let mut x = one(&MAY.replace("000001001", "000009990"));
    let accounts = [
        registered("one", "000001222"),
        registered("two", "000009990"),
    ];
    let rules = [taught(&a, &accounts[0])];
    assert_eq!(a.format, x.format);
    suggest(&mut x, &accounts, &rules);
    assert_eq!(x.matched, "two");
    assert_eq!(x.account, "000009990");
    let mut y = one(&MAY.replace("USD", "GHS"));
    suggest(&mut y, &accounts, &rules);
    assert!(y.matched.is_empty());
    assert_eq!(y.account, "000001001");
    let mut z = one(MAY);
    let competing = [registered("direct", "000001001"), accounts[0].clone()];
    suggest(&mut z, &competing, &rules);
    assert_eq!(z.status, "pending");
    assert_eq!(z.suggested.len(), 2);
    assert!(z.matched.is_empty());
}

#[test]
fn no_number_is_a_suggestion_mask_requires_unique_confirmed_evidence() {
    let blank = |x: &str| one(&x.replace("Account Number 000001001\n", ""));
    let acct = registered("one", "0000001234");
    let same_ending = registered("two", "0011001234");
    let mut b = blank(MAY);
    suggest(
        &mut b,
        std::slice::from_ref(&acct),
        &[taught(&blank(APRIL), &acct)],
    );
    assert_eq!(b.suggested, ["one"]);
    assert_eq!(b.status, "pending");
    assert!(b.account.is_empty());
    let masked = |x: &str| one(&x.replace("000001001", "******1234"));
    let mut c = masked(MAY);
    let rule = taught(&masked(APRIL), &acct);
    suggest(
        &mut c,
        std::slice::from_ref(&acct),
        std::slice::from_ref(&rule),
    );
    assert_eq!(c.account, acct.account, "{:?}", c.issues);
    assert_eq!(c.status, "auto");
    suggest(&mut c, &[acct, same_ending], &[rule]);
    assert!(c.account.is_empty());
    assert_eq!(c.status, "pending");
}

#[test]
fn chinese_mid_month_without_currency_or_bank_and_negative_figure() {
    let r =
        one("企业银行对账单\n账号：000000001234\n对账日期：2025年11月17日\n期末余额：-1,234.56");
    assert_eq!(
        (&*r.account, &*r.date, &*r.balance),
        ("000000001234", "2025-11-17", "-1234.56")
    );
    assert_eq!(r.status, "auto", "{:?}", r.issues);
    let c = one("账号:00000123456\n截至2025年11月17日 账面余额:42.00");
    assert_eq!(c.date, "2025-11-17");
    assert_eq!(c.balance, "42.00");
    assert_eq!(c.status, "auto", "{:?}", c.issues);
    let account =
        one("Account No: 000123456789\nStatement End Date: 03/04/2025\nClosing Balance: 177.55");
    assert_eq!(account.status, "pending");
}

#[test]
fn compact_dates_grouped_numbers_and_counterparties() {
    let row = one("开户银行：示例银行\n账号：0000 1234 5678 9876\n对账期间 20250201至20250228\n对方账号：00001122\n余额 0.00");
    assert_eq!(row.status, "auto", "{:?}", row.issues);
    assert_eq!(
        (&*row.bank, &*row.account, &*row.balance, &*row.date),
        ("示例银行", "0000123456789876", "0.00", "2025-02-28")
    );
    let row = one("账号：000001234\n日期：20250331\n余额：9.00");
    assert_eq!(row.date, "2025-03-31");
}

#[test]
fn continuations_keep_page_ranges_and_separate_account_periods() {
    let p=Pages{
        texts:vec!["Ecobank\nAccount Number 000001001\nCurrency USD\nStatement From Date 01-04-2025 Statement To Date 30-04-2025".into(),
          "Closing Balance USD0.00".into(),MAY.replace("000001001","000009999")],
        ..Default::default()
    };
    let rows = extract(&Doc::default(), &p).unwrap();
    assert_eq!(rows.len(), 2);
    assert_eq!(
        (
            rows[0].page,
            rows[0].end_page,
            &*rows[0].date,
            &*rows[0].balance
        ),
        (1, 2, "2025-04-30", "0.00")
    );
    assert_eq!(
        (
            rows[1].page,
            rows[1].end_page,
            &*rows[1].date,
            &*rows[1].balance
        ),
        (3, 3, "2025-05-31", "1000.00")
    );
}

#[test]
fn unsafe_evidence_is_never_promoted_to_ready() {
    let r=one("Account Number 001234567\nDate Debit Credit Balance\n10/04/2025 fee 10 20\n15/04/2025 fee 5 15");
    assert_eq!(
        (&*r.status, &*r.date, &*r.balance),
        ("pending", "2025-04-15", "15")
    );
    let x = one(&format!("{APRIL}\nClosing Balance USD5.00"));
    assert!(x.balance.is_empty());
    assert_eq!(x.status, "pending");
    let mut y = extract(
        &Doc::default(),
        &Pages {
            texts: vec![APRIL.into()],
            scanned: vec![1],
            ..Default::default()
        },
    )
    .unwrap()
    .remove(0);
    let account = registered("one", "000001001");
    let rule = taught(&y, &account);
    suggest(&mut y, &[account], &[rule]);
    assert_eq!(y.status, "pending");
    assert!(rows("银行存款余额调节表\n账号: 000000000123\n调节后余额 50.00").is_empty());
    assert!(rows("会议通知\n项目组月度安排\n2026-01-31").is_empty());
    assert!(rows("销售发票\n付款账号: 000001234567\n开票金额 455.00").is_empty());
    assert!(rows("账号\t余额\t日期\n0000000123\t55.00\t2025-10-01").is_empty());
}

#[test]
fn separate_intraday_and_duplicate_opening_reports_remain_pending() {
    let v=rows("Intra Day Account Summary Report\nReport Date/Time: 01/01/2025\nFinancial Institution: Ecobank Ghana\nAccount : 0000000111 Opening Available : 1.25\nAccount Name : Example Current Available : 1.25\nNo Activities Found To Display\nAccount : 0000000222 Opening Available : 0.00\nAccount Name : Example Current Available : 0.00\nNo Activities Found To Display");
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].candidates, ["1.25"]);
    assert_eq!(v[1].candidates, ["0.00"]);
    assert!(v
        .iter()
        .all(|r| r.date.is_empty() && r.balance.is_empty() && r.status == "pending"));
    let r=one("Account Balances Report\nReport Date/Time: 05/01/2025\nFinancial Institution : Ecobank Ghana\nSn Account Number Account Name Opening Available Opening Ledger Total Credits Total Debits Account Type\n1 0000001112 EXAMPLE USD 11.00 USD 10.00 USD 0 USD 0 Current Account\n2 0000001112 EXAMPLE USD 11.00 USD 10.00 USD 0 USD 0 Current Account");
    assert_eq!(r.candidates, ["10.00"]);
    assert!(r.balance.is_empty() && r.date.is_empty() && r.status == "pending");
}

#[test]
fn statement_worksheet_rows_use_named_columns_and_source_ranges() {
    let p=Pages{
        texts: vec!["账户台账".into(),"Account Number\tStatement Date\tClosing Balance\n000004444\t2025-09-30\t5.00\n000003333\t2025-09-30\t(4.00)".into()],
        sheets:vec!["R".into(),"Statement".into()],..Default::default()
    };
    let v = extract(&Doc::default(), &p).unwrap();
    assert_eq!(v.len(), 2);
    assert_eq!(v[0].page, 2);
    assert_eq!(v[0].account, "000004444");
    assert_eq!(v[1].balance, "-4.00");
    assert!(v.iter().all(|r| r.status == "auto"));
}
