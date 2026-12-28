//! Localized statement readers. Source fields are interpreted only within a known
//! header/table. Transaction narratives never define the issuer, holder or IBAN.
use super::{add, Row};
use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;
use std::collections::BTreeSet;

mod daily;
mod movements;
mod sheets;
#[cfg(test)]
mod tests;
pub(crate) use daily::html_text;

pub(super) fn parse(pages: &[String], excel: bool, html: bool) -> Option<Vec<Row>> {
    if excel {
        let mut rows = Vec::new();
        for (idx, page) in pages.iter().enumerate() {
            if page.trim().is_empty() || super::other(page) {
                continue;
            }
            // Mixed books are handled sheet by sheet by the caller.
            let mut row = sheets::sheet(page)?;
            row.page = idx + 1;
            row.end_page = idx + 1;
            rows.push(finish(row));
        }
        return (!rows.is_empty()).then_some(rows);
    }
    let first = pages.first()?;
    let mut row = if html {
        daily::read(first)?
    } else {
        movements::read(pages)?
    };
    row.page = 1;
    row.end_page = pages.len();
    Some(vec![finish(row)])
}

fn finish(mut r: Row) -> Row {
    r.raw_account.clone_from(&r.account);
    r.raw_bank.clone_from(&r.bank);
    if !r.balance.is_empty() {
        add(&mut r.candidates, r.balance.clone())
    }
    if r.currency.is_empty() {
        add(&mut r.issues, "未找到明确的币种，请确认")
    }
    if !r.account.is_empty() {
        add(&mut r.evidence, format!("原件账号 · {}", r.account))
    }
    r
}

fn fold(s: &str) -> String {
    s.to_uppercase()
        .replace('İ', "I")
        .replace('Ğ', "G")
        .replace('Ş', "S")
        .replace('Ö', "O")
        .replace('Ü', "U")
        .replace(['Ç', 'Č', 'Ć'], "C")
        .replace('Ó', "O")
        .replace('Š', "S")
        .replace('：', ":")
}

fn ccy(s: &str) -> String {
    if s == "TL" {
        "TRY".to_owned()
    } else {
        s.to_owned()
    }
}

fn ymd(s: &str) -> Option<NaiveDate> {
    let s = s.trim().trim_end_matches('.');
    if s.len() == 10 && s.as_bytes()[4] == b'-' {
        return NaiveDate::parse_from_str(s, "%Y-%m-%d").ok();
    }
    let mut d = s.split(['.', '/', '-']);
    let day = d.next()?.parse().ok()?;
    let month = d.next()?.parse().ok()?;
    let year = d.next()?;
    if d.next().is_some() {
        return None;
    }
    let y = match year.len() {
        2 => 2000 + year.parse::<i32>().ok()?,
        4 => year.parse().ok()?,
        _ => return None,
    };
    if !(1900..=2199).contains(&y) {
        return None;
    }
    NaiveDate::from_ymd_opt(y, month, day)
}

// Accept only complete localized amounts. A leading '=' in Serbian reports
// denotes a printed amount and is not interpreted as spreadsheet content.
fn euro(raw: &str) -> Option<Decimal> {
    let s = raw
        .trim()
        .trim_start_matches('=')
        .trim()
        .replace(['−', '–'], "-");
    if !rx!(r"^[+-]?(?:[0-9]+|[0-9]{1,3}(?:\.[0-9]{3})+),[0-9]{2}$").is_match(&s) {
        return None;
    }
    Decimal::from_str_exact(&s.replace('.', "").replace(',', ".")).ok()
}

fn iban_ok(value: &str) -> bool {
    let valid = match value.get(..2) {
        Some("TR") => value.len() == 26,
        Some("ES") => value.len() == 24,
        _ => false,
    };
    if !valid || !value.as_bytes()[2..].iter().all(u8::is_ascii_digit) {
        return false;
    }
    value
        .bytes()
        .skip(4)
        .chain(value.bytes().take(4))
        .fold(0u32, |n, b| {
            if b.is_ascii_digit() {
                (n * 10 + u32::from(b - b'0')) % 97
            } else {
                (n * 100 + u32::from(b - b'A' + 10)) % 97
            }
        })
        == 1
}

fn ids(r: &mut Row, values: &str) {
    let mut found = BTreeSet::new();
    for m in rx!(r"(?:TR(?: *[0-9]){24}|ES(?: *[0-9]){22})").find_iter(values) {
        let code = m.as_str().replace(' ', "");
        if values
            .as_bytes()
            .get(m.end())
            .is_some_and(u8::is_ascii_digit)
            || !iban_ok(&code)
        {
            add(&mut r.issues, "IBAN 校验未通过，请核实账号");
            continue;
        }
        found.insert(code);
    }
    if found.len() > 1 {
        add(&mut r.issues, "发现多个 IBAN，请分账户核实");
        return;
    }
    if let Some(code) = found.into_iter().next() {
        if r.account.is_empty() {
            r.account = code
        } else if r.account != code {
            add(&mut r.identifiers, code)
        }
    }
}

#[derive(Debug)]
struct Tx {
    date: NaiveDate,
    value: Decimal,
    after: Decimal,
    pos: usize,
}

// Use the signed movement in each row to distinguish oldest-first exports
// from newest-first exports, including several movements on one day.
fn settle(
    r: &mut Row,
    tx: &[Tx],
    period: Option<(NaiveDate, NaiveDate)>,
    expected: usize,
    excel: bool,
) {
    let valid_range = match period {
        Some((start, end)) if start <= end => {
            r.date = end.to_string();
            add(&mut r.evidence, format!("查询期间 · {start} 至 {end}"));
            if tx.iter().any(|x| x.date < start || x.date > end) {
                add(&mut r.issues, "交易超出查询期间，请核对账期");
                return;
            }
            true
        }
        Some(_) => {
            add(&mut r.issues, "查询起止日期顺序异常");
            return;
        }
        None => false,
    };
    if tx.is_empty() {
        add(
            &mut r.issues,
            "未发现完整流水或期末余额，请核对原件，不能据此推定零余额",
        );
        return;
    }
    if tx.len() != expected {
        add(
            &mut r.issues,
            "部分流水行无法核实，请对照原件检查缺行和余额列",
        )
    }
    // Keep a candidate date even if a separate arithmetic check fails. The
    // date is never treated as a printed statement endpoint in this case.
    let last_day = tx.iter().map(|t| t.date).max().unwrap();
    if !valid_range {
        r.date = last_day.to_string();
        add(&mut r.issues, "日期来自最后一笔交易，请核实截止日期");
    } else if !r.date.starts_with(&last_day.format("%Y-%m").to_string()) {
        add(
            &mut r.issues,
            "本期未检出交易，末笔余额来自更早月份，请核实后续是否有交易",
        );
    }
    let forward = tx
        .windows(2)
        .all(|t| t[0].date <= t[1].date && t[0].after.checked_add(t[1].value) == Some(t[1].after));
    let reverse = tx
        .windows(2)
        .all(|t| t[0].date >= t[1].date && t[1].after.checked_add(t[0].value) == Some(t[0].after));
    let latest = match (forward, reverse) {
        (true, true) if tx[0].after != tx.last().unwrap().after => {
            add(&mut r.issues, "同日多笔流水的排序不唯一，请确认末笔");
            for t in [&tx[0], tx.last().unwrap()] {
                add(&mut r.candidates, t.after.to_string())
            }
            return;
        }
        (true, _) => tx.last().unwrap(),
        (_, true) => &tx[0],
        _ => {
            add(
                &mut r.issues,
                "流水日期或相邻余额不连续，请核实缺行、顺序及金额",
            );
            for x in tx.iter().filter(|t| t.date == last_day).take(5) {
                add(&mut r.candidates, x.after.to_string());
            }
            return;
        }
    };
    let direction = if tx.len() == 1 {
        "单笔"
    } else if reverse {
        "倒序"
    } else {
        "正序"
    };
    add(
        &mut r.evidence,
        format!(
            "第 {} {} · {}流水 {} 笔 · {} 余额 {}",
            latest.pos,
            if excel { "行" } else { "页" },
            direction,
            tx.len(),
            latest.date,
            latest.after
        ),
    );
    if tx.len() != expected {
        add(&mut r.candidates, latest.after.to_string());
        return;
    }
    r.balance = latest.after.to_string();
    add(&mut r.issues, "仅从流水末笔读取余额，请核实账期和余额列")
}
