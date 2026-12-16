//! Balance reconciliation forms. Input order is reading order within each page/sheet.
//! Column labels, rather than the number of amounts in a row, determine the side.
use crate::Record;
use chrono::NaiveDate;
use regex::Regex;
use rust_decimal::Decimal;
use std::sync::LazyLock;

macro_rules! re {
    ($pat:literal) => {{
        static RE: LazyLock<Regex> = LazyLock::new(|| Regex::new($pat).expect("form regex"));
        &*RE
    }};
}

const BOOK: usize = 0;
const BANK: usize = 1;
const BOOK_ADJ: usize = 2;
const BANK_ADJ: usize = 3;

mod adjustments;

fn normalize(s: &str) -> String {
    s.chars()
        .map(|c| match c {
            '！'..='～' => char::from_u32(c as u32 - 0xfee0).unwrap(),
            '−' | '–' | '—' | '﹣' | '‑' => '-',
            '。' => '.',
            '帐' => '账',
            '\u{00a0}' | '\u{202f}' | '\u{3000}' => ' ',
            c => c,
        })
        .filter(|c| !matches!(c, '\u{200b}' | '\u{feff}' | '\u{00ad}'))
        .collect()
}

fn compact(s: &str) -> String {
    s.chars().filter(|c| !c.is_whitespace()).collect()
}

/// Never turn two numeric cells into a single amount if the middle label is missing.
fn compact_row(s: &str) -> String {
    let mut result = String::with_capacity(s.len());
    let mut previous_digit = false;
    let mut gap = 0;
    for c in s.chars() {
        if c.is_whitespace() {
            gap += if c == '\t' { 2 } else { 1 };
        } else {
            if previous_digit && gap >= 2 && c.is_ascii_digit() {
                result.push('|');
            }
            previous_digit = c.is_ascii_digit();
            gap = 0;
            result.push(c);
        }
    }
    result
}

fn date(s: &str) -> Option<String> {
    let c =
        re!(r"(20[0-9]{2})[./年-]([0-9]{1,2})[./月-]([0-9]{1,2})(?:日|[^0-9]|$)").captures(s)?;
    let d = NaiveDate::from_ymd_opt(c[1].parse().ok()?, c[2].parse().ok()?, c[3].parse().ok()?)?;
    Some(d.to_string())
}

fn currency(s: &str) -> Option<String> {
    let c = re!(r"(?:币种|货币|单位)[:;]?(几内亚法郎|几内亚郎|几郎|奈拉|尼拉|塞地|塞迪|美元|美金|人民币|欧元|西非法郎|西非金融共同体法郎|[A-Za-z]{3})(?:[^A-Za-z]|$)").captures(s)?;
    Some(match &c[1] {
        "美元" | "美金" => "USD".into(),
        "奈拉" | "尼拉" => "NGN".into(),
        "塞地" | "塞迪" => "GHS".into(),
        "几郎" | "几内亚郎" | "几内亚法郎" => "GNF".into(),
        "西非法郎" | "西非金融共同体法郎" => "XOF".into(),
        "人民币" => "CNY".into(),
        "欧元" => "EUR".into(),
        code => code.to_ascii_uppercase(),
    })
}

fn issue(r: &mut Record, message: &str) {
    if !r.issues.iter().any(|i| i == message) {
        r.issues.push(message.to_owned());
    }
}

fn identify(r: &mut Record, header: &str) {
    let text = compact(header);
    r.currency = currency(&text).unwrap_or_default();
    r.date = date(&text).unwrap_or_default();
    if let Some((_, rest)) = text.split_once("开户银行") {
        let name = rest.trim_start_matches([':', ';']);
        if let Some(v) = re!(r"^([^:;()]{1,48}?)(?:币种|账号|货币|单位|项目|$)").captures(name)
        {
            r.bank = v[1].to_string();
        }
    }
    // Only scan the header. Comments, signatories and reconciliation items may
    // contain other accounts (including a second currency's transit account).
    if let Some(c) =
        re!(r"(?:银行)?(?:账号|账户号|帐号|账户号码)[:;]?([0-9]{5,40})(?:[^0-9A-Za-z./-]|$)")
            .captures(&text)
    {
        r.account = c[1].to_string();
    }
    if let Some(c) = re!(
        r"(?:银行)?账户(?:名称|名)?[:;]?([^:;()]{1,48}?)[(-]([0-9]{5,40})(?:[)]|单位|币种|项目|$)"
    )
    .captures(&text)
    {
        r.bank = c[1].to_string();
        if r.account.is_empty() {
            r.account = c[2].to_string();
        } else if r.account != c[2] {
            r.aliases.push(c[2].to_string());
            issue(r, "表头存在不同账号，请选择本地收付款账号");
        }
    } else if let Some(c) =
        re!(r"银行账户名称[:;]?([\p{Han}A-Za-z]{2,48})([0-9]{8,40})(?:单位|币种|项目|$)")
            .captures(&text)
    {
        // Some scanned headers concatenate the branch name and local account.
        r.bank = c[1].to_string();
        if r.account.is_empty() {
            r.account = c[2].to_string();
        } else if r.account != c[2] {
            r.aliases.push(c[2].to_string());
        }
        issue(r, "银行名称与数字相连，请确认账号");
    }
}

/// Reject malformed grouping instead of silently dropping a separator or OCR character.
fn amount(raw: &str) -> Option<String> {
    let mut s = raw.trim_matches([':', ';', '|', '¥', '$']);
    if s == "-" {
        return Some("-".into());
    }
    let neg = s.starts_with('-') || (s.starts_with('(') && s.ends_with(')'));
    s = if s.starts_with('(') && s.ends_with(')') {
        &s[1..s.len() - 1]
    } else {
        s.strip_prefix(['-', '+']).unwrap_or(s)
    };
    let digits = if re!(r"^(?:[0-9]+|[0-9]{1,3}(?:,[0-9]{3})+)(?:\.[0-9]+)?$").is_match(s) {
        s.replace(',', "")
    } else if re!(r"^(?:[0-9]+|[0-9]{1,3}(?:\.[0-9]{3})+),[0-9]{1,2}$").is_match(s) {
        s.replace('.', "").replace(',', ".")
    } else {
        return None;
    };
    let value = Decimal::from_str_exact(&digits).ok()?;
    Some(if neg { -value } else { value }.to_string())
}

/// E.g. an OCR comma/period substitution in 12,345.678.00. Allow a *candidate*
/// only with complete three-digit groups and two explicit fractional digits.
/// This never copies a value from the other column or silently auto-approves it.
fn mixed_group_candidate(raw: &str) -> Option<String> {
    if !re!(r"^[+-]?[0-9]{1,3}(?:[.,][0-9]{3}){2,}[.,][0-9]{2}$").is_match(raw) {
        return None;
    }
    let (whole, fraction) = raw.rsplit_once([',', '.'])?;
    amount(&format!("{}.{fraction}", whole.replace([',', '.'], "")))
}

fn labels() -> &'static Regex {
    re!(
        r"(?:企业|银行)?(?:调节|调整)后(?:的)?(?:银行)?(?:存款)?余额|企业(?:银行存款|存款|银行)?(?:日记账|账面)?余额|银行(?:对账单)?(?:企业)?(?:存款)?余额"
    )
}

fn is_title(s: &str) -> bool {
    s.contains("余额调节表") || s.contains("余额调整表")
}

fn is_balance_row(s: &str) -> bool {
    !is_title(s) && labels().is_match(s)
}

fn set_amount(r: &mut Record, idx: usize, value: String) {
    if r.amounts[idx].is_empty() {
        r.amounts[idx] = value;
    } else if r.amounts[idx] != value {
        issue(r, "同一栏出现多个余额，请核对原表");
    }
}

fn extract_page(lines: &[&str], page: usize) -> Record {
    let mut r = Record {
        page,
        end_page: page,
        amounts: vec![String::new(); 4],
        ..Default::default()
    };
    let normalized: Vec<_> = lines.iter().map(|s| normalize(s)).collect();
    let rows: Vec<_> = normalized.iter().map(|s| compact_row(s)).collect();
    let head_len = rows
        .iter()
        .position(|s| is_balance_row(s))
        .unwrap_or(rows.len().min(8));
    let header = rows[..head_len].concat();
    identify(&mut r, &header);
    let mut generic_adjusted = 0;
    for (i, row) in rows.iter().enumerate() {
        if i < head_len {
            if date(row).is_some()
                || row.contains("账户")
                || row.contains("账号")
                || row.contains("币种")
                || row.contains("开户")
            {
                r.evidence.push(lines[i].trim().to_string());
            }
            continue;
        }
        if !is_balance_row(row) {
            continue;
        }
        r.evidence.push(lines[i].trim().to_string());
        let matches: Vec<_> = labels().find_iter(row).collect();
        let mut indexes = Vec::new();
        let mut empty = true;
        for (j, m) in matches.iter().enumerate() {
            let label = m.as_str();
            let adjusted = label.contains("调节后") || label.contains("调整后");
            let idx = if !adjusted {
                if label.starts_with("企业") {
                    BOOK
                } else {
                    BANK
                }
            } else if label.starts_with("企业") {
                BOOK_ADJ
            } else if label.starts_with("银行") {
                BANK_ADJ
            } else {
                // Both columns can carry the identical label 调节后的存款余额.
                generic_adjusted += 1;
                if generic_adjusted == 1 {
                    BOOK_ADJ
                } else {
                    BANK_ADJ
                }
            };
            indexes.push(idx);
            let end = matches.get(j + 1).map_or(row.len(), |next| next.start());
            let raw = row[m.end()..end].trim_matches([':', ';', '|']);
            if !raw.is_empty() {
                empty = false;
                if let Some(value) = amount(raw) {
                    set_amount(&mut r, idx, value);
                } else if let Some(value) = mixed_group_candidate(raw) {
                    set_amount(&mut r, idx, value);
                    issue(&mut r, "千分位与小数分隔符混用，请核对候选金额");
                } else {
                    issue(&mut r, "余额栏数字或分隔符不明确，请核对原件");
                }
            }
        }
        // Scans sometimes place the amounts on the next baseline. Only align
        // values when there is exactly one well-formed number for each label.
        if empty && i + 1 < rows.len() {
            let amounts: Option<Vec<_>> =
                normalized[i + 1].split_whitespace().map(amount).collect();
            if let Some(values) = amounts.filter(|v| v.len() == indexes.len()) {
                for (idx, value) in indexes.into_iter().zip(values) {
                    set_amount(&mut r, idx, value);
                }
                r.evidence.push(lines[i + 1].trim().to_string());
                issue(&mut r, "金额与项目名称分行，请核对列位置");
            }
        }
    }
    if generic_adjusted == 1 || generic_adjusted > 2 {
        issue(&mut r, "调节后余额的左右栏不完整");
    }
    r.layout = if header.contains("开户银行") && rows.iter().any(|s| s.contains("企业日记账余额"))
    {
        "form-journal-v1"
    } else if header.contains("账户名称") && rows.iter().any(|s| s.contains("企业银行存款账面余额"))
    {
        "form-deposit-v1"
    } else {
        issue(&mut r, "请确认调节表版式及余额所在栏");
        ""
    }
    .into();
    adjustments::extract(&mut r, &rows, &normalized);
    r.allocation = crate::combined::extract(&normalized[head_len..]);
    if let Some(note) = &r.allocation {
        r.evidence.push(note.note.clone());
    }
    r
}

/// Horizontal Excel print breaks can put the entire rightmost amount column on
/// a separate PDF page. Never merge two identified accounts, or two XLSX sheets.
fn attach_column(previous: &mut Record, page: usize, raw: &str) -> bool {
    if previous.page + 1 != page
        || raw.contains('\t')
        || previous.account.is_empty()
        || previous.amounts[BOOK].is_empty()
        || previous.amounts[BOOK_ADJ].is_empty()
        || !previous.amounts[BANK].is_empty()
        || !previous.amounts[BANK_ADJ].is_empty()
    {
        return false;
    }
    let text = normalize(raw);
    let mut values = Vec::new();
    let mut continued_date = None;
    for line in text.lines().map(compact).filter(|s| !s.is_empty()) {
        if is_title(&line) || line == "金额" {
            continue;
        }
        if let Some(d) = date(&line) {
            if continued_date.replace(d).is_some() {
                return false;
            }
        } else if let Some(v) = amount(&line) {
            values.push(v);
        } else {
            return false;
        }
    }
    if values.len() != 2 {
        return false;
    }
    if let Some(d) = continued_date {
        if !previous.date.is_empty() && previous.date != d {
            return false;
        }
        previous.date = d;
    }
    previous.amounts[BANK] = values[0].clone();
    previous.amounts[BANK_ADJ] = values[1].clone();
    previous.end_page = page;
    previous.evidence.extend(
        raw.lines()
            .filter(|s| !s.trim().is_empty())
            .map(|s| s.trim().to_string()),
    );
    issue(previous, "右侧金额栏跨页，已拼接候选，请并排确认");
    true
}

pub fn parse(pages: &[String], _month: &str) -> Vec<Record> {
    let mut records = Vec::new();
    for (i, raw) in pages.iter().enumerate() {
        let page = i + 1;
        if let Some(previous) = records.last_mut() {
            if attach_column(previous, page, raw) {
                continue;
            }
        }
        let mut rows = Vec::new();
        let mut seen_balance = false;
        for line in raw.lines().filter(|s| !s.trim().is_empty()) {
            let s = compact(&normalize(line));
            if seen_balance && is_title(&s) {
                records.push(extract_page(&rows, page));
                rows.clear();
                seen_balance = false;
            }
            seen_balance |= is_balance_row(&s);
            rows.push(line);
        }
        records.push(extract_page(&rows, page));
    }
    records
}

#[cfg(test)]
mod tests {
    use super::*;

    const JOURNAL: &str = "银行余额调节表\n单位名称：测试\t截止日：\t2024.2.29\n开户银行：Demo Bank\t币种：美元\t账号：00123456\n项目\t金额\t项目\t金额";
    const DEPOSIT: &str = "2024 年 2 月 29 日银行存款余额调节表\n银行账户名称：DEMO（００１２３４５６） 单位：几内亚法郎";

    #[test]
    fn worksheet_zero_negative_and_note() {
        let text = format!("{JOURNAL}\n企业日记账余额：\t−1,200.30\t银行余额：\t0\n企业调节后余额：\t0\t银行调节后余额：\t0.00\n备注：账号：99887766");
        let rows = parse(&[text], "2024-02");
        let row = &rows[0];
        assert_eq!(row.account, "00123456");
        assert_eq!(row.currency, "USD");
        assert_eq!(row.bank, "DemoBank");
        assert_eq!(row.date, "2024-02-29");
        assert_eq!(row.amounts, ["-1200.30", "0", "0", "0.00"]);
        assert!(row.issues.is_empty());
    }

    #[test]
    fn shared_label_and_dash_keep_sides_and_records() {
        let text = format!("{DEPOSIT}\n企业银行存款账面余额 - 银行对账单企业存款余额 78,123.45\n调节后的存款余额 — 调节后的存款余额 （12.00）");
        let mut second = text.clone();
        second = second.replace("78,123.45", "90");
        let rows = parse(&[text, second], "2024-02");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].account, "00123456");
        assert_eq!(rows[0].currency, "GNF");
        assert_eq!(rows[0].date, "2024-02-29");
        assert_eq!(rows[0].amounts, ["-", "78123.45", "-", "-12.00"]);
        assert_eq!(rows[1].amounts[BANK], "90");
        assert_eq!(rows[1].page, 2);
    }

    #[test]
    fn split_bank_column_needs_confirmation() {
        let left = format!(
            "{JOURNAL}\n企业日记账余额： 23 银行余额：\n企业调节后余额： 42 银行调节后余额："
        );
        let right = "银行余额调节表\n2024.2.29\n金额\n24\n42".to_string();
        let rows = parse(&[left, right], "2024-02");
        assert_eq!(rows.len(), 1);
        assert_eq!(rows[0].amounts, ["23", "24", "42", "42"]);
        assert_eq!((rows[0].page, rows[0].end_page), (1, 2));
        assert!(!rows[0].issues.is_empty());
    }

    #[test]
    fn no_silent_numeric_concatenation_or_invented_missing_values() {
        let text = format!(
            "{JOURNAL}\n企业日记账余额：\t14\t55\n企业调节后余额：\t\t银行调节后余额：\t12"
        );
        let rows = parse(&[text, String::new()], "2024-02");
        assert_eq!(rows.len(), 2);
        assert_eq!(rows[0].amounts, ["", "", "", "12"]);
        assert!(!rows[0].issues.is_empty());
        assert_eq!(rows[1].amounts, ["", "", "", ""]);
        assert!(rows[1].date.is_empty());
    }

    #[test]
    fn two_identified_forms_and_invalid_date() {
        let text = format!("{DEPOSIT}\n企业银行存款账面余额 0 银行对账单企业存款余额 0\n调节后的存款余额 0 调节后的存款余额 0\n{JOURNAL}\n企业日记账余额 12 银行余额 12");
        let rows = parse(&[text.replace("2024", "2023")], "2024-02");
        assert_eq!(rows.len(), 2);
        assert!(rows[0].date.is_empty() && rows[1].date.is_empty());
        assert_eq!(rows[0].currency, "GNF");
        assert_eq!(rows[1].currency, "USD");
    }

    #[test]
    fn joined_header_and_mixed_separators_require_review() {
        let rows = parse(&[
            "2024年02月29日银行存款余额调节表\n银行账户名称：测试支行001234567890  单位：人民币\n企业银行存款账面余额 1,234.567.89 银行对账单企业存款余额 -1,234,567.89\n调节后的存款余额 1, 234, 567.89 调节后的存款余额 1.234,567.89".into()
        ], "2024-02");
        assert_eq!(rows[0].account, "001234567890");
        assert_eq!(rows[0].bank, "测试支行");
        assert_eq!(rows[0].currency, "CNY");
        assert_eq!(
            rows[0].amounts,
            ["1234567.89", "-1234567.89", "1234567.89", "1234567.89"]
        );
        assert_eq!(rows[0].issues.len(), 2);
        assert!(mixed_group_candidate("12.345,67.89").is_none());
    }

    #[test]
    fn amount_syntax_is_strict() {
        assert_eq!(amount("23.456,22").as_deref(), Some("23456.22"));
        assert_eq!(amount("1,000,000").as_deref(), Some("1000000"));
        for bad in ["", "0O.00", "1,2,345", "--", "123.45.67"] {
            assert_eq!(amount(bad), None);
        }
    }
}
