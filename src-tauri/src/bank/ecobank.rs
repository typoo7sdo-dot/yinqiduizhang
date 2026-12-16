//! Ecobank Ghana account balance reports have opening columns only. An
//! opening ledger amount is evidence for a reviewer, never a closing amount.
use super::{amount, currency, issue, unique, Decimal, Line, NaiveDate, Record, Regex};
use std::collections::HashMap;

#[cfg(test)]
mod tests;

pub(super) fn report_day(line: &str) -> Option<NaiveDate> {
    let raw = line
        .split_once("REPORT DATE/TIME")?
        .1
        .trim_start_matches([' ', ':'])
        .split_whitespace()
        .next()?;
    NaiveDate::parse_from_str(raw, "%m/%d/%Y").ok()
}

fn ledger(row: &str) -> Option<(String, Decimal)> {
    // Require all four currency-prefixed cells in the advertised order:
    // Opening Available, Opening Ledger, Total Credits, Total Debits.
    let cells: Vec<_> = re!(r"\b([A-Z]{3}) *([-+(0-9]\S*)(?: |$)")
        .captures_iter(row)
        .filter(|c| currency(&c[1]).is_some())
        .collect();
    let [available, ledger, credits, debits] = cells.as_slice() else {
        return None;
    };
    let code = &ledger[1];
    if [available, credits, debits]
        .iter()
        .any(|v| &v[1] != code || amount(&v[2]).is_none())
        || cells
            .windows(2)
            .any(|w| w[0].get(0).unwrap().end() != w[1].get(0).unwrap().start())
    {
        return None;
    }
    Some((code.to_owned(), amount(&ledger[2])?))
}

pub(super) fn opening_rows(lines: &[Line]) -> Option<Vec<Record>> {
    if !lines
        .iter()
        .take(8)
        .any(|l| l.text == "ACCOUNT BALANCES REPORT")
        || !lines
            .iter()
            .take(12)
            .any(|l| l.text.contains("ECOBANK GHANA"))
        || lines
            .iter()
            .any(|l| l.text.contains("STATEMENT FROM DATE") || l.text.contains("CLOSING BALANCE"))
    {
        return None;
    }
    let header = lines.iter().position(|l| {
        l.text.contains(
        "ACCOUNT NUMBER ACCOUNT NAME OPENING AVAILABLE OPENING LEDGER TOTAL CREDITS TOTAL DEBITS"
    )
    })?;
    let stamp = lines[..header]
        .iter()
        .find(|l| l.text.contains("REPORT DATE/TIME"));
    let day = stamp.and_then(|l| report_day(&l.text));
    let mut positions = HashMap::new();
    let mut records: Vec<Record> = vec![];
    // Repeated serial numbers can describe the very same account. Keep one
    // source with all evidence. Never add repeated balances or choose the first
    // figure when a later line disagrees or is unreadable.
    for line in &lines[header + 1..] {
        let Some(caps) = re!(r"^\d+ ([0-9]{5,46}) ").captures(&line.text) else {
            continue;
        };
        let account = caps[1].to_owned();
        let pos = *positions.entry(account.clone()).or_insert_with(|| {
            let mut r = Record {
                page: line.page,
                end_page: line.page,
                layout: super::ECOBANK_OPENING.into(),
                bank: "ECOBANK".into(),
                account,
                report_date: day.map(|d| d.to_string()).unwrap_or_default(),
                amounts: vec![String::new()],
                ..Default::default()
            };
            if let Some(l) = stamp {
                r.evidence.push(l.evidence());
            }
            r.evidence.push(lines[header].evidence());
            records.push(r);
            records.len() - 1
        });
        let r = &mut records[pos];
        r.end_page = line.page;
        unique(&mut r.evidence, line.evidence());
        let Some((code, value)) = ledger(&line.text) else {
            issue(r, "期初余额列不完整或币种不一致，请逐项核实");
            continue;
        };
        if !r.currency.is_empty() && r.currency != code {
            issue(r, "同一账号存在不同币种，请核实账户归属");
            r.currency.clear();
        } else if r.issues.is_empty() {
            r.currency = code;
            if r.candidates
                .first()
                .is_some_and(|v| amount(v) != Some(value))
            {
                issue(r, "同一账号存在不同的期初账面余额，请核实原件");
            } else if r.candidates.is_empty() {
                r.candidates.push(value.to_string());
            }
        }
    }
    for r in &mut records {
        if !r.issues.is_empty() {
            r.candidates.clear();
        }
        issue(r, "报表仅列期初账面余额，请核实月末余额及截止日期");
    }
    (!records.is_empty()).then_some(records)
}
