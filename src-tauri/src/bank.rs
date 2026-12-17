//! Parse bank statements, keeping page-local evidence separate from financial decisions.
use crate::Record;
use chrono::{Months, NaiveDate};
use regex::Regex;
use rust_decimal::Decimal;
use std::collections::HashSet;

macro_rules! re {
    ($p:literal) => {{
        static RX: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new($p).unwrap());
        &*RX
    }};
}

fn unique<T: PartialEq>(values: &mut Vec<T>, value: T) {
    if !values.contains(&value) {
        values.push(value)
    }
}

mod ecobank;

pub(crate) fn normalize(s: &str) -> String {
    // Recover French group separators inside a column before collapsing inter-column gaps.
    let s = if s.contains("    ") && s.as_bytes().iter().any(u8::is_ascii_digit) {
        s.split("    ")
            .map(|c| {
                if re!(r"^ *-?[0-9]{1,3}(?: [0-9]{3})+(?:[,.][0-9]{1,2})? *$").is_match(c) {
                    c.replace(' ', "")
                } else {
                    c.to_owned()
                }
            })
            .collect::<Vec<_>>()
            .join("    ")
    } else {
        s.to_owned()
    };
    s.replace(['\u{ad}', '\u{fffe}', '‐', '‑', '−', '–', '－'], "-")
        .replace('：', ":")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase()
}

fn identify(text: &str) -> &'static str {
    for (bank, markers) in [
        (
            "AFG BANK",
            &["AFGBANK", "AFGB GN", "AFGBGN", "AFG NUMERO"][..],
        ),
        (
            "UBA",
            &[
                "UNITED BANK FOR AFRICA",
                "UNITEDBANKFORAFRICA",
                "UBALGS",
                "STATEMENT UBA",
            ],
        ),
        ("BCI", &["BCIGU", "BCI GUI", "NOUVEAU SOLDE AU"]),
        ("PROVIDUS", &["PROVIDUS"][..]),
        (
            "ECOBANK",
            &[
                "ECOBANK",
                "BTR ACCOUNT ACTIVITY",
                "INTRA DAY ACCOUNT SUMMARY REPORT",
            ],
        ),
        ("STANBIC", &["STANBIC", "PROVISIONAL STATEMENT"]),
        (
            "ZENITH",
            &[
                "ZENITH",
                "OPENING BALANCE DATE LEDGER BALANCE",
                "DESCRIPTION/PAYEE/MEMO",
                "EFFECTIVE CREATE DATE",
            ],
        ),
        (
            "FIRST BANK",
            &["FIRSTBANKNIGERIA", "FIRSTCONTACT", "FIRST BANK OF NIGERIA"],
        ),
        (
            "FAB",
            &["FIRSTATLANTICBANK", "FIRST ATLANTIC", "ATLANTIC FLEX"],
        ),
        (
            "GT BANK",
            &[
                "GTBANK",
                "GUARANTY TRUST",
                "GT BANK",
                "CUSTOMER STATEMENT PRINT DATE",
            ],
        ),
        (
            "SOCIETE GENERALE",
            &[
                "SOCIETE GENERALE",
                "SOCIÉTÉ GÉNÉRALE",
                "SG CONNECT",
                "MOUVEMENTS HISTORY",
                "SOCIETEGENERALE",
                "USD TRANSFER IN TRANSIT",
            ],
        ),
        (
            "ACCESS",
            &[
                "ACCESS BANK",
                "ACCESSBANK",
                "ACCOUNT STATEMENT SUMMARY DETAILS",
                "TOTAL LODGEMENTS",
            ],
        ),
        (
            "VISTA",
            &[
                "VISTAGUI",
                "VISTA GUI",
                "VISTA BANK",
                "VIST GUI",
                "BALANCE AT PERIOD S",
            ],
        ),
        ("中国农业银行", &["中国农业银行", "农业 业银行股份"]),
    ] {
        if markers.iter().any(|m| text.contains(m)) {
            return bank;
        }
    }
    ""
}

pub(crate) fn account(line: &str) -> Option<String> {
    if let Some(caps) = re!(r"^GN\d{3} \d{3} (\d{7,18}) \d{2}$").captures(line) {
        return Some(caps[1].to_owned());
    }
    // Only header labels are allowed here. Transfer narratives often contain other accounts.
    if re!(r"^(?:\d+ )?\d{1,4}[-/]").is_match(line) {
        return None;
    }
    let caps = re!(r"(?:\b(?:ACCOUNT|ACCT|A/C) *(?:NUMBER|NO\.?|N[°º]|#)|^ACCOUNT *:|(?:NUM[ÉE]RO|N[°º]) *(?:DE *)?COMPTE|\bCOMPTE|账号) *[:#]? *(?:(?:CA|SA|CD) +)?([A-Z]{0,3}\d{3,}(?:[-/]\d+)*)(?:\s|$|[,;])").captures(line)?;
    let raw = &caps[1];
    (raw.len() >= 5 && raw.len() <= 46).then(|| raw.to_owned())
}

pub(crate) fn currency(line: &str) -> Option<&str> {
    if let Some(m) =
        re!(r"\b(?:NGN|GHS|USD|XOF|GNF|EUR|GBP|CNY|XAF|SLL|SLE|CAD|CHF|ZAR)\b").find(line)
    {
        return Some(m.as_str());
    }
    for (label, code) in [
        ("NAIRA", "NGN"),
        ("CEDI", "GHS"),
        ("US DOLLAR", "USD"),
        ("UNITED STATES DOLLAR", "USD"),
        ("FRANC GUIN", "GNF"),
        ("FRANCGUIN", "GNF"),
        ("DOLLAR US", "USD"),
        ("DOLLARS AMERICAINS", "USD"),
        ("FRANCS GUIN", "GNF"),
        ("奈拉", "NGN"),
        ("塞地", "GHS"),
        ("美元", "USD"),
    ] {
        if line.contains(label) {
            return Some(code);
        }
    }
    None
}

#[derive(Clone, Copy)]
pub(crate) struct Date {
    pub(crate) day: NaiveDate,
    pub(crate) start: usize,
    pub(crate) end: usize,
}

pub(crate) fn dates(line: &str, us: bool) -> Vec<Date> {
    re!(r"(?:[0-9]{4}[-/.年][0-9]{1,2}[-/.月][0-9]{1,2}日?|[0-9]{1,2}(?:[-/.][0-9]{1,2}[-/.]|[-/ .](?:JAN|FEB|F[EÉ]V|MAR|APR|AVR|MAY|MAI|JUN|JUI|JUL|AUG|AO[UÛ]|SEP|OCT|NOV|D[EÉ]C)[A-ZÉÛ]{0,7},?[-/ .]|[A-Z]{3})(?:[0-9]{4}|[0-9]{2}))")
        .find_iter(line)
        .filter_map(|m| {
            let expanded = re!(r"^(\d{1,2})([A-Z]{3})(\d{2,4})$").replace(m.as_str(), "$1-$2-$3");
            let mut parts = expanded.split(['-', '/', ' ', '.', '年', '月', '日']);
            let first = parts.next()?;
            let middle = parts.next()?.trim_end_matches(',');
            let third = parts.next()?;
            let a: u32 = first.parse().ok()?;
            let b: u32 = match middle.parse() {
                Ok(x) => x,
                Err(_) => match middle.chars().take(3).collect::<String>().as_str() {
                    "JAN" => 1, "FEB" | "FEV" | "FÉV" => 2, "MAR" => 3, "APR" | "AVR" => 4,
                    "MAY" | "MAI" => 5, "JUN" | "JUI" if !middle.starts_with("JUIL") => 6,
                    "JUL" | "JUI" => 7, "AUG" | "AOÛ" | "AOU" => 8, "SEP" => 9,
                    "OCT" => 10, "NOV" => 11, "DEC" | "DÉC" => 12, _ => return None,
                }
            };
            let c: u32 = third.parse().ok()?;
            let (year, month, day) = if first.len() == 4 {
                (a, b, c)
            } else {
                let y = if third.len() == 2 { 2000 + c } else { c };
                if middle.parse::<u32>().is_ok() && (b > 12 || (us && a <= 12)) {
                    (y, a, b)
                } else {
                    (y, b, a)
                }
            };
            if !(1900..=2199).contains(&year) {
                return None;
            }
            Some(Date { day: NaiveDate::from_ymd_opt(year as i32, month, day)?, start: m.start(), end: m.end() })
        }).collect()
}

// Parse an entire token, never part of an account, date or reference. Monetary values
// stay decimal, even during comparisons of totals and running balances.
fn amount(token: &str) -> Option<Decimal> {
    let token = token.trim_matches([':', ' ']);
    if token.starts_with('(') != token.ends_with(')') {
        return None;
    }
    let negative = token.starts_with('-')
        || token.ends_with('-')
        || token.ends_with("DR")
        || (token.starts_with('(') && token.ends_with(')'));
    let t = token
        .trim_end_matches("DR")
        .trim_end_matches("CR")
        .trim_matches(['$', '₦', '€', '(', ')', '+', '-']);
    if !re!(r"^\d+(?:[,.]\d+)*$").is_match(t) {
        return None;
    }
    let sep = t.rfind([',', '.']);
    let is_decimal = sep.is_some_and(|i| t.len() - i <= 3);
    let (integer, fraction) = match sep {
        Some(i) if is_decimal => (&t[..i], &t[i + 1..]),
        _ => (t, ""),
    };
    if integer.contains([',', '.'])
        && (!re!(r"^\d{1,3}(?:,\d{3})+$|^\d{1,3}(?:\.\d{3})+$").is_match(integer)
            || (is_decimal && integer.contains(t.as_bytes()[sep?] as char)))
    {
        return None;
    }
    let mut value = integer.replace([',', '.'], "");
    if !fraction.is_empty() {
        value.push('.');
        value.push_str(fraction);
    }
    if negative {
        value.insert(0, '-');
    }
    Decimal::from_str_exact(&value).ok()
}

pub(crate) fn first_money(s: &str) -> Option<Decimal> {
    let s = s.trim_start_matches([' ', ':', '=', '|']);
    let s = re!(r"^(?:NGN|GHS|USD|XOF|GNF|EUR|GBP|CNY|XAF|SLL|SLE|CAD|CHF|ZAR|₦|\$|€) *")
        .replace(s, "");
    if let Some(m) = re!(r"^-?\d{1,3}(?: \d{3})+(?:[,.]\d{1,2})?(?: |$)").find(&s) {
        return amount(&m.as_str().replace(' ', ""));
    }
    let mut iter = s.split_whitespace();
    let mut value = amount(iter.next()?)?;
    if let Some(word) = iter.next() {
        if word == "DR" {
            value = -value.abs();
        } else if word.starts_with(|c: char| c.is_ascii_digit() || matches!(c, '.' | ',')) {
            return None;
        }
    }
    Some(value)
}

pub(crate) fn last_money(s: &str) -> Option<Decimal> {
    let mut tokens = s.split_whitespace().rev();
    let last = tokens.next()?;
    if last == "DR" || last == "CR" {
        let value = amount(tokens.next()?)?;
        Some(if last == "DR" { -value.abs() } else { value })
    } else {
        amount(last)
    }
}

#[derive(Clone)]
struct Line {
    page: usize,
    text: String,
}

impl Line {
    fn evidence(&self) -> String {
        format!(
            "第 {} 页 · {}",
            self.page,
            self.text.chars().take(350).collect::<String>()
        )
    }
}

fn issue(r: &mut Record, warning: &str) {
    unique(&mut r.issues, warning.to_owned())
}

impl Line {
    fn candidate(&self, r: &mut Record, value: Decimal) {
        unique(&mut r.candidates, value.to_string());
        unique(&mut r.evidence, self.evidence());
    }
}

pub(crate) const INTRADAY: &str = "ecobank-intraday";
pub(crate) const ECOBANK_OPENING: &str = "ecobank-opening";
const AVAILABLE_ONLY: &str = "仅见可用余额，不能视为月末账面余额";
const NO_CURRENCY: &str = "未找到明确的币种，请确认";
const NO_PERIOD: &str = "账期未明确覆盖目标月末，请确认截止日期";
const NO_CLOSING: &str = "期末余额待确认";

pub(crate) fn only_intraday_gaps(r: &Record) -> bool {
    r.issues.iter().any(|s| s == AVAILABLE_ONLY)
        && r.issues.iter().all(|s| {
            matches!(
                s.as_str(),
                AVAILABLE_ONLY | NO_CURRENCY | NO_PERIOD | NO_CLOSING
            )
        })
}

// The report timestamp is printed once above all account blocks. Only use
// Ecobank Ghana's US-formatted header, never transaction dates or the filename.
fn intraday_header(lines: &[String], page: usize) -> Option<(NaiveDate, Line)> {
    if !lines
        .iter()
        .take(12)
        .any(|s| s.contains("INTRA DAY ACCOUNT SUMMARY REPORT"))
    {
        return None;
    }
    let header = &lines[..lines.iter().position(|s| account(s).is_some())?];
    if !header
        .iter()
        .any(|s| s.contains("INTRA DAY ACCOUNT SUMMARY REPORT"))
        || !header.iter().any(|s| s.contains("ECOBANK GHANA"))
    {
        return None;
    }
    let mut dates = header.iter().filter(|s| s.contains("REPORT DATE/TIME"));
    let line = dates.next()?;
    let day = ecobank::report_day(line)?;
    dates.next().is_none().then(|| {
        (
            day,
            Line {
                page,
                text: line.clone(),
            },
        )
    })
}

// A stable available balance on the morning after month-end is a candidate
// for review, not evidence of a ledger closing balance. Do not mix blocks.
fn intraday_candidate(
    lines: &[Line],
    r: &mut Record,
    day: NaiveDate,
    header: &Line,
    end: NaiveDate,
) {
    if day.pred_opt() != Some(end)
        || r.page != r.end_page
        || r.bank != "ECOBANK"
        || r.account.is_empty()
        || !r.aliases.is_empty()
        || !r.candidates.is_empty()
        || !r.amounts[0].is_empty()
        || !r.date.is_empty()
    {
        return;
    }
    let amounts = |label: &str| {
        let mut hits = lines
            .iter()
            .filter_map(|line| line.text.split_once(label).map(|(_, v)| (line, v)));
        let (line, raw) = hits.next()?;
        if currency(raw).is_some_and(|v| v != r.currency) {
            return None;
        }
        let value = first_money(raw)?;
        hits.next().is_none().then_some((line, value))
    };
    let Some((open_line, opening)) = amounts("OPENING AVAILABLE") else {
        return;
    };
    let Some((current_line, available)) = amounts("CURRENT AVAILABLE") else {
        return;
    };
    let Some(idle) = lines
        .iter()
        .find(|l| re!(r"\bNO ACTIVIT(?:IES|ES|Y) FOUND TO DISPLAY\b").is_match(&l.text))
    else {
        return;
    };
    if opening != available
        || account(&open_line.text).as_ref() != Some(&r.account)
        || lines
            .iter()
            .any(|l| re!(r"^(?:\d+ +)?\d{1,2}/\d{1,2}/\d{4}\b").is_match(&l.text))
    {
        return;
    }
    r.layout = INTRADAY.into();
    r.report_date = day.to_string();
    current_line.candidate(r, available);
    unique(&mut r.evidence, header.evidence());
    unique(&mut r.evidence, idle.evidence());
}

pub fn parse(pages: &[String], month: &str) -> Vec<Record> {
    let Some(start) = NaiveDate::parse_from_str(&format!("{month}-01"), "%Y-%m-%d").ok() else {
        return Vec::new();
    };
    let Some(end) = start
        .checked_add_months(Months::new(1))
        .and_then(|d| d.pred_opt())
    else {
        return Vec::new();
    };
    let mut groups: Vec<Vec<Line>> = vec![];
    let mut lines = Vec::new();
    let mut current = String::new();
    let mut duplicate = false;
    let mut seen = HashSet::new();
    let mut empty = false;
    let mut headers = Vec::with_capacity(pages.len());
    for (p, page) in pages.iter().enumerate() {
        let list: Vec<_> = page
            .lines()
            .map(normalize)
            .filter(|s| !s.is_empty())
            .collect();
        headers.push(intraday_header(&list, p + 1));
        let body = list
            .iter()
            .map(|s| re!(r"(?:^| )PAGE *:? *\d+ *(?:(?:OF|/) *\d+)?$").replace(s, ""))
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
        if body.len() > 90 && !seen.insert(body) {
            duplicate = true;
            continue;
        }
        if !page.chars().any(|x| x.is_ascii_digit()) {
            empty = true;
        }
        let next = list.iter().find_map(|s| account(s));
        let new_format = list.iter().take(6).any(|s| s.contains("发生日期"));
        if !lines.is_empty()
            && (new_format
                || next
                    .as_ref()
                    .is_some_and(|id| !current.is_empty() && *id != current))
        {
            groups.push(std::mem::take(&mut lines));
            current.clear();
        }
        for text in list {
            if let Some(id) = account(&text) {
                if !current.is_empty() && current != id {
                    groups.push(std::mem::take(&mut lines));
                }
                current = id;
            }
            lines.push(Line { page: p + 1, text });
        }
    }
    if !lines.is_empty() || groups.is_empty() {
        groups.push(lines);
    }
    let document_bank = identify(&normalize(pages.first().map_or("", String::as_str)));
    let mut records = Vec::new();
    for g in &groups {
        if let Some(openings) = ecobank::opening_rows(g) {
            records.extend(openings);
        } else {
            let mut r = parse_group(g, start, end, document_bank, pages.len());
            if let Some(Some((day, header))) = headers.get(r.page.saturating_sub(1)) {
                intraday_candidate(g, &mut r, *day, header, end);
            }
            records.push(r);
        }
    }
    if let [single] = records.as_mut_slice() {
        single.page = 1;
        single.end_page = pages.len().max(1);
    }
    for r in &mut records {
        if empty {
            issue(r, "存在未识别页，请检查是否遗漏账户或金额");
        }
        if duplicate {
            unique(&mut r.evidence, "已忽略内容相同的重复页".to_owned());
        }
    }
    records
}

fn parse_group(
    lines: &[Line],
    start: NaiveDate,
    end: NaiveDate,
    fallback: &str,
    page_count: usize,
) -> Record {
    let header = lines
        .iter()
        .take(30)
        .map(|l| l.text.as_str())
        .collect::<Vec<_>>()
        .join(" ");
    let mut bank = identify(&header);
    if bank.is_empty() && !header.contains("EXTRAITDECOMPTE") {
        bank = fallback;
    }
    if bank.is_empty() {
        bank = identify(
            &lines
                .iter()
                .rev()
                .take(15)
                .map(|l| l.text.as_str())
                .collect::<Vec<_>>()
                .join(" "),
        );
    }
    let mut r = Record {
        page: lines.first().map_or(1, |l| l.page),
        end_page: lines.last().map_or(1, |l| l.page),
        bank: bank.to_string(),
        amounts: vec![String::new()],
        ..Default::default()
    };
    let btr = header.contains("BTR ACCOUNT ACTIVITY");
    let french = header.contains("EXTRAIT DE COMPTE")
        || header.contains("EXTRAITDECOMPTE")
        || header.contains("SOLDE");
    let us_dates = btr || bank == "FAB";
    let mut numbers: Vec<String> = vec![];
    let mut currencies = Vec::new();
    let mut closing: Vec<Decimal> = vec![];
    let mut opening = None;
    let mut carried = None;
    let mut total_debit = None;
    let mut total_credit = None;
    let mut count = 0;
    let mut printed_total = None;
    let mut rows = vec![];
    let mut weak_rows = vec![];
    let mut period = None;
    let mut final_date = false;
    let mut in_table = false;
    let mut totals = None;
    let mut no_movements = false;
    let mut incomplete = false;
    let mut first_day = None;
    let mut ambiguous_date = false;
    for (index, line) in lines.iter().enumerate() {
        let s = line.text.as_str();
        let next = lines.get(index + 1);
        let prev = index
            .checked_sub(1)
            .and_then(|i| lines.get(i))
            .map_or("", |l| l.text.as_str());
        let date_list = dates(s, us_dates);
        let date = date_list.first();
        let is_ledger_header =
            prev.contains("OPENING BALANCE DATE") && prev.contains("LEDGER BALANCE");
        if let Some(id) = account(s) {
            if bank.is_empty() {
                if let Some(m) = re!(r"^GN\d{3} ").find(s) {
                    r.bank = m.as_str().trim().to_owned();
                }
            }
            if !numbers.contains(&id) {
                unique(&mut r.evidence, line.evidence());
            }
            unique(&mut numbers, id);
        }
        if let Some(c) = re!(r"\bIBAN *:? *([A-Z]{0,2}\d{7,34})\b").captures(s) {
            unique(&mut numbers, c[1].to_string());
            unique(&mut r.evidence, line.evidence());
        }
        if is_ledger_header {
            if let Some(m) = re!(r"\b\d{7,22}\b").find(s) {
                unique(&mut numbers, m.as_str().to_owned());
                unique(&mut r.evidence, line.evidence());
            }
            opening = last_money(s);
            first_day = date.map(|d| d.day);
        }
        if let Some(c) = re!(r"(?:CURRENCY|DEVISE(?: DU COMPTE)?|币种) *:? *(.*)").captures(s) {
            if let Some(code) = currency(&c[1]) {
                if currencies.is_empty() {
                    unique(&mut r.evidence, line.evidence());
                }
                unique(&mut currencies, code.to_owned());
            }
        } else if is_ledger_header
            || s.contains("OPENING BALANCE")
            || s.contains("ACCOUNT TYPE")
            || s.contains("COMPTE :")
            || s.contains("COMPTE:")
            || s.contains("FRANC GUIN")
            || s.contains("DOLLARS AMERICAINS")
            || s.contains("SOLDE D'OUVERTURE")
            || s.contains("SOLDE DE CL")
            || s.len() == 3
            || prev.contains("FROM DATE TO DATE")
        {
            if let Some(code) = currency(s) {
                unique(&mut currencies, code.to_owned());
            }
        }
        if let Some(c) = re!(r"^PAGE *:? *(\d+) (?:OF|/) *(\d+)\b").captures(s) {
            printed_total = c[2].parse::<usize>().ok();
        }
        let summarized = prev.contains("FROM DATE TO DATE") && prev.contains("CLOSING BALANCE");
        let ecobank_from = bank == "ECOBANK"
            && !btr
            && date.is_some_and(|d| {
                s[..d.start].trim_end_matches([' ', ':']) == "STATEMENT FROM DATE"
            });
        let pair = date_list
            .windows(2)
            .find(|p| {
                let between = s[p[0].end..p[1].start].trim();
                summarized
                    || (ecobank_from && between.trim_end_matches([' ', ':']) == "STATEMENT TO DATE")
                    || matches!(
                        between,
                        "TO" | "TO DATE" | "AU" | "至" | "THROUGH" | "UNTIL"
                    )
                    || (matches!(between, "A" | "À") && bank == "UBA")
                    || (matches!(between, "-" | "AND")
                        && re!(r"\b(?:PERIOD|STATEMENT|FROM)\b").is_match(s))
            })
            .map(|p| (p[0].day, p[1].day));
        // PDF text can place the two labelled dates on separate lines.
        // A print timestamp or a transaction date never supplies the endpoint.
        let continuation = if ecobank_from && date_list.len() == 1 {
            next.filter(|n| n.page == line.page).and_then(|n| {
                let d = dates(&n.text, false).first().copied()?;
                (n.text[..d.start].trim_end_matches([' ', ':']) == "STATEMENT TO DATE")
                    .then_some((date_list[0].day, d.day))
            })
        } else {
            None
        };
        if let Some((a, b)) = pair.or(continuation) {
            if a <= b {
                if period.is_some_and(|d| d != (a, b)) {
                    issue(&mut r, "同一账户有不同账期，请核对");
                }
                period = Some((a, b));
                unique(&mut r.evidence, line.evidence());
                if let (Some(_), Some(n)) = (continuation, next) {
                    unique(&mut r.evidence, n.evidence());
                }
            }
        }
        if date_list.len() == 1 && s.contains("STATEMENT FOR") && s.ends_with("AND") {
            if let Some(b) = next.and_then(|l| dates(&l.text, false).first().copied()) {
                period = Some((date_list[0].day, b.day));
                unique(&mut r.evidence, line.evidence());
                unique(&mut r.evidence, next.unwrap().evidence());
            }
        }
        if bank == "AFG BANK" && s.contains("TOTAL DEBIT") && s.contains(" DU ") {
            if let (Some(a), Some(b)) = (
                date,
                next.and_then(|l| dates(&l.text, false).first().copied()),
            ) {
                period = Some((a.day, b.day));
                unique(&mut r.evidence, line.evidence());
                unique(&mut r.evidence, next.unwrap().evidence());
            }
        }
        if s.contains("CLEARED BALANCE AS AT") && !s.contains("UNCLEARED") {
            if let (Some(a), Some(b)) = (first_day, date) {
                period = Some((a, b.day));
                unique(&mut r.evidence, line.evidence());
            }
        }

        // Explicit closing amounts can occur on the last row, in the header, or under
        // a two-column opening/closing heading. A dated Balance On may also be prior month.
        let label = re!(r"\b(?:CLOSING BALANCE|ENDING BALANCE|BALANCE AT PERIOD *E(?:ND)?|SOLDE FINAL|SOLDE *DE *CL[ÔO]TURE)\b|期末余额").find(s);
        let by_date = re!(r"^(?:BALANCE ON|(?:NOUVEAU *)?SOLDE *AU)").is_match(s);
        let ledger_total = prev.contains("TOTAL DEBIT")
            && prev.contains("TOTAL CREDIT")
            && prev.contains("LEDGER BALANCE");
        let mut declared = None;
        if let Some(m) = label {
            let after = &s[m.end()..];
            declared = if let Some(d) = date.filter(|d| d.start >= m.end()) {
                if d.day == end
                    && re!(r"^(?: *:? *(?:AS (?:OF|AT)|ON|AU)?) *$").is_match(&s[m.end()..d.start])
                {
                    first_money(&s[d.end..])
                } else {
                    first_money(after)
                }
            } else {
                first_money(after)
            };
            if let Some(d) = date {
                if d.day == end {
                    final_date = true;
                } else if date_list.len() == 1 {
                    ambiguous_date = true;
                }
            }
        } else if by_date && date.is_some_and(|d| d.day == end) {
            final_date = true;
            declared = last_money(s);
            if declared.is_none() && s.contains("NOUVEAU") {
                if let Some(m) = re!(r"(-?\d{4,6}(?:,\d{3})+\.\d{2})$").captures(s) {
                    // Some scans drop the first grouping comma. Preserve the image for review.
                    declared = amount(&m[1].replace(',', ""));
                    issue(&mut r, "金额分组符异常，请核实原文");
                }
            }
        } else if summarized || ledger_total {
            declared = last_money(s);
            if ledger_total {
                let values: Vec<_> = s.split_whitespace().filter_map(amount).collect();
                if let [dr, cr, _] = values.as_slice() {
                    total_debit = Some(*dr);
                    total_credit = Some(*cr);
                }
            }
        }
        if let Some(v) = declared {
            line.candidate(&mut r, v);
            unique(&mut closing, v);
        }
        if let Some((_, post)) = s.split_once("OPENING BALANCE") {
            if let Some(v) = first_money(post) {
                if opening.is_none() {
                    unique(&mut r.evidence, line.evidence());
                }
                opening = Some(v);
            }
        }
        if s.contains("BALANCE B/F") || s.contains("BALANCE BROUGHT FORWARD") {
            carried = last_money(s).map(|v| (line, v));
        }
        if let Some((_, post)) = s.split_once("TOTAL DEBIT AMOUNT") {
            total_debit = first_money(post);
        }
        if let Some((_, post)) = s.split_once("TOTAL CREDIT AMOUNT") {
            total_credit = first_money(post);
        }
        if bank == "ECOBANK" && !btr {
            if let Some((debit, credit)) = s
                .strip_prefix("TOTAL DEBIT ")
                .and_then(|v| v.split_once(" TOTAL CREDIT "))
            {
                if let (Some(dr), Some(cr)) = (first_money(debit), first_money(credit)) {
                    total_debit = Some(dr);
                    total_credit = Some(cr);
                    unique(&mut r.evidence, line.evidence());
                }
            }
        }
        for cap in
            re!(r"NUMBER OF (?:DEBIT|CREDIT) TRANSACTION\(S\) *:? *([0-9,]+)").captures_iter(s)
        {
            count += cap[1].replace(',', "").parse::<u32>().unwrap_or_default() as u64;
        }
        if s.starts_with("TOTALS ") && bank == "ZENITH" {
            totals = last_money(s).map(|v| (line, v));
        }
        if s.contains("NO TRANSACTIONS")
            || s.contains("NO ACTIVITY")
            || s.contains("NO ACTIVITIES")
            || s.contains("NO ACTIVITES")
            || s.contains("NO MOVEMENTS")
        {
            no_movements = true;
        }
        if s.contains("CURRENT AVAILABLE")
            || (s.contains("AVAILABLE BALANCE")
                && !header.contains("CLOSING BALANCE")
                && bank == "ECOBANK")
        {
            unique(&mut r.evidence, line.evidence());
            if bank == "ECOBANK" {
                issue(&mut r, AVAILABLE_ONLY);
            }
        }
        if (s.contains("BALANCE") || s.contains("SOLDE"))
            && (s.contains("DEBIT")
                || s.contains("DÉBIT")
                || s.contains("CREDIT")
                || s.contains("WITHDRAWAL")
                || s.contains("RETRAIT")
                || s.contains("DATE TRANSACTION")
                || s.contains("RUNNING BALANCE")
                || s.contains("INTERMEDIATE BALANCE"))
        {
            in_table = true;
        }
        if s.starts_with("DISCLAIMER")
            || s.starts_with("TOTAL DEBITS")
            || s.starts_with("TOTAL MOVEMENTS")
            || s.starts_with("TOTALS ")
        {
            in_table = false;
        }
        if bank == "中国农业银行" && s.contains("CNY") {
            unique(&mut currencies, "CNY".to_owned());
            if let (Some(d), Some(cap)) = (date, re!(r"\bCNY (-?[\d,.]+) (-?[\d,.]+)").captures(s))
            {
                if let Some(v) = amount(&cap[2]) {
                    rows.push((d.day, v, line));
                }
            }
            continue;
        }
        if btr && re!(r"^\d+ ").is_match(s) {
            // BTR lists Posting Date and Value Date. Read only monetary fields prefixed
            // by the currency; transaction and customer reference numbers are not accounts.
            let cells: Vec<_> = re!(r"(XOF|GNF|GHS|USD|NGN|\$) *(-?\d[\d.,]*)")
                .captures_iter(s)
                .collect();
            let posted = date_list.iter().find(|d| s[d.start..d.end].contains('/'));
            if let (Some(d), [_, balance, ..]) = (posted, cells.as_slice()) {
                let code = &balance[1];
                if code != "$" {
                    unique(&mut currencies, code.to_string());
                }
                if let Some(value) = amount(&balance[2]) {
                    rows.push((d.day, value, line));
                }
            }
            continue;
        }
        if !in_table
            || is_ledger_header
            || label.is_some()
            || summarized
            || ledger_total
            || by_date
            || s.contains("BALANCE B/F")
            || s.contains("OPENING BALANCE")
            || s.contains("DATE CREATED")
        {
            continue;
        }
        let mut posted = date
            .copied()
            .filter(|d| re!(r"^(?:\d{1,5} )?$").is_match(&s[..d.start]));
        if bank == "ACCESS" && posted.is_none() {
            // In some statements the year wraps onto the next line below DD-Mon-.
            if let (Some(c), Some(n)) = (re!(r"^\d+ (\d{1,2}-[A-Z]{3}-) ").captures(s), next) {
                if let Some(year) = re!(r"^\d{4}\b").find(&n.text) {
                    posted = dates(&format!("{}{}", &c[1], year.as_str()), false)
                        .first()
                        .copied();
                }
            }
        }
        if let Some(d) = posted {
            let mut v = last_money(s);
            if bank == "GT BANK" && date_list.len() >= 2 {
                let after = &s[date_list[1].end..];
                v = after.split_whitespace().nth(2).and_then(amount);
            }
            if french && s.contains("SOLDE") {
                continue;
            }
            if let Some(v) = v {
                // A row with only one numeric column may be the transaction amount
                // without its running balance. Do not promote it on its own.
                if s.split_whitespace().filter_map(amount).count() < 2 {
                    weak_rows.push(d.day);
                }
                rows.push((d.day, v, line));
            } else if d.day >= start && d.day <= end {
                incomplete = true;
            }
        }
    }

    // Prefer a local account identifier but keep all alternatives until the user
    // confirms the mapping. Neither the filename nor previous balances are evidence.
    numbers.sort_by_key(|s| !s.chars().all(|c| c.is_ascii_digit()));
    if !numbers.is_empty() {
        r.account = numbers.remove(0);
    }
    r.aliases = numbers;
    if !r.aliases.is_empty()
        || r.account.contains(['-', '/'])
        || r.account.chars().any(|c| c.is_ascii_alphabetic())
    {
        issue(&mut r, "存在多种账号写法，请确认本地收付款账号");
    }
    if r.account.is_empty() {
        issue(&mut r, "未找到明确的账号，请补录");
    }
    if currencies.len() == 1 {
        r.currency = currencies.remove(0);
    } else if currencies.is_empty() {
        issue(&mut r, NO_CURRENCY);
    } else {
        issue(&mut r, "发现多个币种，请核对账户归属");
    }
    if bank.is_empty() {
        issue(&mut r, "未验证的银行版式，请对照原件确认");
    }
    if printed_total.is_some_and(|n| n > page_count) {
        issue(&mut r, "实际页数少于账单标注的页数，请核对");
    }
    if ambiguous_date {
        issue(&mut r, "期末余额日期与目标月末不符");
    }
    let covered = period.is_some_and(|(a, b)| a <= start && b >= end);
    if period == Some((start, end)) && !ambiguous_date {
        r.opening_balance = opening.map(|value: Decimal| value.to_string());
    }
    let ends_on_target = period.is_some_and(|(a, b)| a <= end && b == end);
    if ends_on_target || final_date || covered {
        r.date = end.to_string();
    } else {
        issue(&mut r, NO_PERIOD);
    }
    if let Some((_, b)) = period {
        if b != end && !final_date && !closing.is_empty() {
            closing.clear();
        }
    }
    if ambiguous_date && !final_date {
        closing.clear();
    }
    if closing.len() > 1 {
        issue(&mut r, "存在不同的期末余额，请确认");
    }
    let mut contradictory = closing.len() > 1;
    if let (Some(open), Some(dr), Some(cr), [close]) =
        (opening, total_debit, total_credit, closing.as_slice())
    {
        if !bank.is_empty() && (!dr.is_zero() || !cr.is_zero()) {
            let signature = format!(
                "{bank}|{}|{}|{}|{}",
                open.normalize(),
                dr.normalize(),
                cr.normalize(),
                close.normalize()
            );
            r.summary_hash = blake3::hash(signature.as_bytes()).to_hex().to_string();
        }
        if open.checked_add(cr).and_then(|v| v.checked_sub(dr)) != Some(*close) {
            issue(&mut r, "期初余额加贷方减借方与摘要期末余额不符");
            contradictory = true;
        }
    }
    if let Some((line, value)) = carried {
        if opening.is_some_and(|v| v != value)
            || (rows.is_empty() && closing.first().is_some_and(|v| *v != value))
        {
            line.candidate(&mut r, value);
            issue(&mut r, "结转余额与摘要不符，请核对原件");
            contradictory = true;
        }
    }
    if count > 0 && rows.is_empty() {
        issue(&mut r, "摘要标有交易笔数，但未找到相应明细");
    } else if count > 0 && count != rows.len() as u64 {
        issue(&mut r, "识别的交易笔数与单据摘要不符，请检查缺页或漏行");
    }

    // An OCR date error outside the declared interval must not flip the ordering
    // of all the other transactions on the same posting date.
    if let Some((from, through)) = period {
        let original_count = rows.len();
        rows.retain(|(d, _, _)| (from..=through).contains(d));
        if original_count != rows.len() {
            issue(&mut r, "部分流水日期超出账期，请核对原文");
        }
    }
    let ascending = rows.windows(2).all(|p| p[0].0 <= p[1].0);
    let descending = rows.windows(2).all(|p| p[0].0 >= p[1].0);
    if !ascending && !descending {
        issue(&mut r, "流水日期顺序异常，请核实末笔交易");
    }
    let latest = rows
        .iter()
        .map(|v| v.0)
        .filter(|d| *d >= start && *d <= end)
        .max();
    let mut same_day: Vec<_> = rows.iter().filter(|v| Some(v.0) == latest).collect();
    if descending && !ascending {
        same_day.reverse();
    }
    let last = same_day.last().copied();
    if let Some((_, v, line)) = last {
        line.candidate(&mut r, *v);
        if let [close] = closing.as_slice() {
            if *close != *v {
                issue(&mut r, "摘要与期内末笔流水余额不同，请核对");
                contradictory = true;
            }
        } else if ascending && descending && same_day.len() > 1 {
            issue(&mut r, "同日多笔流水，无法确定先后顺序");
        }
    }
    if let Some((line, v)) = totals {
        line.candidate(&mut r, v);
        if ends_on_target && last.is_some_and(|(_, balance, _)| *balance != v) {
            issue(&mut r, "合计行与流水末笔余额不符");
            contradictory = true;
        }
    }
    if contradictory {
        // Deliberately leave the input empty until a reviewer selects a candidate.
        return r;
    } else if let [v] = closing.as_slice() {
        r.amounts[0] = v.to_string();
    } else if let Some((d, v, _)) = last {
        r.amounts[0] = v.to_string();
        if weak_rows.contains(d) && !totals.is_some_and(|(_, total)| total == *v) {
            issue(&mut r, "流水金额列不完整，请确认选中的是余额");
        }
        if !covered || incomplete {
            issue(&mut r, "末笔余额待确认，账期或流水不完整");
        }
    } else if covered
        && ends_on_target
        && rows.is_empty()
        && (no_movements || totals.is_some_and(|(_, v)| Some(v) == opening))
    {
        if let Some(v) = opening.or_else(|| carried.map(|(_, v)| v)) {
            r.amounts[0] = v.to_string();
            unique(&mut r.candidates, v.to_string());
            unique(
                &mut r.evidence,
                "完整账期内未见交易，沿用该单据期初余额".to_string(),
            );
        }
    }
    if r.amounts[0].is_empty() {
        issue(&mut r, NO_CLOSING);
    }
    r
}

#[cfg(test)]
mod tests {
    use super::*;

    fn extract(text: &str) -> Record {
        let mut rows = parse(&[text.into()], "2024-02");
        assert_eq!(rows.len(), 1);
        rows.pop().unwrap()
    }

    #[test]
    fn date_uses_closed_period_not_printed_date_or_activity_date() {
        let r = extract("Stanbic\nAccount Number: 000012345\nCurrency USD\nPrinted on 01/03/2024\nStatement date: 01/02/2024 to 29/02/2024\nDate Debit Credit Balance\n22/02/2024 70.00 30.00\n24/02/2024 30.00 0.00\n29/02/2024 Closing balance 0.00");
        assert_eq!(r.account, "000012345");
        assert_eq!(r.date, "2024-02-29");
        assert_eq!(r.amounts, ["0.00"]);
        assert!(r.issues.is_empty(), "{:?}", r.issues);
    }
    #[test]
    fn descending_rows_with_serials_and_cross_month_value_date() {
        let r = extract("STANBIC\nAccount No: 111222333\nCurrency GHS\nPeriod: 2024/02/01 TO 2024/03/15\nDate Value date Debit Credit Balance\n1 05/03/2024 05/03/2024 1.00 500.00\n2 29/02/2024 01/03/2024 1.00 499.00\n3 28/02/2024 28/02/2024 1.00 498.00\nClosing balance 500.00");
        assert_eq!(r.amounts, ["499.00"]);
        assert_eq!(r.date, "2024-02-29");
        assert!(r.issues.is_empty(), "{:?}", r.issues);
    }
    #[test]
    fn partial_period_and_only_a_debit_are_never_enough() {
        let r = extract("ZENITH\nAccount No: 00223344\nCurrency USD\nPeriod: 01/02/24 to 26/02/24\nDate Debit Credit Balance\n26/02/24 Fee 11.00");
        assert!(r.date.is_empty());
        assert!(!r.issues.is_empty());
    }
    #[test]
    fn no_movements_rolls_only_current_document_opening() {
        let r = extract("ZENITH\nAccount No: 00003333\nOpening Balance: USD 24,412.80\nPeriod: 01/02/2024 to 29/02/2024\nNo transactions");
        assert_eq!(r.amounts, ["24412.80"]);
        assert!(r.issues.is_empty(), "{:?}", r.issues);
    }
    #[test]
    fn intraday_report_keeps_separate_accounts_and_never_uses_available() {
        let rows = parse(&["Intra Day Account Summary Report\nEcobank\nAccount : 00112233 Opening Available : 25.99\nCurrent Available: 26.99\nAccount : 00334455 Opening Available : 11.00\nCurrent Available: 10.00".into()],"2024-02");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[1].account, "00334455");
        assert!(rows
            .iter()
            .all(|r| r.amounts[0].is_empty() && !r.issues.is_empty()));
    }
    #[test]
    fn transfer_references_are_not_accounts() {
        let r = extract("BTR Account Activity\nPosting Date Debit Running Balance Customer Reference Value Date\n1 Transfer 02/01/2024 111 GNF 1,000 GNF 34,000 11223344 02/01/2024\n2 Transfer 02/29/2024 222 GNF 5,000 GNF 39,000 99887766 03/01/2024");
        assert_eq!(r.amounts, ["39000"]);
        assert!(r.account.is_empty());
        assert!(r.date.is_empty());
        assert!(!r.issues.is_empty());
    }
    #[test]
    fn contradictory_summary_needs_review_even_when_arithmetic_balances() {
        let r = extract("PROVIDUS BANK\nIBAN : 0034567890\nAccount Number : 0004/1234567/002/0000/000\nAccount type: US Dollar\nPeriod from date 01/02/2024 TO DATE 29/02/2024\nNumber of Debit Transaction(s) 3 Number of Credit Transaction(s) 2\nTotal Debit Amount 3.00 Total Credit Amount 5.00\nPeriod Opening Balance 10.00 Period Closing Balance 12.00\nBalance B/F 37.49");
        assert_eq!(r.account, "0034567890");
        assert_eq!(r.aliases, ["0004/1234567/002/0000/000"]);
        assert_eq!(r.candidates, ["12.00", "37.49"]);
        assert!(r.amounts[0].is_empty());
        assert!(r.issues.iter().any(|i| i.contains("结转")));
    }
    #[test]
    fn duplicate_page_and_negative_european_amounts() {
        let first = "GT BANK\nAccount No. 000009999\nCurrency USD\nPeriod 01/Feb/2024 To29/Feb/2024\nClosing Balance: -2.496,54\nTransaction statement\nPage: 1 of 2";
        let rows = parse(
            &[first.to_string(), first.replace("1 of 2", "2 of 2")],
            "2024-02",
        );
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].amounts, ["-2496.54"]);
        assert!(rows[0].evidence.iter().any(|s| s.contains("重复页")));
        assert!(rows[0].issues.is_empty(), "{:?}", rows[0].issues);
    }
    #[test]
    fn french_account_boundaries_and_split_footer() {
        let rows = parse(&[
            "EXTRAITDECOMPTE\nDevise du compte: FRANC GUINEEN\nGN999    001    0011223344    11\nDate Debit Credit Solde".into(),
            "EXTRAITDECOMPTE\nGN999    001    0011223344    11\nSolde au29/02/2024    2 040 000".into(),
            "VISTA GUI\nAccount : 00554433\nCurrency USD\nDate Debit Credit Solde\n29FEB24 D 0.15 -103.00".into(),
            "Balance at Period E    -103.00\nnd".into(),
        ],"2024-02");
        assert_eq!(rows.len(), 2);
        assert_eq!((rows[0].page, rows[0].end_page), (1, 2));
        assert_eq!(rows[0].amounts, ["2040000"]);
        assert_eq!(rows[1].amounts, ["-103.00"]);
        assert!(rows[1].date.is_empty());
    }

    #[test]
    fn mismatched_month_with_explicit_closing_is_not_applied() {
        let r = extract("STANBIC\nAccount No: 00112233\nCurrency USD\nPeriod 01/03/24 to 31/03/24\nClosing balance 20.00");
        assert!(r.date.is_empty());
        assert!(r.amounts[0].is_empty());
        assert!(!r.issues.is_empty());
    }
}
