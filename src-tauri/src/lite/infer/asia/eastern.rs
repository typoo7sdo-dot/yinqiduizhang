//! Bilingual summaries and passbooks. Only the statement period can supply a
//! closing date. A user's selected month can narrow down movement candidates.
use super::super::*;
use rust_decimal::Decimal;

fn money(s: &str) -> Option<Decimal> {
    let s = s.trim();
    if !rx!(r"^-?(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)(?:\.[0-9]{1,4})?$").is_match(s) {
        return None;
    }
    Decimal::from_str_exact(&s.replace(',', "")).ok()
}
fn row(bank: &str, lang: &str, kind: &str, name: &str, n: usize) -> Row {
    Row {
        bank: bank.into(),
        language: lang.into(),
        format: format!("lite4:{kind}"),
        format_name: format!("{bank} · {name}"),
        page: 1,
        end_page: n,
        ..Default::default()
    }
}
fn note(r: &mut Row, line: &str) {
    if r.evidence.len() < 16 {
        add(
            &mut r.evidence,
            line.trim().chars().take(220).collect::<String>(),
        );
    }
}
fn field(r: &mut Row, s: &str, regex: &Regex) -> String {
    let mut set = BTreeSet::new();
    for c in regex.captures_iter(s) {
        note(r, &c[0]);
        set.insert(c[1].trim().to_string());
    }
    if set.len() > 1 {
        add(
            &mut r.issues,
            "同一字段有多个值，请核实是否为不同账户或账期",
        );
    }
    if set.len() == 1 {
        set.pop_first().unwrap()
    } else {
        String::new()
    }
}
fn period(r: &mut Row, s: &str, regex: &Regex, fmt: &str) -> Option<(NaiveDate, NaiveDate)> {
    let mut ds = BTreeSet::new();
    for c in regex.captures_iter(s) {
        note(r, &c[0]);
        let a = NaiveDate::parse_from_str(&c[1], fmt).ok()?;
        let b = NaiveDate::parse_from_str(&c[2], fmt).ok()?;
        ds.insert((a, b));
    }
    if ds.len() != 1 {
        add(&mut r.issues, "报告期间缺失或不唯一");
        return None;
    }
    let (a, b) = ds.pop_first()?;
    if a > b {
        add(&mut r.issues, "报告期间起止日倒置");
        return None;
    }
    r.date = b.to_string();
    if a.day() != 1
        || a.month() != b.month()
        || a.year() != b.year()
        || !b.succ_opt().is_some_and(|v| v.day() == 1)
    {
        add(
            &mut r.issues,
            "报告期间未完整覆盖一个自然月，请核实截止日期",
        )
    }
    Some((a, b))
}
fn totals(
    r: &mut Row,
    o: Option<Decimal>,
    cr: Option<Decimal>,
    dr: Option<Decimal>,
    n: Option<Decimal>,
) {
    r.proof.totals(o, cr, dr, n);
    r.opening.clone_from(&r.proof.opening);
    if let Some(v) = n {
        add(&mut r.candidates, v.to_string());
        let scale = if matches!(r.currency.as_str(), "VND" | "KRW") {
            0
        } else {
            2
        };
        if [o, cr, dr, n]
            .into_iter()
            .flatten()
            .any(|m| m.normalize().scale() > scale)
        {
            add(&mut r.issues, "金额精度与账户币种不符，请核对小数位");
            return;
        }
        if money(&r.proof.computed) == Some(v) {
            r.balance = v.to_string();
            return;
        }
    }
    add(&mut r.issues, "期初与收支无法完整复算至期末，请核实原件");
}
fn vietnam(s: &str, kind: &str, n: usize) -> Row {
    let tech = kind == "techcombank";
    let signed = kind == "vietin-statement";
    let mut r = row(
        if tech { "Techcombank" } else { "VietinBank" },
        "vi",
        kind,
        if signed {
            "越英双语月结单"
        } else {
            "越英双语交易摘要"
        },
        n,
    );
    if signed {
        period(
            &mut r,
            s,
            rx!(r"(?i)From date +(\d{2}-\d{2}-\d{4}) +to date +(\d{2}-\d{2}-\d{4})"),
            "%d-%m-%Y",
        );
        r.account = field(&mut r, s, rx!(r"(?i)Tài khoản số: *([0-9]{5,32})\b"));
        r.currency = field(&mut r, s, rx!(r"(?i)Loại tiền tệ +Currency: *([A-Z]{3})\b"));
        r.company = field(&mut r, s, rx!(r"Dear Customer: *([^\r\n]+)"));
        let o = money(&field(&mut r, s, rx!(r"(?im)Beginning Balance: *([^\s]+)")));
        let close = money(&field(&mut r, s, rx!(r"(?im)Ending balance: *([^\s]+)")));
        let mut summary = rx!(r"(?i)Total of *reported period: *(\S+) +(\S+)").captures_iter(s);
        let mut dr = None;
        let mut cr = None;
        if let Some(c) = summary.next() {
            note(&mut r, &c[0]);
            if summary.next().is_none() && rx!(r"(?i)Debit +Credit +Balance").is_match(s) {
                dr = money(&c[1]);
                cr = money(&c[2]);
            }
        }
        r.proof.balance_basis = "Ending balance · 报告期末，按 Debit / Credit 顺序复算".into();
        totals(&mut r, o, cr, dr, close);
    } else {
        if tech {
            period(
                &mut r,
                s,
                rx!(r"(?i)From: *(\d{4}-\d\d-\d\d) +Đến ngày/To: *(\d{4}-\d\d-\d\d)"),
                "%Y-%m-%d",
            );
            r.account = field(
                &mut r,
                s,
                rx!(r"(?i)Số tài khoản/ *Account number +([0-9]{5,32})\b"),
            );
            r.company = field(&mut r, s, rx!(r"(?i)Account name +([^\n\r]+?) +Tổng phí/"));
            let fee = money(&field(&mut r, s, rx!(r"(?i)Total fees +(\S+)")));
            let tax = money(&field(&mut r, s, rx!(r"(?i)Total VAT +(\S+)")));
            if fee != Some(Decimal::ZERO) || tax != Some(Decimal::ZERO) {
                add(&mut r.issues, "手续费或税金口径需核实，请勿重复扣减");
            }
        } else {
            period(
                &mut r,
                s,
                rx!(r"(?i)From date- *to date: *(\d{4}-\d\d-\d\d) +- +(\d{4}-\d\d-\d\d)"),
                "%Y-%m-%d",
            );
            r.account = field(
                &mut r,
                s,
                rx!(r"(?i)Số tài khoản/ *Account No: *([0-9]{5,32})\b"),
            );
            r.company = field(&mut r, s, rx!(r"(?i)Company name: *([^\n\r]+)"));
        }
        r.currency = field(
            &mut r,
            s,
            rx!(r"(?:Loại tiền tệ|Đơn vị tiền tệ)/ *Currency:? +([A-Z]{3})\b"),
        );
        let o = money(&field(&mut r, s, rx!(r"(?i)Opening balance:? +(\S+)")));
        let close = money(&field(&mut r, s, rx!(r"(?i)Closing balance:? +(\S+)")));
        let dr = money(&field(&mut r, s, rx!(r"(?i)Total debits:? +(\S+)")));
        let cr = money(&field(&mut r, s, rx!(r"(?i)Total credits:? +(\S+)")));
        r.proof.balance_basis = "Closing balance · 报告期末，排除查询时点与可用余额".into();
        totals(&mut r, o, cr, dr, close);
    }
    r
}
fn korea(s: &str, n: usize) -> Row {
    let mut r = row(
        "Standard Chartered Bank Korea",
        "ko",
        "sc-kr",
        "韩文账户明细",
        n,
    );
    let range = period(
        &mut r,
        s,
        rx!(r"조회기간 +(\d{1,2} [A-Za-z]{3} \d{4}) *~ *(\d{1,2} [A-Za-z]{3} \d{4})"),
        "%d %b %Y",
    );
    r.account = field(&mut r, s, rx!(r"계좌번호 +([0-9-]{5,32})\b"));
    r.currency = field(&mut r, s, rx!(r"통화 +([A-Z]{3})\b"));
    r.company = field(&mut r, s, rx!(r"계좌명 +([^\n]+?) +계좌유형"));
    let o = money(&field(&mut r, s, rx!(r"이월잔액 +- +- +(\S+)")));
    let close = money(&field(&mut r, s, rx!(r"마감잔액 +- +- +(\S+)")));
    let (mut dr, mut cr) = (Some(Decimal::ZERO), Some(Decimal::ZERO));
    let mut last = o;
    let mut prev = None;
    let mut count = 0;
    let mut valid = rx!(r"출금 +입금 +잔액").is_match(s);
    for line in s.lines() {
        if let Some(day) = rx!(r"^ *(\d{1,2} [A-Za-z]{3} \d{4}) +").captures(line) {
            let date = NaiveDate::parse_from_str(&day[1], "%d %b %Y").ok();
            valid &= date.zip(range).is_some_and(|(d, (a, b))| a <= d && d <= b) && date >= prev;
            prev = date;
            let Some(c) = rx!(r" +([0-9,.-]+) +([0-9,.-]+) +([0-9,.-]+) *$").captures(line) else {
                valid = false;
                continue;
            };
            let amount = |s: &str| {
                if s == "-" {
                    Some(Decimal::ZERO)
                } else {
                    money(s).filter(|d| *d >= Decimal::ZERO)
                }
            };
            let (a, b, v) = (amount(&c[1]), amount(&c[2]), money(&c[3]));
            dr = dr.and_then(|x| x.checked_add(a?));
            cr = cr.and_then(|x| x.checked_add(b?));
            valid &= (a == Some(Decimal::ZERO) || b == Some(Decimal::ZERO))
                && v.is_some()
                && last.and_then(|x| x.checked_add(b?)?.checked_sub(a?)) == v;
            last = v;
            count += 1;
        }
    }
    totals(&mut r, o, cr, dr, close);
    r.proof.balance_basis = "마감잔액 · 账期结束余额，按出入账逐笔验算".into();
    if !valid || last != close || count == 0 {
        r.balance.clear();
        r.proof.verification = "流水方向、期间或连续余额未核实".into();
        add(&mut r.issues, "流水与首尾余额未能连续核对");
    } else {
        note(
            &mut r,
            &format!("逐笔核算 {count} 条流水，连续余额与期末一致"),
        );
    }
    r
}

/// Scanned passbooks have no monthly summary. Never substitute the batch
/// month for a missing date, or a December movement for a November balance.
fn passbook(pages: &[String], kind: &str, month: &str) -> Row {
    let text = pages.join("\n");
    let (bank, fmt) = match kind {
        "pnb" => ("PNB", "%m%d%y"),
        "savings-book" => ("", "%m%d%y"),
        "bdo" => ("BDO", "%d-%m-%y"),
        _ => ("", "%y%m%d"),
    };
    let mut r = row(bank, "en", kind, "存折流水", pages.len());
    if bank.is_empty() {
        r.format_name = "存折流水 · 未标银行".into();
    }
    if kind == "savings-book" {
        add(
            &mut r.issues,
            "未清晰识别出具银行，存折日期按月日年解读，请复核",
        );
    }
    if matches!(kind, "pnb" | "savings-book") {
        r.account = field(
            &mut r,
            &text,
            rx!(r"(?i)ACC[0O]UNT *N[0O][.: ]+([0-9-]{6,28})\b"),
        );
    }
    let currencies = rx!(r"\b(CNY|PHP|USD|HKD|EUR)\b")
        .find_iter(&text)
        .map(|m| m.as_str())
        .collect::<BTreeSet<_>>();
    if currencies.len() == 1 {
        r.currency = currencies.first().unwrap().to_string();
    }
    let pattern = if kind == "bdo" {
        rx!(r"^ *(?:[0-9]{1,2} +)?([0-9]{2}-[0-9]{2}-[0-9]{2})\b")
    } else {
        rx!(r"^ *(?:[0-9]{1,2} +)?([0-9]{6})\b")
    };
    let amt = rx!(r"(?:^|[ *])(-?(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)\.[0-9]{2})(?: |$)");
    let mut best = None;
    let mut current = None;
    let mut future = false;
    let mut notes = vec![];
    for (page, s) in pages.iter().enumerate() {
        let lines = s.lines().collect::<Vec<_>>();
        for (idx, l) in lines.iter().enumerate() {
            let Some(c) = pattern.captures(l) else {
                continue;
            };
            let Ok(d) = NaiveDate::parse_from_str(&c[1], fmt) else {
                continue;
            };
            let m = d.format("%Y-%m").to_string();
            if !month.is_empty() && m.as_str() > month {
                future = true;
                continue;
            }
            if current.is_some_and(|x| d < x) {
                continue;
            }
            current = Some(d);
            let mut entry = (*l).to_owned();
            if kind == "pnb" && c[0].trim() == l.trim() {
                if let Some(prev) = idx
                    .checked_sub(1)
                    .map(|i| lines[i])
                    .filter(|v| pattern.captures(v).is_none() && amt.captures_iter(v).count() >= 2)
                {
                    entry = format!("{l} · {prev}");
                } else if let Some(next) = lines
                    .get(idx + 1)
                    .filter(|v| v.contains("WTAX") || v.contains("INTEREST"))
                {
                    entry = format!("{l} · {next}");
                }
            }
            let vals = amt
                .captures_iter(&entry)
                .filter_map(|m| money(&m[1]))
                .collect::<Vec<_>>();
            let mut value = if vals.len() >= 2 || (kind == "bilingual-book" && entry.contains('*'))
            {
                vals.last().copied()
            } else {
                None
            };
            let mut calc = false;
            if kind == "bilingual-book" && !entry.contains('*') {
                // A stamp can obscure leading digits. Use only an unambiguous
                // interest/tax pair and corroborate each visible decimal suffix.
                value = None;
                if vals.len() == 2 {
                    let delta = if entry.contains(" INT ") {
                        Some(vals[0])
                    } else if entry.contains(" CTX ") {
                        Some(-vals[0])
                    } else {
                        None
                    };
                    if let Some(v) = best
                        .and_then(|(_, b, _, _): (NaiveDate, Option<Decimal>, usize, bool)| b)
                        .zip(delta)
                        .and_then(|(b, c)| b.checked_add(c))
                    {
                        if v >= Decimal::ZERO
                            && vals[1] >= Decimal::ZERO
                            && v >= vals[1]
                            && v % Decimal::from(1000) == vals[1] % Decimal::from(1000)
                        {
                            value = Some(v);
                            calc = true
                        }
                    }
                }
            }
            notes.push(format!("第 {} 页 · {entry}", page + 1));
            best = Some((d, value, page + 1, calc));
        }
    }
    if let Some((date, amount, page, calc)) = best {
        r.date = date.to_string();
        r.page = page;
        r.end_page = page;
        if let Some(v) = amount {
            r.balance = v.to_string();
        }
        if calc {
            r.proof.balance_basis = "存折印章遮挡，按前笔余额与利息、税费推算的候选".into();
            r.proof.verification = "仅核对连续交易与可见金额尾数，须查看原件".into();
            add(&mut r.issues, "余额部分不可辨，推算值不得直接作为期末余额");
        } else {
            r.proof.balance_basis = "不晚于所选月份的最后一笔可见流水，仅作候选".into();
        }
        for s in notes.iter().rev().take(3).rev() {
            note(&mut r, s);
        }
    }
    if future {
        add(&mut r.issues, "存折包含后续月份，已排除后续交易");
    }
    add(
        &mut r.issues,
        "存折未明确报告期末，请核对余额列、账号及账期",
    );
    r
}

pub(super) fn parse(pages: &[String], month: &str) -> Option<Vec<Row>> {
    let first = pages.first()?;
    let head = first.lines().take(17).collect::<Vec<_>>().join("\n");
    let s = std::cell::LazyCell::new(|| pages.join("\n"));
    let n = pages.len();
    let r = if head.contains("VIETNAM TECHNOLOGICAL AND COMMERCIAL JOINT STOCK BANK")
        && head.contains("Bank Account Transaction Report")
    {
        vietnam(&s, "techcombank", n)
    } else if head.contains("VietinBank eFAST") && head.contains("TRANSACTION HISTORY") {
        vietnam(&s, "vietin-efast", n)
    } else if head.contains("VietinBank") && head.contains("SAO KÊ TÀI KHOẢN") {
        vietnam(&s, "vietin-statement", n)
    } else if head.contains("Standard Chartered Bank Korea") && head.contains("계좌거래내역명세서")
    {
        korea(&s, n)
    } else if (head.contains("PNB") || s.contains("www.pnb.com.ph"))
        && rx!(r"(?i)ACC[0O]UNT *N[0O]").is_match(&head)
    {
        passbook(pages, "pnb", month)
    } else if head.contains("Savings Account")
        && rx!(r"(?i)ACC[0O]UNT *N[0O]").is_match(&head)
        && head.contains("Balance Forward")
        && head.contains("INTEREST")
        && head.contains("WTAX")
        && rx!(r"(?m)^ *(?:0[1-9]|1[0-2])(?:1[3-9]|2\d|3[01])\d{2}\b").is_match(&head)
    {
        passbook(pages, "savings-book", month)
    } else if head.contains("ACCOUNTNUMBER")
        && head.contains("CHECK NO")
        && s.lines().any(|l| l.trim() == "BDO")
    {
        passbook(pages, "bdo", month)
    } else if head.contains("TELLERNO")
        && head.contains("CURRENCY")
        && head.contains("WITHDRAWAL")
        && head.contains("结余")
    {
        passbook(pages, "bilingual-book", month)
    } else {
        return None;
    };
    Some(vec![r])
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn snapshot_and_available_are_not_statement_balances() {
        let s="VietinBank eFAST\nTRANSACTION HISTORY\nSố tài khoản/Account No: 000123450\nLoại tiền tệ/Currency: VND\nAccount Balance: 9\nAvailable Balance: 1\nOpening Balance: 1,000\nClosing Balance: 2,500\nFrom date- to date: 2025-11-01 - 2025-11-30\nTotal credits: 2,000    Total debits: 500";
        let r = &parse(&[s.into()], "").unwrap()[0];
        assert_eq!(
            (&*r.date, &*r.balance, &*r.account),
            ("2025-11-30", "2500", "000123450")
        );
        assert_eq!(r.proof.computed, "2500");
        for t in [
            s.replace("500\nFrom", "501\nFrom"),
            format!("{s}\nClosing Balance: 2,000"),
        ] {
            let r = &parse(&[t], "").unwrap()[0];
            assert!(r.balance.is_empty() && !r.issues.is_empty());
        }
    }
    #[test]
    fn integer_currencies_keep_trailing_zeroes_and_reject_fractional_sums() {
        for code in ["VND", "KRW"] {
            for value in ["999.00", "999.50"] {
                let mut r = Row {
                    currency: code.into(),
                    ..Default::default()
                };
                totals(&mut r, money(value), money("0"), money("0"), money(value));
                assert_eq!(r.balance.is_empty(), value == "999.50");
            }
        }
    }
    #[test]
    fn korean_date_and_continuity() {
        let s="계좌거래내역명세서\nStandard Chartered Bank Korea\n계좌번호 0012300123\n조회기간 01 Feb 2024 ~ 29 Feb 2024 통화 KRW\n출금 입금 잔액\n이월잔액 - - 100\n04 Feb 2024 payment 20 - 80\n마감잔액 - - 80";
        assert_eq!(parse(&[s.into()], "").unwrap()[0].balance, "80");
        assert!(parse(&[s.replace("20 - 80", "20 - 70")], "").unwrap()[0]
            .balance
            .is_empty());
    }
    #[test]
    fn hidden_leading_digits_require_a_continuous_balance_and_suffix_match() {
        let text="TELLERNO CURRENCY WITHDRAWAL 结余\n240426 TRS PHP  5.00    *1,002.00\n240430 INT PHP    2.00    4.00";
        let r = &parse(&[text.into()], "2024-04").unwrap()[0];
        assert_eq!(r.balance, "1004.00");
        assert!(!r.issues.is_empty());
        let uncertain = &parse(&[text.replace("4.00", "3.99")], "2024-04").unwrap()[0];
        assert!(uncertain.balance.is_empty());
    }
    #[test]
    fn no_bank_in_a_savings_book_means_manual_verification() {
        let s="Savings Account ACC0UNT N0:0000987654\n033125***Balance Forward  9.00\n093025    INTEREST    0.50    9.50\n093025    WTAX    0.10    9.40";
        let r = &parse(&[s.into()], "2025-11").unwrap()[0];
        assert_eq!(r.account, "0000987654");
        assert_eq!(r.date, "2025-09-30");
        assert_eq!(r.balance, "9.40");
        assert!(r.bank.is_empty() && !r.issues.is_empty());
    }
    #[test]
    fn passbooks_never_advance_an_old_date_or_include_next_month() {
        let s="PNB Savings Account No: 001234567\n113025    fee    5.00    0.00\n120125    income    1.00    1.00";
        for (period, expected) in [("2025-11", "0.00"), ("2026-01", "1.00"), ("2025-10", "")] {
            let r = &parse(&[s.into()], period).unwrap()[0];
            assert_eq!(r.balance, expected);
            assert!(!r.issues.is_empty());
            assert_ne!(r.date, "2026-01-31");
        }
    }
}
