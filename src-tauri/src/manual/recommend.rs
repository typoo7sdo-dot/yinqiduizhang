//! Evidence for the reviewer only. None of these heuristics establishes an
//! account identity, changes a source record, or relaxes exact reconciliation.
use super::Recommendation;
use crate::{
    matching::{amount, bank_key},
    month_end, norm, Record, Task,
};
use chrono::NaiveDate;
use rust_decimal::Decimal;
use std::collections::{HashMap, HashSet};

struct Input<'a> {
    row: &'a Record,
    group: (String, String),
    bank: String,
    account: String,
    balance: Option<Decimal>,
    candidate: bool,
}

fn input<'a>(t: &'a Task, r: &'a Record, kind: &str) -> Option<Input<'a>> {
    let d = t.docs.get(r.source)?;
    let company = norm(&d.company);
    let currency = r.currency.trim().to_ascii_uppercase();
    if d.kind != kind
        || r.state == "excluded"
        || company.is_empty()
        || currency.len() != 3
        || !currency.bytes().all(|b| b.is_ascii_uppercase())
        || matches!(currency.as_str(), "XXX" | "UNK")
    {
        return None;
    }
    let date = r.date.trim();
    if !date.is_empty() && date != t.month {
        let parsed = NaiveDate::parse_from_str(date, "%Y-%m-%d").ok()?;
        if parsed.format("%Y-%m").to_string() != t.month {
            return None;
        }
    }
    let mut bank = bank_key(&r.bank);
    if matches!(
        bank.as_str(),
        "银行" | "未知" | "未知银行" | "待核实" | "UNKNOWN" | "BANK"
    ) {
        bank.clear()
    }
    // Never strip leading zeroes, letters or masking marks to force a match.
    let account = norm(&r.account).replace(['-', '/', '.', '‐', '‑', '–', '－'], "");
    let is_bank = kind == "bank";
    let raw = r
        .amounts
        .get(if is_bank { 0 } else { 1 })
        .map(String::as_str)
        .unwrap_or("");
    let candidate = is_bank && raw.trim().is_empty() && r.candidates.len() == 1;
    let balance = amount(if candidate { &r.candidates[0] } else { raw });
    Some(Input {
        row: r,
        group: (company, currency),
        bank,
        account,
        balance,
        candidate,
    })
}

// Only a full bank name and its own branch are comparable. A shared suffix
// such as “东城支行” alone is insufficient, as are two different branches.
fn parent_branch(parent: &str, branch: &str) -> bool {
    let parent = parent
        .trim_end_matches("总行")
        .trim_end_matches("股份有限公司");
    if !parent.ends_with("银行") || parent == "银行" {
        return false;
    }
    let Some(tail) = branch.strip_prefix(parent) else {
        return false;
    };
    let tail = tail.trim_start_matches("股份有限公司");
    !tail.contains("银行")
        && (tail.is_empty()
            || ["分行", "支行", "营业部", "分理处", "总行"]
                .iter()
                .any(|s| tail.ends_with(s)))
}

#[derive(PartialEq, Eq, PartialOrd, Ord, Clone, Copy)]
enum Similarity {
    Other,
    Near,
    Same,
}
fn similarity(a: Option<Decimal>, b: Option<Decimal>) -> Similarity {
    let Some((a, b)) = a.zip(b) else {
        return Similarity::Other;
    };
    if a == b {
        return Similarity::Same;
    }
    if a.is_zero() || b.is_zero() || a.is_sign_negative() != b.is_sign_negative() {
        return Similarity::Other;
    }
    // Compare integer mantissas at the same scale to avoid rounding either
    // side of the 1% suggestion boundary. A scale overflow is far outside it.
    let scale = a.scale().max(b.scale());
    let units = |v: Decimal| {
        v.mantissa()
            .abs()
            .checked_mul(10_i128.pow(scale - v.scale()))
    };
    let Some((x, y)) = units(a).zip(units(b)) else {
        return Similarity::Other;
    };
    if (x - y).abs() <= x.min(y) / 100 {
        Similarity::Near
    } else {
        Similarity::Other
    }
}

type Score = (bool, Similarity, bool, bool, bool);
fn compare(b: &Input<'_>, f: &Input<'_>, end: &str) -> Option<(Score, String)> {
    let mut reasons = Vec::new();
    let same_bank = !b.bank.is_empty() && b.bank == f.bank;
    let missing_bank = b.bank.is_empty() || f.bank.is_empty();
    if same_bank {
        reasons.push("银行名称一致")
    } else if missing_bank {
        reasons.push("银行待核实")
    } else if parent_branch(&b.bank, &f.bank) || parent_branch(&f.bank, &b.bank) {
        reasons.push("总支行名称对应，请核实开户行")
    } else {
        return None;
    }

    let same_account = !b.account.is_empty()
        && b.account == f.account
        && b.account.bytes().all(|s| s.is_ascii_alphanumeric())
        && b.account.bytes().any(|s| s.is_ascii_digit())
        && !b.account.contains("XXX");
    if !same_account && !b.account.is_empty() && !f.account.is_empty() {
        return None;
    }
    let balance = similarity(b.balance, f.balance);
    // A zero balance is common even across unrelated dormant accounts.
    if !same_account && (missing_bank || balance == Similarity::Other || b.balance?.is_zero()) {
        return None;
    }
    if missing_bank && balance != Similarity::Same {
        return None;
    }

    reasons.push(if same_account {
        "完整账号一致"
    } else {
        "账号待核实"
    });
    let gap;
    reasons.push(match balance {
        Similarity::Same if b.candidate => "候选余额与表内银行余额相同",
        Similarity::Same => "对账单与表内银行余额相同",
        Similarity::Near => {
            let difference = b.balance?.checked_sub(f.balance?)?.abs().normalize();
            gap = format!(
                "银行余额接近，相差 {difference} {}，不超过较小绝对余额的 1%，仍需核实",
                b.group.1
            );
            gap.as_str()
        }
        Similarity::Other if b.balance.is_none() || f.balance.is_none() => "余额待核实",
        Similarity::Other => "银行余额不同，请查明差异",
    });
    let cutoff = b.row.date == end && f.row.date == end;
    if !cutoff {
        reasons.push("账期及截止日待核实")
    }
    Some((
        (same_account, balance, same_bank, cutoff, !b.candidate),
        reasons.join("，"),
    ))
}

pub(super) fn rank(
    t: &Task,
    banks: &[String],
    forms: &[String],
    skipped: &HashSet<(String, String)>,
) -> Vec<Recommendation> {
    let Ok(end) = month_end(&t.month) else {
        return Vec::new();
    };
    let by_id: HashMap<_, _> = t.rows.iter().map(|r| (&r.id, r)).collect();
    let mut by_group = HashMap::<_, Vec<_>>::new();
    for id in forms {
        if let Some(f) = by_id.get(id).and_then(|r| input(t, r, "form")) {
            by_group.entry(f.group.clone()).or_default().push(f);
        }
    }
    let mut seen: HashSet<_> = skipped
        .iter()
        .map(|(b, f)| (b.as_str(), f.as_str()))
        .collect();
    let mut counts = HashMap::new();
    let mut edges = vec![];
    for id in banks {
        let Some(b) = by_id.get(id).and_then(|r| input(t, r, "bank")) else {
            continue;
        };
        let Some(candidates) = by_group.get(&b.group) else {
            continue;
        };
        for f in candidates {
            let pair = (b.row.id.as_str(), f.row.id.as_str());
            if seen.contains(&pair) {
                continue;
            }
            if let Some((score, reason)) = compare(&b, f, &end) {
                seen.insert(pair);
                *counts.entry(pair.0).or_insert(0usize) += 1;
                *counts.entry(pair.1).or_insert(0usize) += 1;
                edges.push((score, pair, reason))
            }
        }
    }
    // Equal strengths retain the screen's stable bank/form order.
    edges.sort_by_key(|(score, _, _)| std::cmp::Reverse(*score));
    edges
        .into_iter()
        .map(|(_, (b, f), mut reason)| {
            if counts[b] > 1 || counts[f] > 1 {
                reason.push_str("。存在多个候选，请对照原件逐一核实")
            }
            Recommendation {
                bank_id: b.to_owned(),
                form_id: f.to_owned(),
                reason,
            }
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Doc;

    fn sample() -> Task {
        let doc = |kind: &str| Doc {
            kind: kind.into(),
            company: "示例公司甲".into(),
            selected: true,
            ..Default::default()
        };
        Task {
            month: "2028-02".into(),
            docs: vec![doc("bank"), doc("form")],
            rows: vec![
                Record {
                    id: "b".into(),
                    bank: "示例甲银行".into(),
                    currency: "CNY".into(),
                    state: "pending".into(),
                    amounts: vec!["100.00".into()],
                    ..Default::default()
                },
                Record {
                    id: "f".into(),
                    source: 1,
                    bank: "示例甲银行东城支行".into(),
                    account: "00012345".into(),
                    currency: "CNY".into(),
                    date: "2028-02-29".into(),
                    state: "auto".into(),
                    amounts: ["999", "100", "888", "777"].map(String::from).into(),
                    ..Default::default()
                },
            ],
            ..Default::default()
        }
    }
    fn hints(t: &Task) -> Vec<Recommendation> {
        rank(t, &["b".into()], &["f".into()], &HashSet::new())
    }

    #[test]
    fn missing_number_and_date_allow_branch_hint_without_mutating_sources() {
        let t = sample();
        let before = t.rows.clone();
        let list = hints(&t);
        assert_eq!(list.len(), 1);
        for text in ["总支行", "账号待核实", "账期", "银行余额相同"] {
            assert!(list[0].reason.contains(text));
        }
        assert_eq!(before, t.rows);
    }

    #[test]
    fn amount_alone_never_overrides_different_sources_or_known_accounts() {
        for field in [
            "bank", "company", "currency", "unknown", "date", "number", "masked", "excluded",
            "zero", "column",
        ] {
            let mut t = sample();
            match field {
                "bank" => t.rows[1].bank = "示例乙银行东城支行".into(),
                "company" => t.docs[1].company = "示例公司乙".into(),
                "currency" => t.rows[0].currency = "USD".into(),
                "unknown" => t.rows.iter_mut().for_each(|r| r.currency.clear()),
                "date" => t.rows[0].date = "2028-01-31".into(),
                "number" => t.rows[0].account = "12345".into(),
                "masked" => t.rows[0].account = "***12345".into(),
                "excluded" => t.rows[1].state = "excluded".into(),
                "zero" => {
                    t.rows[0].amounts[0] = "0".into();
                    t.rows[1].amounts[1] = "0".into()
                }
                _ => t.rows[0].amounts[0] = "999".into(),
            }
            assert!(hints(&t).is_empty(), "{field}");
        }
    }

    #[test]
    fn normalized_account_and_existing_bank_alias_survive_a_large_difference() {
        let mut t = sample();
        t.rows[0].bank = "GT BANK".into();
        t.rows[1].bank = "GT".into();
        t.rows[0].account = "000-12 345".into();
        t.rows[1].amounts[1] = "-125".into();
        let list = hints(&t);
        assert_eq!(list.len(), 1);
        assert!(list[0].reason.contains("完整账号一致"));
        assert!(list[0].reason.contains("余额不同"));
        t.rows[1].bank = "ECO".into();
        assert!(hints(&t).is_empty());
    }

    #[test]
    fn exact_first_and_all_ambiguous_candidates_are_marked_after_skips() {
        let mut t = sample();
        t.rows[0].amounts.clear();
        t.rows[0].candidates = vec!["100.0000".into()];
        let mut other = t.rows[1].clone();
        other.id = "g".into();
        other.account = "00022345".into();
        other.amounts[1] = "100.05".into();
        t.rows.push(other);
        let banks = ["b".into()];
        let forms = ["g".into(), "f".into(), "f".into()];
        let list = rank(&t, &banks, &forms, &HashSet::new());
        assert_eq!(list.len(), 2);
        assert_eq!(list[0].form_id, "f");
        assert!(list[0].reason.contains("候选余额"));
        assert!(list[1].reason.contains("相差 0.05 CNY"));
        assert!(list.iter().all(|item| item.reason.contains("多个候选")));
        let after = rank(
            &t,
            &banks,
            &forms,
            &HashSet::from([("b".into(), "f".into())]),
        );
        assert_eq!(after.len(), 1);
        assert!(!after[0].reason.contains("多个候选"));
        t.rows[0].candidates.push("500".into());
        assert!(hints(&t).is_empty());
    }

    #[test]
    fn proximity_is_symmetric_exact_and_never_crosses_zero() {
        for (a, b, near) in [
            ("100", "101.00000000000000000000000000", true),
            ("100", "101.00000000000000000000000001", false),
            ("-10", "-10.1", true),
            ("-10", "10", false),
            ("0", "0.00000001", false),
            ("1000000000000000000", "1000000000000000000.00001", true),
        ] {
            for (x, y) in [(a, b), (b, a)] {
                assert_eq!(
                    similarity(amount(x), amount(y)) == Similarity::Near,
                    near,
                    "{x} vs {y}"
                )
            }
        }
    }
}
