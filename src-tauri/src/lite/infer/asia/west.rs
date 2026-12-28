//! Bank layouts that identify their own issuer and account. The routing keys
//! below are statement headings, never directory, file or company names.
use super::super::*;
use rust_decimal::Decimal;

mod activity;
mod summary;
#[cfg(test)]
mod tests;

pub(super) fn parse(pages: &[String], month: &str) -> Option<Vec<Row>> {
    let first = pages.first()?;
    let mut head = crate::norm(
        &first
            .lines()
            .take(35)
            .flat_map(str::chars)
            .take(12000)
            .collect::<String>(),
    );
    head.retain(char::is_alphanumeric);
    let has = |s: &str| head.contains(s);
    // Corporate cash books, CBS snapshots and ERP reconciliation reports
    // contain genuine bank numbers, but none is a bank-issued statement.
    if (has("BANKREPORTRECONCILED") && has("DATEFROM"))
        || (has("余额日期") && has("历史余额") && has("直联银行"))
        || has("现金收支管理表")
        || (has("银行已收企业未收") && has("企业已付银行未付"))
    {
        return Some(Vec::new());
    }
    let mut row = if (has("中国银行东京分行") || has("TOKYOBRANCH") && has("BANKOFCHINA"))
        && has("账户明细单")
    {
        summary::boc(pages, true)
    } else if (has("PENYATAAKAUNSEMASA") || has("活期存款明细单"))
        && (has("BANKOFCHINA") || has("中国银行"))
        && (has("MALAYSIA") || has("马来西亚"))
    {
        summary::boc(pages, false)
    } else if has("IGTB") && has("MALAYSIA") && has("BANKOFCHINAOVERSEAS") && has("ACCOUNTACTIVITY")
    {
        summary::igtb(pages)
    } else if has("DAILYSTATEMENTOFACCOUNT") && (has("OCBCMY") || has("OCBCBANKMALAYSIA")) {
        summary::ocbc(pages)
    } else if has("三菱") && (has("ＵＦＪ銀行") || has("UFJ銀行")) && has("照会口座") {
        summary::mufg(pages)
    } else if has("SINGLEACCOUNTSTATEMENTSSUMMARY")
        && has("OPENCLOSECURRENT")
        && has("REGISTEREDACCOUNTNAME")
        && (has("MIZUHO")
            || rx!(r"(?im)^ *Single *Account *Statements *Summary *\(\d{6}\) *$").is_match(first))
    {
        summary::mizuho(pages)
    } else if has("ACCOUNTACTIVITIES")
        && has("ACCOUNTBRANCH")
        && has("LEDGERBALANCE")
        && rx!(r"(?im)^(?:(?:Current|Savings?)[ _]Account|Account +Branch) +UOBM?\b")
            .is_match(first)
    {
        activity::uob(pages)
    } else if has("TRANSACTIONHISTORYINQUIRY")
        && first.to_ascii_lowercase().contains("reflex.rhbgroup.com/")
    {
        activity::rhb(pages)
    } else if has("ACCOUNTSTATEMENT")
        && has("WITHDRAWALSDEPOSITSBALANCE")
        && first.contains("Singapore Deposit Insurance Corporation")
        && first.contains("Hongkong and Shanghai Banking Corporation")
    {
        activity::hsbc(pages, month)
    } else {
        return None;
    };
    // Keep the original issuer label available to the reviewer. For a
    // picture-only issuer this will be the report title and the row will
    // separately flag that it needs visual confirmation.
    let anchor = match row.bank.as_str() {
        "HSBC" => rx!(r"(?i)Hongkong and Shanghai Banking Corporation"),
        "UOB" => rx!(r"\bUOBM? (?:Kuala Lumpur )?Main\b"),
        "OCBC" => rx!(r"(?i)OCBC *BANK|OCBCMY"),
        "Mizuho Bank" => rx!(r"(?i)MIZUHO|Single *Account *Statements *Summary"),
        "RHB" => rx!(r"(?i)reflex\.rhbgroup\.com"),
        "三菱UFJ银行" => rx!(r"三菱(?:UFJ|ＵＦＪ)銀行"),
        _ => rx!(r"(?i)Bank *of *China|中国银行"),
    };
    if let Some(line) = first.lines().find(|s| anchor.is_match(s)) {
        if row.bank == "RHB" {
            // A printed URL can carry query parameters. Retain only the issuer host.
            if let Some(host) = anchor.find(line) {
                note(&mut row, 1, host.as_str())
            }
        } else {
            note(&mut row, 1, line);
        }
    }
    Some(vec![row])
}

fn row(pages: &[String], issuer: &str, name: &str, language: &str, basis: &str) -> Row {
    let mut r = Row {
        page: 1,
        end_page: pages.len(),
        bank: issuer.into(),
        language: language.into(),
        format: format!("lite4:{issuer}:{name}"),
        format_name: format!("{issuer} · {name}"),
        ..Default::default()
    };
    r.proof.route = format!("银行专用规则 · {issuer} · {name}");
    r.proof.balance_basis = basis.into();
    r
}

fn note(r: &mut Row, page: usize, raw: &str) {
    if r.evidence.len() < 18 {
        add(
            &mut r.evidence,
            format!(
                "第 {page} 页 · {}",
                raw.split_whitespace()
                    .collect::<Vec<_>>()
                    .join(" ")
                    .chars()
                    .take(220)
                    .collect::<String>()
            ),
        );
    }
}

fn plain(pages: &[String]) -> Vec<String> {
    pages
        .iter()
        .map(|p| {
            p.lines()
                .map(|l| l.split_whitespace().collect::<Vec<_>>().join(" "))
                .collect::<Vec<_>>()
                .join("\n")
        })
        .collect()
}

// When summaries repeat on continuation pages, repeated facts are harmless;
// two distinct values for a single label must never be spliced together.
fn fact(r: &mut Row, pages: &[String], re: &Regex, index: usize) -> String {
    fact_by(r, pages, re, index, |v| v.to_owned())
}

fn holder(r: &mut Row, pages: &[String], re: &Regex, index: usize) -> String {
    // OCR can omit spaces and the closing full stop on a continuation.
    // Keep the printed form, and never relax account or amount comparison.
    fact_by(r, pages, re, index, |v| {
        crate::norm(v.trim_end_matches('.'))
    })
}

fn fact_by(
    r: &mut Row,
    pages: &[String],
    re: &Regex,
    index: usize,
    key: impl Fn(&str) -> String,
) -> String {
    let mut value = String::new();
    for (i, p) in pages.iter().enumerate() {
        for cap in re.captures_iter(p) {
            let Some(field) = cap.get(index) else {
                continue;
            };
            let v = field.as_str().trim();
            if value != v && key(&value) != key(v) {
                note(r, i + 1, &cap[0]);
                if !value.is_empty() {
                    add(
                        &mut r.issues,
                        "单据内同一字段存在不同值，请检查账号、币种和页码范围",
                    );
                    return String::new();
                }
                value = v.into();
            }
        }
    }
    value
}

fn day(s: &str) -> Option<NaiveDate> {
    [
        "%Y%m%d", "%d/%m/%Y", "%d-%m-%Y", "%d %b %Y", "%d-%b-%Y", "%d%b%Y", "%Y.%m.%d",
    ]
    .into_iter()
    .find_map(|f| NaiveDate::parse_from_str(s, f).ok())
}

fn period(r: &mut Row, start: &str, end: &str) {
    if let (Some(a), Some(b)) = (day(start), day(end)) {
        if a <= b {
            r.date = b.to_string();
            if a.day() != 1
                || a.month() != b.month()
                || a.year() != b.year()
                || b.succ_opt().is_none_or(|d| d.day() != 1)
            {
                add(&mut r.issues, "查询日期未覆盖完整的单个自然月，请核实账期");
            }
            return;
        }
    }
    add(&mut r.issues, "账期起止日期缺失或顺序异常，请核实");
}

fn money(raw: &str) -> Option<Decimal> {
    let raw = raw.trim();
    if raw.starts_with('-') && raw.ends_with("DR") {
        return None;
    }
    if !rx!(r"^-?(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)(?:\.[0-9]{2})?(?:DR)?$").is_match(raw) {
        return None;
    }
    let n = Decimal::from_str_exact(&raw.trim_end_matches("DR").replace(',', "")).ok()?;
    Some(if raw.ends_with("DR") { -n.abs() } else { n })
}

fn amount(x: Option<Decimal>) -> String {
    x.map(|v| v.to_string()).unwrap_or_default()
}

fn close(r: &mut Row, n: Option<Decimal>) {
    r.balance = amount(n);
    r.proof.closing.clone_from(&r.balance);
    add(&mut r.candidates, r.balance.clone());
}

fn totals(
    r: &mut Row,
    start: Option<Decimal>,
    credit: Option<Decimal>,
    debit: Option<Decimal>,
    end: Option<Decimal>,
) {
    r.opening = amount(start);
    close(r, end);
    r.proof.totals(start, credit, debit, end);
    if !r.proof.computed.is_empty() && money(&r.proof.computed) != end {
        r.balance.clear();
        add(&mut r.issues, "期初余额加收入减支出与期末余额不符");
    } else if r.proof.computed.is_empty() {
        add(&mut r.issues, r.proof.verification.clone());
    }
}

fn num(r: &mut Row, pages: &[String], re: &Regex) -> Option<Decimal> {
    money(&fact(r, pages, re, 1))
}
