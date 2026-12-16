use super::*;
use regex::Regex;
use std::sync::LazyLock;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Allocation {
    pub note: String,
    pub items: Vec<Part>,
}
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Part {
    pub account: String,
    pub amount: String,
    pub currency: String,
}

// Parse a written breakdown from the footer of ONE form only. No subset
// searches by amount, no matching on account suffixes or file names.
pub fn extract(lines: &[String]) -> Option<Allocation> {
    static PART: LazyLock<Regex> = LazyLock::new(|| {
        Regex::new(
        r"([0-9]{5,46})\((美元|美金|塞地|塞迪|人民币|欧元|[A-Z]{3})?([+-]?(?:[0-9]{1,3}(?:,[0-9]{3})+|[0-9]+)(?:\.[0-9]{1,8})?)(美元|美金|塞地|塞迪|人民币|欧元|[A-Z]{3})?\)"
    ).unwrap()
    });
    let footer = lines.iter().rposition(|s| {
        let row = s.split_whitespace().collect::<String>();
        row.contains("调节后余额") || row.contains("调整后余额") || row.contains("调节后的存款余额")
    })?;
    let raw = lines.get(footer + 1..)?.join(" ");
    if !raw.contains('+') {
        return None;
    }
    let text = raw.split_whitespace().collect::<String>().to_uppercase();
    let mut items = vec![];
    let mut last = None;
    for c in PART.captures_iter(&text) {
        let m = c.get(0)?;
        if let Some(pos) = last {
            if !matches!(
                &text[pos..m.start()],
                "+" | "+账号:" | "+账号" | "+账户" | "+账户:"
            ) {
                return None;
            }
        } else if text[..m.start()].ends_with(|c: char| {
            c.is_ascii_alphanumeric() || matches!(c, '*' | '•' | '…' | '-' | '/' | '_' | '.')
        }) {
            return None;
        }
        if c.get(2).is_some() && c.get(4).is_some() {
            return None;
        }
        let code = match c.get(2).or_else(|| c.get(4)).map_or("", |s| s.as_str()) {
            "美元" | "美金" => "USD",
            "塞地" | "塞迪" => "GHS",
            "人民币" => "CNY",
            "欧元" => "EUR",
            v => v,
        };
        let value = c[3].replace(',', "");
        amount(&value)?;
        items.push(Part {
            account: c[1].into(),
            amount: value,
            currency: code.into(),
        });
        last = Some(m.end());
    }
    if items.len() < 2 || text.matches('+').count() != items.len() - 1 {
        return None;
    }
    let note = raw.split_whitespace().collect::<Vec<_>>().join(" ");
    Some(Allocation { note, items })
}
