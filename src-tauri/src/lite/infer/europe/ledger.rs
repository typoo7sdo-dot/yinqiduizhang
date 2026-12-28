//! Distinguish ledger, carried, opening and available balances. A carried
//! balance is usable only in a dated closing summary, not at a page break.
use super::*;

fn last(s: &str) -> Option<Decimal> {
    money(s.split_whitespace().last()?)
}

pub(super) fn transaction(pages: &[String]) -> Row {
    let mut r = new("IT · Transaction List", "", 1, pages.len());
    let ls = lines(&pages[0]);
    let mut end = None;
    let mut closing = None;
    for (i, s) in ls.iter().take(18).enumerate() {
        let t = plain(s);
        if let Some(c) =
            rx!(r"(?i)^Company Name (.+?) Banks (.+?) Account (IT[A-Z0-9]{25})$").captures(&t)
        {
            r.company = c[1].to_string();
            if let Some(v) = ls
                .get(i + 1)
                .filter(|v| matches!(compact(v).as_str(), "S.R.L" | "S.R.L." | "S.P.A."))
            {
                r.company.push(' ');
                r.company.push_str(v);
            }
            r.bank = c[2].to_string();
            account(&mut r, "", iban(&c[3]));
            note(&mut r, &t)
        }
        if let Some((_, v)) = t.to_uppercase().split_once("DATE TO ") {
            let token = v.split_whitespace().next().unwrap_or_default();
            end = date(token);
            note(&mut r, &t)
        }
        if let Some((_, v)) = t.to_uppercase().split_once("CLOSING LEDGER BALANCE ON ") {
            let mut parts = v.split_whitespace();
            closing = parts.next().and_then(money);
            r.currency = parts
                .next()
                .and_then(bank::currency)
                .unwrap_or_default()
                .into();
            note(&mut r, &t);
            if let Some(dates) = ls.get(i + 1) {
                if let [_, b] = bank::dates(dates, false).as_slice() {
                    if end.is_some_and(|d| d != b.day) {
                        add(&mut r.issues, "账面余额日期与查询截止日期不符")
                    }
                    end = Some(b.day);
                    note(&mut r, dates)
                }
            }
        }
    }
    balance(&mut r, end, closing);
    r
}

pub(super) fn hsbc(pages: &[String]) -> Row {
    let ls = lines(&pages[0]);
    let italy = ls.iter().take(5).any(|l| l.starts_with("CONTO:"));
    let is_summary = ls.iter().take(24).any(|l| l.starts_with("Closing Balance"));
    let mut r = if italy {
        new("IT · Conto", "HSBC", 1, pages.len())
    } else if is_summary {
        new("UK · Account Summary", "HSBC UK", 1, pages.len())
    } else {
        new("UK · Currency Statement", "HSBC UK", 1, pages.len())
    };
    let mut ids = std::collections::BTreeSet::new();
    let mut local = String::new();
    let mut header_day = None;
    let mut opening = None;
    let mut dr = None;
    let mut cr = None;
    let mut closing = None;
    let mut closing_day = None;
    let mut carried = None;
    for (j, p) in pages.iter().enumerate() {
        let lines = lines(p);
        let mut header = true;
        for (i, s) in lines.iter().enumerate() {
            let t = plain(s);
            let up = t.to_uppercase();
            let next = lines.get(i + 1).copied().unwrap_or_default();
            if up.starts_with("DATE ") && up.contains("BALANCE") {
                header = false;
            }
            if header && i < 28 {
                // Ignore payee details following the account header.
                if (up.contains("IBAN :") && up.contains(" TO "))
                    || (italy && up.contains("IBAN:"))
                    || up.starts_with("GB")
                        && i > 0
                        && lines[i - 1].starts_with("International Bank Account Number")
                {
                    if let Some(alt) = iban(&t) {
                        ids.insert(alt);
                    }
                    if j == 0 {
                        note(&mut r, &t)
                    }
                }
                if j == 0 {
                    if italy {
                        if let Some(v) = t.strip_prefix("CONTO: ") {
                            local = acct(v);
                            note(&mut r, &t)
                        }
                        if let Some((owner, _)) = t.split_once(" IBAN:") {
                            r.company = owner.into()
                        }
                        if up.contains("CURRENT A/C") {
                            r.currency = bank::currency(&up).unwrap_or_default().into()
                        }
                        if let Some((_, v)) = up.split_once(" DATA: ") {
                            header_day = date(v)
                        }
                    } else {
                        if let Some((owner, _)) = t.split_once(" BIC :") {
                            r.company = owner.into()
                        }
                        if compact(&t).starts_with("CURRENCYTYPEOFACCOUNTACCOUNTNUMBER") {
                            let f: Vec<_> = next.split_whitespace().collect();
                            if let [code, .., id, _] = f.as_slice() {
                                local = acct(id);
                                r.currency = bank::currency(code).unwrap_or_default().into();
                                note(&mut r, next)
                            }
                        }
                        if compact(&t).starts_with("ACCOUNTNAMESORTCODEACCOUNTNUMBER") {
                            let h = plain(next);
                            if let Some(c) = rx!(r"^(.+) \d\d-\d\d-\d\d (\d{8}) \d+$").captures(&h)
                            {
                                local = acct(&c[2]);
                                r.company = c[1].to_string();
                                note(&mut r, &h)
                            }
                        }
                        if let Some((_, to)) = up.split_once(" TO ") {
                            if up.contains(" IBAN") || up.contains("BRANCH IDENTIFIER CODE") {
                                header_day = date(to);
                                note(&mut r, &t);
                            }
                        }
                    }
                    if is_summary {
                        if let Some(v) = up.strip_prefix("OPENING BALANCE ") {
                            opening = money(&compact(v));
                        }
                        if up.starts_with("PAYMENTS IN ") {
                            cr = last(&t)
                        }
                        if up.starts_with("PAYMENTS OUT ") {
                            dr = last(&t)
                        }
                        if up.starts_with("CLOSING BALANCE ") {
                            closing = last(&t);
                            note(&mut r, &t)
                        }
                    }
                }
            }
            if up.contains("BALANCE BROUGHT FORWARD") && opening.is_none() && j == 0 {
                opening = last(&t);
                note(&mut r, &t)
            }
            if up.contains("BALANCE CARRIED FORWARD") {
                let below = plain(next).to_uppercase();
                if up.starts_with("WITHDRAWALS ")
                    && below.starts_with("DEPOSITS ")
                    && below.contains(" AS AT ")
                {
                    if closing_day.is_some() {
                        add(&mut r.issues, "存在多段带日期的结单，请复核各段账户")
                    }
                    closing = last(&t);
                    closing_day = below.split_once(" AS AT ").and_then(|(_, v)| date(v));
                    dr = up.split_whitespace().nth(1).and_then(money);
                    cr = below.split_whitespace().nth(1).and_then(money);
                    note(&mut r, &format!("第 {} 页 · {t}", j + 1));
                    note(&mut r, next);
                } else if is_summary {
                    if let Some((d, _)) = up.split_once(" BALANCE CARRIED FORWARD") {
                        if let Some(day) = date(d) {
                            closing_day = Some(day);
                            carried = last(&t);
                            note(&mut r, &format!("第 {} 页 · {t}", j + 1))
                        }
                    }
                }
            }
        }
    }
    let alt = if ids.len() > 1 {
        add(&mut r.issues, "同一文件有多组 IBAN，请核实账户归属");
        None
    } else {
        ids.into_iter().next()
    };
    if !italy && alt.as_ref().is_some_and(|v| !v.ends_with(&local)) {
        add(&mut r.issues, "本地账号与 IBAN 不一致，请核实")
    }
    account(&mut r, &local, alt);
    if header_day.zip(closing_day).is_some_and(|(a, b)| a != b) {
        add(&mut r.issues, "结单日期与最后一页日期不一致")
    }
    balance(&mut r, closing_day.or(header_day), closing);
    if let Some(n) = carried {
        corroborate(&mut r, n)
    }
    verify(&mut r, opening, dr, cr);
    r
}

pub(super) fn scan(pages: &[String]) -> Row {
    let mut r = new("DE · Account Statement", "", 1, pages.len());
    let mut end = None;
    let mut opening = None;
    let mut closing = None;
    let mut totals = None;
    for p in pages {
        for s in lines(p) {
            let t = compact(s);
            if t == "中国建设银行" || t.starts_with("CHINACONSTRUCTIONBANK") {
                r.bank = "中国建设银行".into();
            }
            if let Some(c) = rx!(r"^A/CNO[.]?[:：]([0-9]{6,22})([A-Z]{3})$").captures(&t) {
                if !r.account.is_empty() && r.account != c[1] {
                    add(&mut r.issues, "扫描件可能有多个账号，请分户核实");
                } else {
                    r.account = c[1].to_owned();
                    r.currency = c[2].to_owned();
                }
                note(&mut r, s);
            }
            if let Some((holder, v)) = t.split_once("IBAN:") {
                if !holder.is_empty() && holder.ends_with("GMBH") {
                    r.company = plain(s).split("IBAN:").next().unwrap_or("").trim().into();
                }
                if let Some(code) = iban(v) {
                    if r.account.is_empty() {
                        account(&mut r, "", Some(code));
                    } else if code.ends_with(&r.account) {
                        add(&mut r.identifiers, code);
                    } else {
                        add(&mut r.issues, "本地账号与 IBAN 不一致，请核实");
                    }
                } else {
                    add(&mut r.issues, "IBAN 校验未通过，请核实账号");
                }
                note(&mut r, s)
            }
            if let Some(v) = t.split_once("STATEMENTDATE:").and_then(|(_, v)| date(v)) {
                end = Some(v);
                note(&mut r, s)
            }
            if let Some(v) = t
                .split_once("PERIOD:")
                .and_then(|(_, v)| v.split_once("TO"))
                .and_then(|(_, v)| date(v))
            {
                end = Some(v);
                note(&mut r, s);
            }
            if t.contains("OPENINGBALANCE") {
                opening = last(s)
            }
            if t.contains("CLOSINGBALANCE") {
                closing = last(s);
                note(&mut r, s)
            }
            if t.starts_with("TOTALTRANSACTIONAMOUNT") {
                let mut words = s.split_whitespace().rev();
                let received = words.next().and_then(money);
                let paid = words.next().and_then(money);
                totals = Some((paid, received));
                note(&mut r, s)
            }
        }
    }
    balance(&mut r, end, closing);
    if let Some((dr, cr)) = totals {
        verify(&mut r, opening, dr, cr)
    }
    add(&mut r.issues, "扫描版账单，请核实原文");
    r
}

/// German advice letters have an issue date and an independent "per" date.
/// A guarantee facility is always checked manually, including its debit sign.
pub(super) fn advice(pages: &[String], guarantee: bool) -> Row {
    let issuer = if guarantee {
        "HypoVereinsbank"
    } else {
        "Deutsche Bank"
    };
    let mut r = new("DE · Kontostandsmitteilung", issuer, 1, pages.len());
    let mut end = None;
    let mut close = None;
    let mut header = false;
    for line in lines(&pages[0]) {
        let text = compact(line).replace('：', ":");
        if guarantee {
            if header {
                if let Some(m) =
                    rx!(r"(?i)^\d{5}\s*\p{L}+\s+(\d{6,14})\s+[\d ]+\s+(\d\d\.\d\d\.\d{4})$")
                        .captures(line)
                {
                    r.account = m[1].to_owned();
                    end = date(&m[2]);
                    note(&mut r, line)
                }
            }
            header = text.starts_with("KONTONUMMER") && text.ends_with("DATUM");
            if let Some(m) = rx!(r"^IHRNEUERKONTOSTAND:([A-Z]{3})([0-9.,]+[+-]?)$").captures(&text)
            {
                r.currency = m[1].into();
                close = money(m[2].trim_end_matches('+'));
                note(&mut r, line);
            }
        } else {
            if let Some(m) = rx!(r"^KONTOSTANDSMITTEILUNG:KONTO-NR\.?(\d{8,20})$").captures(&text) {
                r.account = m[1].into();
                note(&mut r, line);
            }
            if let Some(m) =
                rx!(r"^KONTOSTANDPER(\d\d\.\d\d\.\d{4}):([+-]?[\d.,]+)([A-Z]{3})$").captures(&text)
            {
                end = date(&m[1]);
                close = money(&m[2]);
                r.currency = m[3].into();
                note(&mut r, line);
            }
        }
    }
    balance(&mut r, end, close);
    add(
        &mut r.issues,
        if guarantee {
            "请核实担保类账户的用途、余额方向和实际截止日"
        } else {
            "余额通知书，请核对原件与账户归属"
        },
    );
    r
}

#[test]
fn notice_uses_effective_date_and_sign() {
    let r=advice(&["Deutsche Bank\n01.Dezember 2026\nKontostandsmitteilung:Konto-Nr.123 4567890 12\nKontostandper30.11.2026:  +1.215,00CHF".into()],false);
    assert_eq!(
        (&*r.account, &*r.date, &*r.balance, &*r.currency),
        ("123456789012", "2026-11-30", "1215.00", "CHF")
    );
    let r=advice(&["HypoVereinsbank\nKontonummer    Bankleitzahl    Datum\n12345Test    00123456    123456    78    16.11.2026\nIhr neuer Kontostand: EUR    100.123,55-".into()],true);
    assert_eq!(
        (&*r.account, &*r.date, &*r.balance),
        ("00123456", "2026-11-16", "-100123.55")
    );
    assert!(!r.issues.is_empty());
}
