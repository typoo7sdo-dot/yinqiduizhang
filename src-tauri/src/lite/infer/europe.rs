//! Statement profiles with explicit balance roles. Work from the issuer's
//! headings and labelled rows, never arbitrary occurrences in remittance text.
use super::{add, bank, NaiveDate, Row};
use regex::Regex;
use rust_decimal::Decimal;
use std::collections::BTreeMap;

mod bilingual;
mod daily;
mod ledger;
#[cfg(test)]
mod tests;

const BROKEN: &str = "未找到完整的账户或账期摘要，请核实原件";
const MISMATCH: &str = "期初余额加收入减支出与本期余额不符，请核实原件";
const UNSURE: &str = "存在多种账号写法，请确认本地收付款账号";

/// Split whitespace but preserve column breaks where the issuer places
/// names, account numbers and statement numbers side by side.
fn columns(s: &str) -> Vec<&str> {
    s.split("    ")
        .map(str::trim)
        .filter(|v| !v.is_empty())
        .collect()
}
fn lines(s: &str) -> Vec<&str> {
    s.lines().map(str::trim).filter(|v| !v.is_empty()).collect()
}
fn compact(s: &str) -> String {
    s.split_whitespace().collect::<String>().to_uppercase()
}
fn plain(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}
fn date(s: &str) -> Option<NaiveDate> {
    if rx!(r"^\d{8}$").is_match(s) {
        NaiveDate::parse_from_str(s, "%d%m%Y").ok()
    } else {
        bank::dates(&s.to_uppercase(), false).first().map(|v| v.day)
    }
}
fn money(s: &str) -> Option<Decimal> {
    let s = s.trim().replace('−', "-");
    let s = s.strip_suffix("CR").unwrap_or(&s);
    let neg = s.ends_with("DR") || s.ends_with('-');
    let raw = s
        .strip_suffix("DR")
        .or_else(|| s.strip_suffix('-'))
        .unwrap_or(s);
    if neg && raw.starts_with(['-', '+']) {
        return None;
    }
    let normal = if rx!(r"^[+-]?(?:[0-9]+|[0-9]{1,3}(?:\.[0-9]{3})+),[0-9]{2}$").is_match(raw) {
        raw.replace('.', "").replace(',', ".")
    } else if rx!(r"^[+-]?(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)\.[0-9]{2}$").is_match(raw) {
        raw.replace(',', "")
    } else {
        return None;
    };
    let amount = Decimal::from_str_exact(&normal).ok()?;
    Some(if neg { -amount.abs() } else { amount })
}

fn new(profile: &str, bank: &str, page: usize, end_page: usize) -> Row {
    Row {
        page,
        end_page,
        bank: bank.into(),
        raw_bank: bank.into(),
        format: format!("lite2:{profile}"),
        format_name: format!("{bank} · {profile}"),
        ..Default::default()
    }
}
fn note(r: &mut Row, s: &str) {
    if !s.is_empty() && r.evidence.len() < 14 {
        add(&mut r.evidence, s.chars().take(250).collect::<String>());
    }
}
fn acct(s: &str) -> String {
    let n = compact(s);
    if rx!(r"^(?:[0-9]{4,32}|[0-9]{3,12}(?:[-/][0-9]+)+)$").is_match(&n) {
        n
    } else {
        String::new()
    }
}
fn iban(s: &str) -> Option<String> {
    let v = compact(s);
    let v = rx!(r"(?-u:DE\d{20}|AT\d{18}|GB\d{2}[A-Z]{4}\d{14}|IT\d{2}[A-Z]\d{10}[A-Z0-9]{12})")
        .find(&v)?
        .as_str();
    // ISO 13616 check digits; never infer missing account digits from an invalid IBAN.
    let remainder = v
        .bytes()
        .skip(4)
        .chain(v.bytes().take(4))
        .fold(0_u32, |acc, c| {
            let n = (c as char).to_digit(36).unwrap();
            (acc * if n < 10 { 10 } else { 100 } + n) % 97
        });
    (remainder == 1).then(|| v.to_string())
}
fn account(r: &mut Row, local: &str, alt: Option<String>) {
    let id = acct(local);
    r.account = id.clone();
    if let Some(v) = alt {
        if id.is_empty() {
            r.account = v;
            add(&mut r.issues, "原件仅提供 IBAN，请确认导出账号");
        } else {
            add(&mut r.identifiers, v);
        }
    }
}
fn balance(r: &mut Row, day: Option<NaiveDate>, n: Option<Decimal>) {
    if let Some(d) = day {
        r.date = d.to_string();
    }
    if let Some(v) = n {
        r.balance = v.to_string();
        add(&mut r.candidates, r.balance.clone());
    }
}
fn verify(r: &mut Row, opening: Option<Decimal>, paid: Option<Decimal>, received: Option<Decimal>) {
    r.proof
        .totals(opening, received, paid.map(|d| d.abs()), money(&r.balance));
    if let Some(v) = opening {
        r.opening = v.to_string()
    }
    if let (Some(start), Some(dr), Some(cr), Some(end)) =
        (opening, paid, received, money(&r.balance))
    {
        if start.checked_add(cr).and_then(|v| v.checked_sub(dr.abs())) != Some(end) {
            add(&mut r.issues, MISMATCH);
            r.balance.clear();
        } else {
            note(r, "已核对期初余额、收支合计和期末余额");
        }
    } else if !r.balance.is_empty() {
        add(&mut r.issues, "未能完整核算期初、收支和期末余额，请核实")
    }
}
fn corroborate(r: &mut Row, extra: Decimal) {
    if money(&r.balance).is_some_and(|v| v != extra) {
        add(&mut r.issues, "摘要与所列期末余额不一致，请核实");
        add(&mut r.candidates, extra.to_string());
        r.balance.clear();
    }
}
/// Keep one latest dated statement per account. A broken later statement
/// must not make an earlier statement silently appear complete.
fn latest(rows: Vec<(Row, Option<Decimal>)>) -> Vec<Row> {
    let mut out = vec![];
    let mut groups = BTreeMap::new();
    for (mut r, opening) in rows {
        if r.account.is_empty() || r.date.is_empty() {
            add(&mut r.issues, BROKEN);
            out.push(r);
            continue;
        }
        groups
            .entry((r.bank.clone(), r.account.clone(), r.currency.clone()))
            .or_insert_with(Vec::new)
            .push((r, opening));
    }
    for mut entries in groups.into_values() {
        entries.sort_by(|a, b| a.0.date.cmp(&b.0.date));
        let mut issue = None;
        for pair in entries.windows(2) {
            let (prev, _) = &pair[0];
            let (next, opening) = &pair[1];
            if prev.date.get(..7) != next.date.get(..7) {
                issue = Some("同一账户包含不同月份的日结，请核实目标月");
            }
            if !prev.identifiers.is_empty()
                && !next.identifiers.is_empty()
                && prev.identifiers != next.identifiers
            {
                issue = Some("同一账号的日结单存在不同 IBAN，请核实归属");
            }
            if prev.date == next.date {
                if prev.balance != next.balance {
                    issue = Some("同一日结日期有不同余额，请核对各页");
                }
            } else if opening.is_some() && money(&prev.balance) != *opening {
                issue = Some("相邻日结单余额不衔接，请核实缺页或期间缺口");
            }
            if prev.balance.is_empty() || !prev.issues.is_empty() {
                issue = Some("日结单存在未核实的收支或余额，请复核")
            }
        }
        let n = entries.len();
        if let Some((mut r, _)) = entries.pop() {
            if let Some(msg) = issue {
                add(&mut r.issues, msg);
            }
            if n > 1 {
                note(&mut r, &format!("按实际日期选取 {n} 份日结中的最近一期"));
            }
            out.push(r)
        }
    }
    out
}

pub(super) fn parse(pages: &[String]) -> Option<Vec<Row>> {
    let header = compact(&pages.first()?.lines().take(34).collect::<String>());
    let any = |s: &str| header.contains(s);
    let is_boc = |h: &str| {
        (h.contains("BANKOFCHINA") || h.contains("中国银行"))
            && (h.contains("ACCOUNTNUMBER/账户号码") || h.contains("REFERENZNR./账号"))
    };
    let mut rows = if any("DEUTSCHEBANK") && any("KONTOSTANDSMITTEILUNG") && any("KONTOSTANDPER") {
        vec![ledger::advice(pages, false)]
    } else if any("HYPOVEREINSBANK") && any("IHRNEUERKONTOSTAND") {
        vec![ledger::advice(pages, true)]
    } else if is_boc(&header) {
        // A PDF may concatenate statements, including repeated identifiers on
        // continuation pages. Only a new full statement header starts a block.
        let mut starts: Vec<_> = pages
            .iter()
            .enumerate()
            .filter_map(|(j, p)| {
                let h = compact(&p.lines().take(35).collect::<String>());
                (j == 0 || (is_boc(&h) && h.contains("起始日期") && h.contains("客户号")))
                    .then_some(j)
            })
            .collect();
        starts.push(pages.len());
        starts
            .windows(2)
            .map(|w| bilingual::boc(&pages[w[0]..w[1]], w[0] + 1))
            .collect()
    } else if any("KONTOAUSZÜGE") && any("STARTDATUMENDDATUMSUMMESOLLSUMMEHABENSTARTSALDOENDSALDO")
    {
        daily::german(pages)
    } else if any("CAMT") && (any("ELEKTRONISCHERKONTOAUSZUG") || any("ELECTRONICACCOUNTSTATEMENT"))
    {
        daily::camt(pages)
    } else if any("DB-DIRECTINTERNET") && any("TAGESAUSZUG") {
        daily::db(pages)
    } else if any("KONTOAUSZUG")
        && any("AUSZUGSDATUM")
        && any("AKTUELLERSALDO")
        && any("KONTONUMMER")
    {
        daily::austria(pages)
    } else if any("KONTOAUSZÜGE") && any("AUSZUGSNUMMERSALDOWÄHRUNGDATUM") {
        daily::index(pages)
    } else if any("TRANSACTIONLIST") && any("CLOSINGLEDGERBALANCEON") && any("DATEFROM") {
        vec![ledger::transaction(pages)]
    } else if any("YOURSTATEMENT") && (any("HSBC") || any("HBUKGB")) && any("ACCOUNTNUMBER")
        || any("CONTO:") && any("MIDLIT") && any("IBAN:")
    {
        vec![ledger::hsbc(pages)]
    } else if any("ACCOUNTSTATEMENT")
        && any("STATEMENTDATE")
        && any("OPENINGBALANCE")
        && any("CLOSINGBALANCE")
        && any("IBAN:DE")
    {
        vec![ledger::scan(pages)]
    } else {
        return None;
    };
    if rows.is_empty() {
        let mut r = new("欧洲账户摘要", "", 1, pages.len());
        add(&mut r.issues, BROKEN);
        rows.push(r)
    }
    for r in &mut rows {
        r.raw_account.clone_from(&r.account);
        r.raw_bank.clone_from(&r.bank);
        if r.currency.is_empty() {
            add(&mut r.issues, "未找到明确的币种，请确认")
        }
        if r.page == 0 || r.page > r.end_page || r.end_page > pages.len() {
            r.page = 1;
            r.end_page = pages.len();
            add(&mut r.issues, BROKEN)
        }
    }
    Some(rows)
}
