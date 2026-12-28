//! Statement signatures only. A recognised non-statement returns Some(empty).
use super::Row;
mod eastern;
mod thai;
mod west;
pub(super) fn parse(pages: &[String], month: &str) -> Option<Vec<Row>> {
    let mut rows = thai::parse(pages)
        .or_else(|| west::parse(pages, month))
        .or_else(|| eastern::parse(pages, month))?;
    for row in &mut rows {
        if row.proof.route.is_empty() {
            row.proof.route = format!("亚洲银行专用 · {}", row.format_name);
        }
        if !row.balance.is_empty() {
            super::add(&mut row.candidates, row.balance.clone());
        }
        if row.currency.is_empty() {
            super::add(&mut row.issues, "未找到明确的币种，请确认");
        }
    }
    Some(rows)
}
