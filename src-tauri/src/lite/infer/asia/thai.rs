//! Thailand statement layouts. The issuer, account and balance must be
//! established from each local block. Never take an account from the path.
use super::super::*;
use rust_decimal::Decimal;
use std::collections::BTreeMap;

mod hsbc;
use hsbc::{hsbc_pdf, hsbc_table};
mod summaries;
use summaries::{bangkok, igtb, mizuho, ocbc};
mod movement;
use movement::{kasikorn, uob};
#[cfg(test)]
mod tests;

fn amount(s: &str) -> Option<Decimal> {
    let s = s.trim();
    if !rx!(r"^[+-]?(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)(?:\.[0-9]{1,2})?$").is_match(s) {
        return None;
    }
    Decimal::from_str_exact(&s.replace(',', "")).ok()
}
fn date(s: &str) -> Option<NaiveDate> {
    ["%d/%m/%Y", "%d-%b-%Y", "%d %b %Y", "%Y-%m-%d"]
        .iter()
        .find_map(|fmt| NaiveDate::parse_from_str(s.trim(), fmt).ok())
        .filter(|d| (1900..=2199).contains(&d.year()))
}
fn text<T: ToString>(v: Option<T>) -> String {
    v.map(|x| x.to_string()).unwrap_or_default()
}
fn base(bank: &str, key: &str, title: &str, basis: &str, page: usize) -> Row {
    let mut r = Row {
        bank: bank.into(),
        page,
        end_page: page,
        format: format!("lite4:th:{key}"),
        format_name: title.into(),
        language: "en".into(),
        ..Default::default()
    };
    r.proof.route = format!("泰国 · {title}");
    r.proof.balance_basis = basis.into();
    r
}
fn note(r: &mut Row, line: &str) {
    if r.evidence.len() < 12 {
        add(
            &mut r.evidence,
            line.trim().chars().take(260).collect::<String>(),
        );
    }
}
fn close(r: &mut Row, day: Option<NaiveDate>, value: Option<Decimal>) {
    r.date = text(day);
    r.balance = text(value);
    r.proof.closing.clone_from(&r.balance);
    add(&mut r.candidates, r.balance.clone());
}
fn check(r: &mut Row, open: Option<Decimal>, credit: Option<Decimal>, debit: Option<Decimal>) {
    r.opening = text(open);
    let end = amount(&r.balance);
    r.proof.totals(open, credit, debit, end);
    if end.is_none() || amount(&r.proof.computed) != end {
        if !r.proof.computed.is_empty() {
            r.balance.clear();
        }
        add(&mut r.issues, r.proof.verification.clone());
    }
}
fn value<'a>(re: &Regex, s: &'a str) -> &'a str {
    re.captures(s)
        .and_then(|c| c.get(1))
        .map_or("", |m| m.as_str())
}
fn account(s: &str) -> String {
    if rx!(r"^[A-Z]?[0-9]{3,22}(?:-[0-9]{1,10}){0,4}$").is_match(s) && s.len() >= 6 && s.len() <= 32
    {
        s.into()
    } else {
        String::new()
    }
}
fn plain(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn labelled(r: &mut Row, p: &str, labels: &[&str]) {
    for line in p
        .lines()
        .filter(|l| labels.iter().any(|label| l.contains(label)))
    {
        note(r, line)
    }
}
fn issue_row(mut r: Row, why: &str) -> Vec<Row> {
    add(&mut r.issues, why);
    vec![r]
}
pub(super) fn parse(pages: &[String]) -> Option<Vec<Row>> {
    let p = pages.first()?.as_str();
    if p.contains('\t') {
        let mut lines = p.lines().filter(|l| !l.trim().is_empty());
        let header = lines.next()?.split('\t').map(str::trim).collect::<Vec<_>>();
        if header.contains(&"Closing ledger brought forward from")
            && header.contains(&"Closing ledger balance")
            && p.contains("HSBCTHBK")
        {
            return hsbc_table(&header, lines);
        }
        if header.contains(&"Outstanding Balance")
            && header.contains(&"Withdrawal")
            && header.contains(&"Deposit")
            && (header.contains(&"Time/Ent.Date")
                || header.contains(&"Time/Eff.Date")
                || header.contains(&"Transaction Time"))
            && !header.iter().any(|h| h.to_lowercase().contains("account"))
        {
            return activity(&header, lines);
        }
        return None;
    }
    let head = plain(&p.lines().take(25).collect::<Vec<_>>().join(" "));
    if head.contains("BIC HSBCTHBK")
        && head.contains("Statement details")
        && head.contains("Specified date range")
    {
        Some(vec![hsbc_pdf(pages)])
    } else if head.contains("Account Balance Summary")
        && p.contains("Bangkok Bank Public Company Limited")
        && head.contains("Ledger Balance")
    {
        Some(bangkok(pages))
    } else if head.contains("Bank Of China Overseas Branch")
        && head.contains("Country/Region: THAILAND")
        && head.contains("Account No:")
    {
        Some(igtb(pages))
    } else if head.contains("Mizuho Bank, Ltd. Bangkok Branch")
        && head.contains("Outstanding Balance as of")
        && head.contains("Balance Book")
    {
        Some(mizuho(pages))
    } else if head.starts_with("Daily Statement of Account - Details")
        && head.contains(" - THB Opening Balance")
        && head.contains("Ledger Balance")
        && (p.contains("OCBC")
            || p.contains("call centre at")
                && p.contains("Singapore dollar deposits")
                && p.contains("Total Hold Amount"))
    {
        Some(vec![ocbc(pages)])
    } else if (head.contains("KASIKORNBANK")
        || p.contains("Issued by K-Cash Connect Plus")
        || head.contains("K-DEPOSIT STATEMENT"))
        && head.contains("Ending Balance")
        && head.contains("Account Number")
    {
        Some(vec![kasikorn(pages)])
    } else if head.contains("UOB")
        && head.contains("Account Details")
        && head.contains("THB")
        && head.contains("Movement Details")
    {
        Some(vec![uob(pages)])
    } else {
        None
    }
}
fn col(h: &[&str], name: &str) -> Option<usize> {
    let mut hits = h.iter().enumerate().filter(|(_, s)| **s == name);
    let index = hits.next()?.0;
    hits.next().is_none().then_some(index)
}

fn activity<'a>(h: &[&str], lines: impl Iterator<Item = &'a str>) -> Option<Vec<Row>> {
    let d = col(h, "Date").or_else(|| col(h, "Transaction Date"))?;
    let v = col(h, "Outstanding Balance")?;
    let c = col(h, "Currency");
    let mut r = base(
        "",
        "activity-xlsx",
        "无账号 · 交易流水工作表",
        "取最近交易日的 Outstanding Balance 候选，请确认账号及账期",
        1,
    );
    r.proof.route = "交易流水工作表 · 缺账户信息".into();
    let mut latest = None;
    let mut currencies = BTreeSet::new();
    let mut incomplete = false;
    let mut prev_date = None;
    let mut descending = false;
    let mut latest_count = 0;
    for line in lines {
        let cells = line.split('\t').map(str::trim).collect::<Vec<_>>();
        let Some(day) = cells.get(d).and_then(|s| date(s)) else {
            incomplete = true;
            continue;
        };
        if let Some(cur) = c.and_then(|i| cells.get(i)) {
            currencies.insert(*cur);
        }
        descending |= prev_date.is_some_and(|prev| day < prev);
        prev_date = Some(day);
        if latest.is_none_or(|last| day >= last) {
            latest_count = if latest == Some(day) {
                latest_count + 1
            } else {
                1
            };
            latest = Some(day);
            r.evidence.clear();
            r.candidates.clear();
            let val = cells.get(v).copied().unwrap_or("");
            note(&mut r, &format!("{} {} · {} {}", h[d], cells[d], h[v], val));
            close(&mut r, latest, amount(val));
        }
    }
    if currencies.len() == 1
        && currencies
            .first()
            .is_some_and(|s| rx!(r"^[A-Z]{3}$").is_match(s))
    {
        r.currency = currencies.first().unwrap().to_string()
    }
    if currencies.len() > 1 || incomplete || (descending && latest_count > 1) {
        r.balance.clear();
        r.proof.closing.clear();
        add(
            &mut r.issues,
            "币种混合、行序或日期不明确，请按账户核实末笔",
        )
    }
    Some(issue_row(r, "原件只有流水，请补充账户并确认账期和末笔余额"))
}
