//! Read statement-local facts. Only the identity pass can see account memory.
use super::{Account, Row, Rule};
use crate::{
    bank,
    engine::{Pages, Res},
    Doc, Record,
};
use chrono::{Datelike, NaiveDate};
use regex::Regex;
use std::collections::BTreeSet;

macro_rules! rx {
    ($s:literal) => {{
        static RE: std::sync::LazyLock<Regex> =
            std::sync::LazyLock::new(|| Regex::new($s).unwrap());
        &*RE
    }};
}
mod asia;
mod europe;
mod identity;
mod international;
pub(super) mod polyglot;
mod reading;
pub(crate) mod regional;
#[cfg(test)]
mod tests;

pub(super) fn suggest(row: &mut Row, accounts: &[Account], rules: &[Rule]) {
    identity::suggest(row, accounts, rules);
}

fn add(list: &mut Vec<String>, value: impl Into<String>) {
    let value = value.into();
    if !value.is_empty() && !list.contains(&value) {
        list.push(value)
    }
}

fn other(text: &str) -> bool {
    text.lines().take(32).any(|s| {
        let line = crate::norm(s).replace("台帐", "台账").replace('戶', "户");
        line.contains("余额调节表")
            || line.contains("银行存款调节表")
            || line.contains("BANKRECONCILIATIONSTATEMENT")
            || line.starts_with("BANKRECONCILIATION")
            || line.contains("账户台账")
            || line.contains("账号台账")
            || line.contains("账号币种日期期末余额")
            || matches!(
                line.as_str(),
                "账号余额日期" | "账号日期余额" | "账号期末余额日期"
            )
            || (line.contains("账号币种日期对账状态") && line.contains("银行对账单余额"))
    })
}

fn statement_text(text: &str) -> bool {
    let body = crate::norm(text);
    // Ignore arbitrary spreadsheets and unrelated PDF text in mixed folders.
    // A document with only movements still needs a review entry.
    [
        "对账单",
        "结单",
        "余额",
        "银行流水",
        "发生日期",
        "交易日期",
        "结余",
        "STATEMENT",
        "ACCOUNTNOTRANSACTION",
        "ACCOUNTDETAILS",
        "BALANCE",
        "ACCOUNTACTIVITY",
        "SOLDE",
        "RELEVEDECOMPTE",
        "RELEVÉDECOMPTE",
        "EXTRAITDECOMPTE",
        "CURRENTAVAILABLE",
    ]
    .iter()
    .any(|label| body.contains(label))
        || (body.contains("DEBIT") && body.contains("CREDIT"))
        || (body.contains("借方") && body.contains("贷方"))
}

/// Never mix unrelated worksheets. A PDF can contain genuine continuations so
/// leave page grouping to the bank parser, retaining its original page ranges.
#[cfg(test)]
pub(super) fn extract(doc: &Doc, pages: &Pages) -> Res<Vec<Row>> {
    extract_month(doc, pages, "")
}
pub(super) fn extract_month(doc: &Doc, pages: &Pages, month: &str) -> Res<Vec<Row>> {
    if doc.kind == "form" || doc.kind == "register" {
        return Ok(vec![]);
    }
    if pages.texts.is_empty() {
        return Err("没有可读取的对账单页".into());
    }
    let excel = !pages.sheets.is_empty() || doc.path.to_ascii_lowercase().ends_with(".xlsx");
    let mut out = vec![];
    let html = crate::lite::is_html(&doc.path);
    if !excel && !html && pages.texts.iter().any(|p| other(p)) {
        return Ok(out);
    }
    let specialized = (!excel && !html)
        .then(|| asia::parse(&pages.texts, month))
        .flatten()
        .or_else(|| {
            (!excel)
                .then(|| regional::parse(&pages.texts, false, html))
                .flatten()
        })
        .or_else(|| {
            (!excel && !html)
                .then(|| europe::parse(&pages.texts))
                .flatten()
        })
        .or_else(|| {
            (!excel && !html)
                .then(|| polyglot::parse(&pages.texts, false))
                .flatten()
        });
    if let Some(records) = specialized {
        out = records;
    } else if html {
        // Never treat arbitrary saved web pages as financial evidence.
        return Ok(out);
    } else if excel {
        for (i, text) in pages.texts.iter().enumerate() {
            if text.trim().is_empty() || other(text) {
                continue;
            }
            if let Some(mut records) = asia::parse(std::slice::from_ref(text), month)
                .or_else(|| regional::parse(std::slice::from_ref(text), true, false))
                .or_else(|| polyglot::parse(std::slice::from_ref(text), true))
            {
                for r in &mut records {
                    r.page = i + 1;
                    r.end_page = i + 1;
                }
                out.extend(records);
            } else if let Some(rows) = reading::table(text, i + 1) {
                out.extend(rows);
            } else if statement_text(text) || international::likely(text) || polyglot::likely(text)
            {
                out.extend(read(&[international::translate(text)], i, true));
            }
        }
    } else if pages
        .texts
        .iter()
        .any(|p| statement_text(p) || international::likely(p) || polyglot::likely(p))
        || !pages.scanned.is_empty()
    {
        let adapted: Vec<_> = pages
            .texts
            .iter()
            .map(|p| international::translate(p))
            .collect();
        out = read(&adapted, 0, false);
    }
    let one = out.len() == 1;
    let mut languages = std::collections::HashMap::new();
    for r in &mut out {
        if r.page == 0 || r.end_page < r.page || r.end_page > pages.texts.len() {
            return Err("识别页码超出原件范围".into());
        }
        if r.raw_account.is_empty() {
            r.raw_account.clone_from(&r.account)
        }
        if r.raw_bank.is_empty() {
            r.raw_bank.clone_from(&r.bank)
        }
        let range = r.page..=r.end_page;
        let texts = &pages.texts[r.page - 1..r.end_page];
        let language = languages.entry((r.page, r.end_page)).or_insert_with(|| {
            let sample = texts
                .iter()
                .flat_map(|s| s.lines())
                .take(90)
                .map(|line| line.chars().take(260).collect::<String>())
                .collect::<Vec<_>>()
                .join("\n");
            polyglot::detect(&sample)
        });
        if r.language.is_empty() {
            r.language = (*language).to_owned();
        }
        r.ocr_profile = super::scripts::summarize_ocr(&pages.ocr_profiles, range.clone());
        if r.format.is_empty() {
            let lines: Vec<&str> = texts.iter().flat_map(|p| p.lines()).take(80).collect();
            let title = r.format_name.clone();
            identity::describe(r, &lines, &[], excel);
            if !title.is_empty() {
                r.format_name = title;
            }
        }
        if one {
            r.anchors = super::learning::capture(texts);
        }
        international::guard(r, texts);

        if pages.scanned.iter().any(|p| range.contains(p)) {
            add(
                &mut r.issues,
                "扫描件，请对照原件核实开户行、账号、余额和日期",
            )
        }
        for (p, msg) in &pages.warnings {
            if range.contains(p) {
                add(&mut r.issues, format!("第 {p} 页：{msg}"))
            }
        }
        if r.date.is_empty() {
            add(&mut r.issues, "请核实对账截止日期")
        }
        if r.balance.is_empty() {
            add(&mut r.issues, "请核实期末账面余额")
        }
        super::proof::capture(r, excel, html);
        suggest(r, &[], &[]);
    }
    Ok(out)
}

fn read(texts: &[String], offset: usize, excel: bool) -> Vec<Row> {
    let pages: Vec<_> = texts
        .iter()
        .map(|s| {
            s.lines()
                .map(reading::line)
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect();
    let period = reading::period(pages.iter().flat_map(|p| p.lines()));
    // The month is a lookup hint for bank::parse, never a fallback date.
    let month = period.month();
    let records = bank::parse(&pages, &month);
    let mut out = vec![];
    for mut record in records {
        let slice = &pages[record.page - 1..record.end_page];
        // Keep shared page headings but never pick an adjacent account's
        // amount, date, or partial identifier when one page lists many.
        let mut block = true;
        let lines: Vec<_> = slice
            .iter()
            .flat_map(|p| p.lines())
            .filter(|s| {
                if let Some(acct) = bank::account(s) {
                    block = record.account == acct || record.aliases.contains(&acct);
                }
                block
            })
            .collect();
        let local = reading::period(lines.iter().copied());
        // A document can contain separate statements ending in different months.
        if local.month() != month && local.end.is_some() {
            let text = lines.join("\n");
            if let [replacement] = bank::parse(&[text], &local.month()).as_slice() {
                if replacement.account == record.account && record.page == record.end_page {
                    let page = record.page;
                    record = replacement.clone();
                    record.page = page;
                    record.end_page = page;
                    for line in &mut record.evidence {
                        *line = line.replacen("第 1 页", &format!("第 {page} 页"), 1);
                    }
                }
            }
        }
        let mut row = convert(record, &lines, local, excel);
        reading::holder(&texts[row.page - 1..row.end_page], &mut row);
        if excel {
            let sheet = format!("工作表 {}", offset + 1);
            for line in &mut row.evidence {
                *line = line.replacen("第 1 页", &sheet, 1);
            }
        }
        row.page += offset;
        row.end_page += offset;
        out.push(row);
    }
    out
}

// The shared parser chooses a layout by field labels as well as names. A
// generic heading alone is useful for parsing, not proof of an issuer.
fn layout_without_name(bank: &str, lines: &[&str]) -> bool {
    let keys: &[&str] = match bank {
        "ECOBANK" => &["ECOBANK"],
        "STANBIC" => &["STANBIC"],
        "BCI" => &["BCI"],
        "ZENITH" => &["ZENITH"],
        "GT BANK" => &["GTBANK", "GUARANTYTRUST"],
        "SOCIETE GENERALE" => &["SOCIETEGENERALE", "SGCONNECT"],
        "ACCESS" => &["ACCESSBANK"],
        "VISTA" => &["VISTA", "VISTGUI"],
        _ => return false,
    };
    !lines.iter().any(|line| {
        let text = crate::norm(line).replace('É', "E");
        keys.iter().any(|key| text.contains(key))
    })
}

fn convert(r: Record, lines: &[&str], period: reading::Period, excel: bool) -> Row {
    let mut row = Row {
        page: r.page,
        end_page: r.end_page,
        bank: r.bank,
        currency: r.currency,
        raw_account: r.account.clone(),
        account: r.account,
        date: r.date,
        balance: r.amounts.first().cloned().unwrap_or_default(),
        candidates: r.candidates,
        evidence: r.evidence,
        issues: r.issues,
        ..Row::default()
    };
    let mut layout_only = layout_without_name(&row.bank, lines);
    for line in lines.iter().take(20) {
        if let Some(c) = rx!(r"^(?:开户银行|银行名称|开户行(?:名称)?|BANK NAME|FINANCIAL INSTITUTION|BANQUE)(?: *: *| +)([\p{L}0-9 .,&'()（）-]{2,100})$").captures(line) {
            let label = c[1].trim();
            if layout_only || row.bank.is_empty() || rx!(r"^GN\d{3}$").is_match(&row.bank) {
                row.bank = label.into();
                layout_only = false;
            } else if super::bank_id(label) != super::bank_id(&row.bank)
                && !crate::norm(label).starts_with(&crate::norm(&row.bank)) {
                add(&mut row.issues, "开户行名称与银行标识不一致，请对照原件确认");
            }
            add(&mut row.evidence, format!("开户行原文 · {line}"));
        }
    }
    if row.currency.is_empty()
        && !row
            .issues
            .iter()
            .any(|s| s.contains("不同币种") || s.contains("多个币种"))
    {
        let known: BTreeSet<_> = lines
            .iter()
            .filter(|s| s.contains("BALANCE") || s.contains("余额") || s.contains("币种"))
            .filter_map(|s| bank::currency(s))
            .collect();
        if known.len() == 1 {
            row.currency = known.first().unwrap().to_string();
        }
    }
    // Project settings govern bank completeness after account matching.
    // Keep evidence conflicts, but omit full-edition policy requirements.
    row.issues.retain(|msg| {
        !matches!(
            msg.as_str(),
            "未找到明确的币种，请确认"
                | "未验证的银行版式，请对照原件确认"
                | "未找到明确的账号，请补录"
                | "账期未明确覆盖目标月末，请确认截止日期"
                | "期末余额待确认"
        )
    });
    if !r.layout.is_empty() {
        row.proof.route = format!("银行规则 · {}", r.layout);
    }
    let intraday = r.layout == bank::INTRADAY
        || lines.iter().any(|s| {
            s.contains("INTRA DAY ACCOUNT SUMMARY REPORT") || s.contains("CURRENT AVAILABLE")
        });
    let opening = r.layout == bank::ECOBANK_OPENING;
    if intraday || opening {
        row.proof.balance_basis = if intraday {
            "日间可用额，仅供参考"
        } else {
            "期初报告，没有可采用的期末余额"
        }
        .into();
        row.date.clear();
        row.balance.clear();
        if intraday {
            for line in lines {
                if let Some((_, s)) = line.split_once("CURRENT AVAILABLE") {
                    if let Some(v) = bank::first_money(s) {
                        add(&mut row.candidates, v.to_string())
                    }
                }
            }
            add(
                &mut row.issues,
                "日间可用余额仅供参考，请核实账面余额及截止日期",
            );
        }
    } else {
        reading::complete(&mut row, lines, period);
    }
    identity::describe(&mut row, lines, &r.aliases, excel);
    if layout_only {
        // Keep the original format fingerprint so confirmed 0.1.0 rules
        // still work. Expose no guessed bank in the account or export fields.
        row.format_name = row.format_name.replacen(&row.bank, "未标银行", 1);
        row.raw_bank.clear();
        row.bank.clear();
    }
    row
}
