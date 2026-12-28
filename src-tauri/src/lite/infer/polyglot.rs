//! Locale-aware statement summaries. Only explicit headings participate in
//! extraction. Detection and text normalization cannot independently grant
//! authority to use a balance or infer an issuer.
use super::{add, Row};
use lexicon::{fold, Language};
use regex::Regex;
use rust_decimal::Decimal;
use std::collections::{BTreeMap, BTreeSet};

mod lexicon;
mod scalar;
#[cfg(test)]
pub(in crate::lite) mod tests;

#[derive(Clone, Copy, Debug, Eq, Ord, PartialEq, PartialOrd)]
enum Field {
    Title,
    Bank,
    Company,
    Account,
    Iban,
    Currency,
    Period,
    End,
    Open,
    Close,
    Credit,
    Debit,
}
use Field::*;

pub(crate) fn detect(text: &str) -> &'static str {
    lexicon::choose(text).map_or("", |l| l.code)
}

/// A script or institution name alone is insufficient to call arbitrary text a statement.
pub(crate) fn likely(text: &str) -> bool {
    let head = fold(&text.chars().take(12_000).collect::<String>());
    lexicon::LANGS.iter().any(|l| {
        let mut account = false;
        let mut balance = false;
        for (key, role) in &l.labels {
            if !matches!(role, Title | Account | Open | Close)
                || !lexicon::present(&head, key, l.code)
            {
                continue;
            }
            match role {
                Title => return true,
                Account => account = true,
                Open | Close => balance = true,
                _ => {}
            }
        }
        account && balance
    })
}

impl Field {
    fn description(self) -> &'static str {
        match self {
            Title => "对账单",
            Bank => "开户行",
            Company => "开户单位",
            Account => "账号",
            Iban => "IBAN",
            Currency => "币种",
            Period => "账期",
            End => "截止日",
            Open => "期初余额",
            Close => "期末余额",
            Credit => "收入合计",
            Debit => "支出合计",
        }
    }
}

/// Recognize the label before converting spreadsheet cells to strings. Some
/// callers have already collapsed whitespace and full-width punctuation.
pub(crate) fn account_label(s: &str) -> bool {
    static NAMES: std::sync::LazyLock<BTreeSet<String>> = std::sync::LazyLock::new(|| {
        lexicon::LANGS
            .iter()
            .take(6)
            .flat_map(|l| l.labels.iter())
            .filter(|(_, field)| *field == Account)
            .map(|(label, _)| label.replace(' ', ""))
            .chain(
                ["iban", "numeroiban", "номерiban", "رقمالايبان"]
                    .into_iter()
                    .map(str::to_owned),
            )
            .collect()
    });
    let key = fold(s).trim_end_matches([':', '=', '#']).replace(' ', "");
    NAMES.contains(&key)
}

fn role(lang: &Language, key: &str) -> Option<Field> {
    let s = fold(key.trim().trim_end_matches([':', '=', '#']).trim());
    match s.as_str() {
        "iban" | "numero iban" | "номер iban" | "رقم الايبان" => return Some(Iban),
        "bank" => return Some(Bank),
        _ => {}
    }
    lang.labels
        .iter()
        .chain(&lexicon::LANGS[6].labels)
        .find_map(|(l, k)| (*l == s).then_some(*k))
}

// Delimiters must separate a complete label and its value. Reject arbitrary
// keyword hits in descriptions, payment references and transaction narratives.
fn pair<'a>(lang: &Language, s: &'a str) -> Option<(Field, &'a str)> {
    let s = s.trim();
    if let Some((k, v)) = s.split_once([':', '=']) {
        let key = role(lang, k).or_else(|| {
            let (left, right) = k.split_once('/')?;
            let a = role(lang, left)?;
            (role(lang, right) == Some(a)).then_some(a)
        });
        if let Some(key) = key {
            return Some((key, v.trim()));
        }
        if lang.code == "ar" {
            if let Some(key) = role(lang, v) {
                return Some((key, k.trim()));
            }
        }
    }
    if let Some(key) = role(lang, s) {
        return Some((key, ""));
    }
    // Arabic and Thai OCR can join a heading directly to its first numeral.
    if matches!(lang.code, "ar" | "th") {
        if let Some(i) = s.find(|c: char| c.is_ascii_digit() || c == '-') {
            if let Some(key) = role(lang, &s[..i]) {
                if !matches!(key, Bank | Company) {
                    return Some((key, &s[i..]));
                }
            }
        }
    }
    // No colon: extract only complete, anchored titles. Values retain
    // their original diacritics, so normalized indices cannot slice them.
    for (i, _) in s
        .match_indices(char::is_whitespace)
        .take(7)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
    {
        if i > 120 {
            continue;
        }
        if let Some(key) = role(lang, &s[..i]) {
            if matches!(key, Bank | Company) && !s[i..].starts_with("    ") {
                return None;
            }
            let v = s[i..].trim();
            if !v.is_empty() {
                return Some((key, v));
            }
        }
    }
    None
}

#[derive(Clone, Default)]
struct Summary {
    fields: BTreeMap<Field, Vec<String>>,
    page: usize,
    end: usize,
    title: bool,
    evidence: Vec<String>,
}
impl Summary {
    fn put(&mut self, f: Field, v: &str, page: usize, source: &str) {
        if f == Title {
            self.title = true;
            return;
        }
        let v = v.trim().trim_start_matches([':', '=']).trim();
        if v.is_empty() {
            return;
        }
        if self.evidence.len() < 22 {
            let detail = if source.ends_with(v) {
                source.to_owned()
            } else {
                format!("{source} {v}")
            };
            add(
                &mut self.evidence,
                format!(
                    "第 {page} 页 · {} · {}",
                    f.description(),
                    detail.chars().take(190).collect::<String>()
                ),
            )
        }
        add(self.fields.entry(f).or_default(), v);
    }
    fn get(&self, k: Field) -> &[String] {
        self.fields.get(&k).map_or(&[], |v| v.as_slice())
    }

    fn one(
        &self,
        k: Field,
        label: &str,
        r: &mut Row,
        parse: impl Fn(&str) -> Option<String>,
    ) -> String {
        let mut values = BTreeSet::new();
        for value in self.get(k) {
            let Some(x) = parse(value) else {
                add(&mut r.issues, format!("{label}格式不明确，请核对原件"));
                return String::new();
            };
            values.insert(x);
        }
        if values.len() > 1 {
            add(&mut r.issues, format!("原件列出多个{label}，请核实归属"));
            return String::new();
        }
        values.pop_first().unwrap_or_default()
    }

    fn amount(&self, k: Field, r: &mut Row) -> Option<Decimal> {
        let mut amounts = BTreeSet::new();
        let mut broken = false;
        for v in self.get(k) {
            let Some((n, cc)) = scalar::money(v, &r.currency) else {
                broken = true;
                continue;
            };
            if let Some(c) = cc {
                if r.currency.is_empty() {
                    r.currency = c
                } else if r.currency != c {
                    add(&mut r.issues, "账单金额币种不一致，请逐户核实");
                    broken = true;
                }
            }
            amounts.insert(n);
        }
        if k == Close {
            for n in amounts.iter().take(8) {
                add(&mut r.candidates, n.to_string());
            }
        }
        if broken || amounts.len() > 1 {
            let label = match k {
                Close => "期末余额",
                Open => "期初余额",
                Credit => "收入合计",
                _ => "支出合计",
            };
            add(
                &mut r.issues,
                format!("{label}标注含糊或存在冲突，请核实金额和单位"),
            );
            return None;
        }
        amounts.pop_first()
    }

    fn row(self, lang: &Language, excel: bool) -> Row {
        let kind = if excel { "xlsx" } else { "pdf" };
        let layout = self
            .fields
            .keys()
            .map(|k| format!("{k:?}"))
            .collect::<Vec<_>>()
            .join("-");
        let mut r = Row {
            language: lang.code.into(),
            page: self.page,
            end_page: self.end,
            format: format!("lite3:{kind}:{}:{layout}", lang.code),
            format_name: format!("{} · 账户摘要", lang.name),
            ..Default::default()
        };
        let name = |v: &str| {
            (v.len() <= 300 && v.chars().any(char::is_alphabetic) && !v.contains([':', '=', '\t']))
                .then(|| v.to_owned())
        };
        r.company = self.one(Company, "开户单位", &mut r, name);
        r.bank = self.one(Bank, "开户行", &mut r, name);
        r.account = self.one(Account, "账号", &mut r, scalar::account);
        let ib = self.one(Iban, "IBAN 账号", &mut r, scalar::iban);
        if !ib.is_empty() {
            if r.account.is_empty() && self.get(Account).is_empty() {
                r.account = ib;
                add(&mut r.issues, "原件仅提供 IBAN，请确认导出账号");
            } else if !r.account.is_empty() && r.account != ib {
                add(&mut r.identifiers, ib)
            }
        }
        r.raw_bank.clone_from(&r.bank);
        r.raw_account.clone_from(&r.account);
        r.currency = self.one(Currency, "币种", &mut r, scalar::currency);
        let mut cutoffs = BTreeSet::new();
        for key in [End, Period] {
            for v in self.get(key) {
                match scalar::dates(v, lang.code) {
                    Some(ds) if ds.len() == if key == Period { 2 } else { 1 } => {
                        cutoffs.insert(ds[ds.len() - 1]);
                    }
                    _ => add(&mut r.issues, "日期或账期格式不明确，请核实实际截止日"),
                }
            }
        }
        if cutoffs.len() == 1 {
            r.date = cutoffs.first().unwrap().to_string()
        } else if cutoffs.len() > 1 {
            add(&mut r.issues, "多个截止日期不一致，请逐期核实")
        }
        let close = self.amount(Close, &mut r);
        let start = self.amount(Open, &mut r);
        let income = self.amount(Credit, &mut r);
        let debit = self.amount(Debit, &mut r);
        if let Some(n) = start {
            r.opening = n.to_string()
        }
        if let Some(n) = close {
            r.balance = n.to_string()
        }
        if r.currency.is_empty() {
            add(&mut r.issues, "币种缺失，请确认原件币种")
        }
        if !self.title {
            add(&mut r.issues, "未找到明确的对账单标题，请核实资料类型")
        }
        if (!self.get(Account).is_empty() && r.account.is_empty())
            || self.get(Iban).len() > 1
            || (self.get(Currency).len() > 1 && r.issues.iter().any(|s| s.contains("币种")))
        {
            r.balance.clear();
        }
        r.evidence = self.evidence;
        r.proof.totals(start, income, debit.map(|d| d.abs()), close);
        match (start, income, debit, close) {
            (Some(o), Some(cr), Some(dr), Some(n)) => {
                if cr.is_sign_negative()
                    || o.checked_add(cr).and_then(|x| x.checked_sub(dr.abs())) != Some(n)
                {
                    r.balance.clear();
                    add(
                        &mut r.issues,
                        "期初余额加收入减支出与期末不符，请核对金额及借贷方向",
                    );
                } else {
                    add(
                        &mut r.evidence,
                        format!("收支已复算 · {o} + {cr} − {} = {n}", dr.abs()),
                    )
                }
            }
            _ if close.is_some() => add(&mut r.issues, "收支或期初不完整，请核实期末余额"),
            _ => {}
        }
        r
    }
}

fn layout(lang: &Language, cols: &[&str]) -> Option<Vec<Option<Field>>> {
    if cols.len() < 3 {
        return None;
    }
    let roles: Vec<_> = cols.iter().map(|k| role(lang, k)).collect();
    let has = |k| roles.contains(&Some(k));
    if !has(Close) || !(has(Account) || has(Iban)) || !(has(End) || has(Period)) {
        return None;
    }
    Some(roles)
}

pub(super) fn parse(pages: &[String], excel: bool) -> Option<Vec<Row>> {
    // Retain legacy routes. Language detection alone is never a statement.
    let head = pages
        .iter()
        .flat_map(|s| s.chars().chain(std::iter::once('\n')))
        .take(12_000)
        .collect::<String>();
    let lang = lexicon::choose(&head)?;
    if !matches!(lang.code, "pt" | "pl" | "ru" | "ar" | "th" | "vi") {
        return None;
    }
    let mut summary = Summary {
        page: 1,
        end: pages.len(),
        ..Default::default()
    };
    let mut results = vec![];
    let mut table = None::<Vec<Option<Field>>>;
    for (idx, page) in pages.iter().enumerate() {
        let mut transactions = false;
        for line in page.lines().map(str::trim_end).filter(|l| !l.is_empty()) {
            if line.len() > 4096 {
                continue;
            }
            let clean: String = line
                .chars()
                .filter(|c| lexicon::visible(*c))
                .map(lexicon::digit)
                .collect();
            let line = clean.as_str();
            let cols: Vec<_> = if excel {
                line.split('\t').map(str::trim).collect()
            } else {
                line.split("    ")
                    .map(str::trim)
                    .filter(|s| !s.is_empty())
                    .collect()
            };
            if let Some(head) = layout(lang, &cols) {
                table = Some(head);
                continue;
            }
            if let Some(header) = &table {
                if cols.iter().any(|s| !s.is_empty()) {
                    // The title and column definitions may come from an OCR
                    // page before this row. Include it in the PDF review gate.
                    let mut data = Summary {
                        title: summary.title,
                        page: if excel { idx + 1 } else { 1 },
                        end: idx + 1,
                        ..Default::default()
                    };
                    for (f, v) in header.iter().zip(&cols) {
                        if let Some(field) = f {
                            data.put(*field, v, idx + 1, "")
                        }
                    }
                    if data.fields.contains_key(&Close) || data.fields.contains_key(&Account) {
                        // Never inherit account, cutoff or amount evidence from
                        // a standalone summary above a multi-account table.
                        let mut conflicts = Vec::new();
                        for field in [Bank, Company, Currency] {
                            let inherited = summary.get(field);
                            if inherited.is_empty() {
                                continue;
                            }
                            if header.contains(&Some(field)) {
                                let key = |s: &str| {
                                    if field == Currency {
                                        scalar::currency(s).unwrap_or_else(|| s.to_uppercase())
                                    } else {
                                        s.split_whitespace()
                                            .collect::<Vec<_>>()
                                            .join(" ")
                                            .to_uppercase()
                                    }
                                };
                                let own = data.get(field);
                                if own.is_empty()
                                    || inherited
                                        .iter()
                                        .any(|v| own.iter().any(|x| key(x) != key(v)))
                                {
                                    add(
                                        &mut conflicts,
                                        format!(
                                            "汇总表{}与文档抬头不符或缺失，请逐户核实",
                                            field.description()
                                        ),
                                    );
                                }
                            } else {
                                data.fields.insert(field, inherited.to_vec());
                            }
                            for v in inherited.iter().take(2) {
                                add(
                                    &mut data.evidence,
                                    format!(
                                        "文档抬头 · {} · {}",
                                        field.description(),
                                        v.chars().take(190).collect::<String>()
                                    ),
                                );
                            }
                        }
                        let mut row = data.row(lang, excel);
                        row.issues.extend(conflicts);
                        if cols.len() != header.len() {
                            add(&mut row.issues, "摘要列数不一致，请核对账号及数据列")
                        }
                        results.push(row)
                    }
                }
                continue;
            }
            let mut col = 0;
            while col < cols.len() {
                let c = cols[col];
                col += 1;
                if c.is_empty() {
                    continue;
                }
                if col == 1
                    && c.starts_with(|c: char| c.is_ascii_digit())
                    && rx!(r"^[0-9]{1,4}[./-][0-9]{1,2}[./-]").is_match(c)
                {
                    transactions = true;
                }
                if let Some((role, mut v)) = pair(lang, c) {
                    if transactions
                        && (col > 1
                            || matches!(role, Title | Bank | Company | Account | Iban | Currency))
                    {
                        continue;
                    }
                    if v.is_empty() && role != Title && col < cols.len() {
                        let next = cols[col];
                        if !next.is_empty() && pair(lang, next).is_none() {
                            v = next;
                            col += 1
                        }
                    }
                    summary.put(role, v, idx + 1, c)
                }
            }
        }
    }
    if !results.is_empty() {
        return Some(results);
    }
    let identity = summary.fields.contains_key(&Account) || summary.fields.contains_key(&Iban);
    if !summary.title && (!identity || !summary.fields.contains_key(&Close)) {
        return None;
    }
    if summary.fields.is_empty() {
        return Some(vec![Row {
            language: lang.code.into(),
            page: 1,
            end_page: pages.len(),
            format_name: format!("{} · 账户摘要", lang.name),
            issues: vec!["仅识别到账单标题，请核实原件字段".into()],
            ..Default::default()
        }]);
    }
    Some(vec![summary.row(lang, excel)])
}
