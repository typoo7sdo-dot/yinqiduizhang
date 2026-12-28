use super::*;

fn parse_one(text: &str) -> Row {
    let mut rows = parse(&[text.into()]).expect("expected a dedicated layout");
    assert_eq!(rows.len(), 1);
    rows.remove(0)
}

#[test]
fn precise_amounts_preserve_sign_scale_and_reject_corrupt_grouping() {
    for (token, want) in [
        ("1.234.567,89", "1234567.89"),
        ("1,234,567.89", "1234567.89"),
        ("-2,35", "-2.35"),
        ("123.00DR", "-123.00"),
        ("2.318,77-", "-2318.77"),
        ("0,00", "0.00"),
    ] {
        assert_eq!(money(token).unwrap().to_string(), want)
    }
    for token in [
        "--2.00", "-100.00-", "1,23,45", "2.34,56", "1.234", "—", "", "12/10/24",
    ] {
        assert!(money(token).is_none());
    }
}

#[test]
fn iban_requires_check_digits_and_never_panics_on_non_ascii_numbers() {
    // All-zero bank and account with correct modulo 97 digits, synthetic only.
    let test_iban = (2..=98)
        .map(|i| format!("DE{i:02}{}", "0".repeat(18)))
        .find(|v| iban(v).is_some())
        .unwrap();
    assert_eq!(iban(&test_iban), Some(test_iban));
    assert!(iban("DE00 0000 0000 0000 0000 00").is_none());
    assert!(iban("DE00 0000 0000 0000 0000 ２２").is_none());
}

#[test]
fn select_hsbc_final_carried_not_opening_interim_or_available() {
    let sample="Your Statement\nHSBC UK COMMERCIAL\nAccount Name    Branch Identifier Code    Page No.\nExample Ltd    BIC : HBUKGB00    1\nCurrency    Type Of Account    Account Number    Sheet No.\nUSD    FOREIGN A/C    00001234    5\nDate    Value Date    Details    Withdrawals    Deposits    Balance\n31OCT2026    BALANCE BROUGHT FORWARD    467.00\nBALANCE CARRIED FORWARD    200.00";
    let summary="BALANCE BROUGHT FORWARD    200.00\nWITHDRAWALS    300.00DR    BALANCE CARRIED FORWARD    190.00\nDEPOSITS    23.00    AS AT    30NOV2026\nCLOSING AVAILABLE BALANCE    125.00";
    let r = parse(&[sample.into(), summary.into()]).unwrap().remove(0);
    assert_eq!(r.opening, "467.00");
    assert_eq!(r.balance, "190.00");
    assert_eq!(r.currency, "USD");
    assert_eq!(r.date, "2026-11-30");
    assert_eq!(r.account, "00001234");
    assert_eq!(r.candidates, ["190.00"]);
    assert!(parse_one(sample).balance.is_empty());
    let contradictory = summary.replace("23.00", "23.01");
    let r = parse(&[sample.into(), contradictory]).unwrap().remove(0);
    assert!(r.issues.iter().any(|s| s == MISMATCH));
    assert!(r.balance.is_empty());
}

#[test]
fn ledger_date_does_not_follow_available_balance_date() {
    let sample="Transaction List\nDate From    01/11/2026    Date To    30/11/2026    Value Date\nOpening Ledger Balance On    100.00 EUR    Closing Ledger Balance On    180.00 EUR\n01/11/2026    30/11/2026\nAvailable Balance on 07/12/2026    350.00 EUR";
    let r = parse_one(sample);
    assert_eq!(r.date, "2026-11-30");
    assert_eq!(r.balance, "180.00");
    assert_eq!(r.currency, "EUR");
    assert_eq!(r.candidates, ["180.00"]);
}

#[test]
fn same_summary_layout_in_german_works_without_english_markers() {
    let sample="Kontoauszüge\nBank    Kontoinhaber\nExample Bank    Demo GmbH    Seite\nBankleitzahl 00000000    Kontonummer    00000999    1\nStartdatum    Enddatum    Summe Soll    Summe Haben    Startsaldo    Endsaldo    Währung\n10.11.2026    15.11.2026    -100,00    50,00    25,00    -25,00    EUR\nEndsaldo vom 15.11.2026    -25,00 EUR";
    let r = parse_one(sample);
    assert_eq!(r.date, "2026-11-15");
    assert_eq!(r.balance, "-25.00");
    assert_eq!(r.account, "00000999");
    assert_eq!(r.company, "Demo GmbH");
    assert_eq!(r.bank, "Example Bank");
    assert!(r.issues.is_empty());
    let r = parse_one(&sample.replace("-25,00 EUR", "-25,01 EUR"));
    assert!(r.balance.is_empty());
    assert_eq!(r.candidates.len(), 2);
}

#[test]
fn daily_camt_sorts_real_dates_and_never_combines_different_accounts() {
    let day = |day: u8, account: &str, opening: &str, closing: &str| {
        format!(
        "Elektronischer Kontoauszug Nr. 999 (CAMT53)\n{account} | EUR | COBADEFFXXX\nStartsaldo vom 01.11.2026\n{opening} EUR\nSumme Soll\n1,00 EUR\nSumme Haben\n0,00 EUR\nSchlusssaldo vom {day:02}.11.2026\n{closing} EUR"
    )
    };
    let a = day(30, "0000123456", "7,00", "6,00");
    let b = day(27, "0000123456", "8,00", "7,00");
    let c = day(28, "0000123457", "9,00", "8,00");
    for (pages, expected) in [
        (vec![a.clone(), b.clone(), c.clone()], 1),
        (vec![b.clone(), c, a.clone()], 3),
    ] {
        let rows = parse(&pages).unwrap();
        assert_eq!(rows.len(), 2);
        let latest = rows.iter().find(|r| r.account == "0000123456").unwrap();
        assert_eq!(latest.page, expected);
        assert_eq!(latest.balance, "6.00");
        assert_eq!(latest.date, "2026-11-30");
        assert!(latest.issues.is_empty());
    }
    let broken = day(27, "0000123456", "9,00", "8,00");
    let r = parse(&[a.clone(), broken]).unwrap().remove(0);
    assert!(r.issues.iter().any(|s| s.contains("不衔接")));
    let conflicting = day(30, "0000123456", "8,00", "7,00");
    let r = parse(&[a, conflicting]).unwrap().remove(0);
    assert!(r.issues.iter().any(|s| s.contains("同一日结")));
}

#[test]
fn db_direct_followup_page_is_linked_to_its_own_header() {
    let page="db-direct internet / Kontoinformation\nTagesauszug\nKontobezeichnung    12345    Firmenname:    Example GmbH\nKontonummer:    00000000/00012345678    Bankfiliale:    DBGERMANY\nIBAN:    N/A    Auszugsdatum:    30.11.2026\nWährung:    EUR";
    let end="db-direct internet / Kontoinformation\nTagesauszug\nAbschluss-Saldo:    80,00\nEröffnungssaldo:    100,00\nSumme Belastungen (1):    -35,00\nSumme Gutschriften (1):    15,00\nAbschluss-Saldo:    80,00";
    let r = parse(&[page.into(), end.into()]).unwrap().remove(0);
    assert_eq!((r.page, r.end_page), (1, 2));
    assert_eq!(r.balance, "80.00");
    assert_eq!(r.company, "Example GmbH");
    assert!(r.issues.is_empty())
}

#[test]
fn ordinary_statements_stay_on_existing_path() {
    assert!(
        parse(&["ECOBANK\nStatement\nPayment to HSBC UK\nClosing balance 101.00".into()]).is_none()
    );
    assert!(parse(&["Invoice No. 335\nPayment reference IBAN".into()]).is_none());
}
