//! Read adjustments directly from the form. Never infer them from the difference
//! between two balances. This analysis has its own review status.
use super::{amount, compact, is_balance_row, Decimal, LazyLock, Record, Regex};

const LABELS: [&str; 4] = [
    "企业加（银行已收、企业未收）",
    "企业减（银行已付、企业未付）",
    "银行加（企业已收、银行未收）",
    "银行减（企业已付、银行未付）",
];

fn marker() -> &'static Regex {
    re!(
        r"([加减])[:;]?(银行|企业)已([收付])(?:款项?)?[,、;:]?(?:而)?(企业|银行)(?:尚)?未([收付])(?:款项?)?"
    )
}

#[derive(Default)]
struct Details {
    sum: Decimal,
    count: usize,
    printed_total: Option<Decimal>,
    uncertain: bool,
}

impl Details {
    fn add(&mut self, label: &str, value: &str) {
        if label.is_empty() && value.is_empty() {
            return;
        }
        let Some(n) = amount(value).and_then(|v| Decimal::from_str_exact(&v).ok()) else {
            self.uncertain = true;
            return;
        };
        if label.contains("合计") || label.contains("小计") {
            if self.printed_total.replace(n).is_some_and(|old| old != n) {
                self.uncertain = true;
            }
        } else if let Some(sum) = self.sum.checked_add(n).filter(|sum| {
            sum.checked_sub(self.sum) == Some(n) && sum.checked_sub(n) == Some(self.sum)
        }) {
            self.sum = sum;
            self.count += 1;
        } else {
            self.uncertain = true;
        }
    }

    fn total(&self) -> Option<Decimal> {
        self.printed_total
            .or_else(|| (self.count > 0).then_some(self.sum))
    }
}

fn detail_header(row: &str) -> bool {
    row.contains("摘要") && row.contains("金额") && !row.chars().any(|c| c.is_ascii_digit())
}

// XLSX retains exact column positions. In PDF text an empty column can disappear;
// a single amount then needs a matching printed subtotal to establish its side.
fn details(lines: &[String], columns: &[Option<usize>], totals: &[&str]) -> Vec<Details> {
    let mut out: Vec<_> = columns.iter().map(|_| Details::default()).collect();
    let mut unplaced = Details::default();
    for line in lines {
        let row = compact(line);
        if row.is_empty() || detail_header(&row) {
            continue;
        }
        if line.contains('\t') && columns.iter().all(Option::is_some) {
            let cells: Vec<_> = line.split('\t').map(compact).collect();
            for (d, &column) in out.iter_mut().zip(columns) {
                let col = column.unwrap();
                let cell = |i| cells.get(i).map_or("", String::as_str);
                d.add(cell(col), cell(col + 1));
            }
        } else {
            let cells: Vec<_> = re!(r"\s{2,}").split(line.trim()).map(compact).collect();
            if out.len() == 2 && (cells.len() == 4 || cells.len() == 6) {
                for (d, section) in out.iter_mut().zip(cells.chunks(cells.len() / 2)) {
                    let (last, description) = section.split_last().unwrap();
                    d.add(&description.concat(), last);
                }
            } else {
                let (last, description) = cells.split_last().unwrap();
                unplaced.add(&description.concat(), last);
            }
        }
    }
    if unplaced.uncertain || unplaced.total().is_some() {
        let matches: Vec<_> = totals
            .iter()
            .enumerate()
            .filter(|(_, raw)| {
                let n = amount(raw).and_then(|v| Decimal::from_str_exact(&v).ok());
                n.is_some() && n == unplaced.total()
            })
            .map(|(i, _)| i)
            .collect();
        let target = if out.len() == 1 {
            Some(0)
        } else if matches.len() == 1 {
            Some(matches[0])
        } else {
            None
        };
        if let Some(i) = target.filter(|i| out[*i].total().is_none()) {
            out[i] = unplaced;
        } else {
            for d in &mut out {
                d.uncertain = true;
            }
        }
    }
    out
}

fn resolve(raw: &str, d: &Details, closed: bool) -> (Option<String>, String) {
    if raw == "-" {
        return (Some("-".into()), "原表为横杠，请确认含义".into());
    }
    let subtotal = amount(raw);
    if !raw.is_empty() && subtotal.is_none() {
        return (None, "项目小计无法辨认".into());
    }
    if d.uncertain || (d.count > 0 && d.printed_total.is_some_and(|n| n != d.sum)) {
        return (None, "明细金额、所属栏或合计不明确，请核对原件".into());
    }
    if let Some(v) = subtotal {
        if let Some(sum) = d.total() {
            if !Decimal::from_str_exact(&v).is_ok_and(|n| n == sum) {
                return (None, format!("小计 {v} 与明细合计 {sum} 不符"));
            }
            return (Some(v.clone()), format!("小计 {v}，与明细合计一致"));
        }
        return (Some(v.clone()), format!("小计 {v}"));
    }
    if !closed {
        return (None, "未定位项目结束行".into());
    }
    if let Some(sum) = d.total() {
        return (Some(sum.to_string()), format!("按明细合计 {sum}"));
    }
    (Some("0".into()), "项目栏为空，无金额明细".into())
}

pub(super) fn extract(record: &mut Record, rows: &[String], lines: &[String]) {
    let mut output = vec![None; 4];
    let mut notes: [Option<String>; 4] = Default::default();
    for (i, row) in rows.iter().enumerate() {
        if is_balance_row(row) && (row.contains("调节后") || row.contains("调整后")) {
            break; // Notes below the final balances are not additional items.
        }
        let headings: Vec<_> = marker().captures_iter(row).collect();
        if headings.is_empty() {
            continue;
        }
        let end =
            (i + 1..rows.len()).find(|&n| is_balance_row(&rows[n]) || marker().is_match(&rows[n]));
        let totals: Vec<_> = headings
            .iter()
            .enumerate()
            .map(|(j, h)| {
                let from = h.get(0).unwrap().end();
                let until = headings
                    .get(j + 1)
                    .map_or(row.len(), |c| c.get(0).unwrap().start());
                row[from..until].trim_matches([':', ';', '|'])
            })
            .collect();
        let positions: Vec<_> = lines[i]
            .split('\t')
            .enumerate()
            .filter(|(_, v)| marker().is_match(&compact(v)))
            .map(|(idx, _)| idx)
            .collect();
        let columns: Vec<_> = (0..headings.len())
            .map(|n| positions.get(n).copied())
            .collect();
        let detail = details(&lines[i + 1..end.unwrap_or(rows.len())], &columns, &totals);
        for (j, h) in headings.iter().enumerate() {
            let slot = usize::from(&h[2] == "企业") * 2 + usize::from(&h[3] == "付");
            let (value, note) = if notes[slot].is_some() {
                (None, "同类项目重复，请核对原件".into())
            } else if h[2] == h[4] || h[3] != h[5] || (&h[1] == "加") != (&h[3] == "收") {
                (None, "调节方向与项目名称不符".into())
            } else {
                resolve(totals[j], &detail[j], end.is_some())
            };
            output[slot] = value;
            notes[slot] = Some(note);
        }
    }
    record.adjustments = output;
    record.adjustment_notes = notes
        .into_iter()
        .enumerate()
        .map(|(i, note)| {
            format!(
                "{} · {}",
                LABELS[i],
                note.as_deref().unwrap_or("未定位项目栏")
            )
        })
        .collect();
}

#[cfg(test)]
mod tests {
    use super::super::parse;
    use crate::Record;

    fn form(section: &str) -> Record {
        let source = format!("银行余额调节表\n开户银行：示例 币种：美元 账号：000001\n截止日：2024.02.29\n企业日记账余额 12 银行余额 20\n{section}\n企业调节后余额 17 银行调节后余额 17\n备注：加：银行已收，企业未收 99");
        parse(&[source], "2024-02").remove(0)
    }

    fn fields(r: &Record) -> Vec<Option<&str>> {
        r.adjustments.iter().map(Option::as_deref).collect()
    }

    #[test]
    fn xlsx_keeps_both_sides_distinct_and_excludes_subtotal_from_details() {
        let r = form("加：银行已收，企业未收\t8.30\t加：企业已收，银行未收\t2\n明细一\t3.1\t其他\t2\n明细二\t5.20\t\t\n小计\t8.30\t\t\n减：银行已付，企业未付\t\t减：企业已付，银行未付\t\n明细\t3.30\t支出\t3\n\t\t费用\t2");
        assert_eq!(
            fields(&r),
            [Some("8.30"), Some("3.30"), Some("2"), Some("5")]
        );
        assert!(r.issues.is_empty());
        assert!(r.adjustment_notes[0].contains("一致"));
    }

    #[test]
    fn pdf_columns_use_explicit_totals_and_distinguish_dash_from_empty() {
        let r = form("加 ： 银行已收企业未收款项    1, 234. 00    加 ： 企业已收银行未收款项\n款项    1,234.00\n减：银行已付企业未付款项    －    减：企业已付银行未付款项\n日期    摘要    金额    日期    摘要    金额");
        assert_eq!(
            fields(&r),
            [Some("1234.00"), Some("-"), Some("0"), Some("0")]
        );
        assert!(r.adjustment_notes[1].contains("横杠"));
    }

    #[test]
    fn missing_headers_and_ambiguous_columns_cannot_be_imputed_from_the_gap() {
        let r = form("加：银行已收，企业未收    加：企业已收，银行未收\n款项    5");
        assert_eq!(fields(&r), [None; 4]);
        assert!(r.issues.is_empty());
        assert_eq!(r.adjustment_notes.len(), 4);
    }

    #[test]
    fn incorrect_sign_and_disagreeing_subtotals_remain_unknown() {
        let r = form("加：银行已收，企业未收\t7\t加：企业已收，银行未收\t0\n明细\t5\t\t\n加：银行已付，企业未付\t1\t减：企业已付，银行未付\t二");
        assert_eq!(fields(&r), [None, None, Some("0"), None]);
        assert!(r.adjustment_notes[0].contains("不符"));
        assert!(r.adjustment_notes[1].contains("方向"));
        assert!(r.issues.is_empty());
    }
}
