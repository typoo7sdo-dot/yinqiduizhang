//! Preserve the dates printed by the bank. A daily chain is a single monthly
//! observation with an auditable list of source rows; no balance is carried
//! forward across a gap without review.
use super::*;
use std::collections::BTreeMap;

fn hold(r: &mut Row, msg: &str) {
    if !r.issues.iter().any(|s| s == msg) {
        r.issues.push(msg.to_owned())
    }
    r.status = "pending".into();
}

fn sequence(s: &str) -> Option<u64> {
    s.trim().parse().ok()
}

pub(super) fn summarize(rows: &mut [Row], month: &str) {
    let Ok(end) = crate::month_end(month) else {
        return;
    };
    let mut daily = BTreeMap::<_, Vec<usize>>::new();
    for (i, r) in rows.iter_mut().enumerate() {
        if r.status == "excluded" {
            continue;
        }
        if r.daily
            && !r.raw_account.is_empty()
            && !r.currency.is_empty()
            && r.date.starts_with(month)
            && date(&r.date).is_ok()
        {
            daily
                .entry((
                    norm(&r.raw_bank),
                    norm(&r.raw_account),
                    norm(&r.currency),
                    norm(&r.source_company),
                ))
                .or_default()
                .push(i);
        }
        r.month_end = if !r.conflict.is_empty() {
            "余额待核实"
        } else if r.date.is_empty() {
            "日期待核实"
        } else if r.date == end {
            if r.status == "pending" || r.balance.is_empty() {
                "月末待核实"
            } else {
                "月末已覆盖"
            }
        } else if r.date.starts_with(month) {
            if r.status == "confirmed" && r.end_confirmed {
                "人工确认月末"
            } else {
                hold(r, "原件未到月末，请补充月末凭据或确认之后无交易");
                "月末待核实"
            }
        } else {
            "跨期单据"
        }
        .into();
    }
    for ids in daily.values_mut() {
        ids.sort_by_key(|i| rows[*i].date.clone());
        if ids.len() < 2 {
            continue;
        }
        let intact = ids.windows(2).all(|pair| {
            let (a, b) = (&rows[pair[0]], &rows[pair[1]]);
            a.date < b.date
                && a.conflict.is_empty()
                && b.conflict.is_empty()
                && sequence(&a.sequence)
                    .and_then(|v| v.checked_add(1))
                    .zip(sequence(&b.sequence))
                    .is_some_and(|(x, y)| x == y)
                && amount(&a.balance)
                    .zip(amount(&b.opening))
                    .is_some_and(|(x, y)| x == y)
                && [a, b].iter().all(|r| {
                    r.issues.iter().all(|s| {
                        s.starts_with("原件未到月末")
                            || s.starts_with("未找到唯一的开户行")
                            || s.starts_with("未找到开户行")
                    })
                })
                && (a.matched.is_empty() || b.matched.is_empty() || a.matched == b.matched)
        });
        if !intact {
            for i in ids.iter().copied() {
                let r = &mut rows[i];
                r.month_end = "日结不连续".into();
                hold(r, "请核对日结单序号、账户归属和相邻余额，暂不合并");
            }
            continue;
        }
        let (&last, prior) = ids.split_last().unwrap();
        rows[last].contributors = prior.iter().map(|&i| rows[i].source.clone()).collect();
        for &i in prior {
            rows[i].status = "history".into();
            rows[i].month_end = "历史日结".into();
        }
        rows[last].evidence.push(format!(
            "{} 份日结单序号连续，逐日核对前日结余与次日期初一致",
            ids.len()
        ));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(seq: usize, date: &str, open: &str, close: &str) -> Row {
        Row {
            sequence: seq.to_string(),
            daily: true,
            raw_account: "00001234".into(),
            currency: "EUR".into(),
            date: date.into(),
            opening: open.into(),
            balance: close.into(),
            status: "auto".into(),
            ..Default::default()
        }
    }
    #[test]
    fn latest_day_only_if_continuous() {
        let a = row(43, "2026-11-30", "10.00", "0");
        let b = row(42, "2026-11-27", "-2", "10");
        let mut rows = [a.clone(), b.clone()];
        summarize(&mut rows, "2026-11");
        assert_eq!(rows[1].status, "history");
        assert_eq!(rows[0].status, "auto");
        for bad in [
            row(40, "2026-11-27", "-2", "10"),
            row(42, "2026-11-27", "-2", "9"),
        ] {
            let mut broken = [a.clone(), bad];
            summarize(&mut broken, "2026-11");
            assert!(broken.iter().all(|r| r.status == "pending"));
        }
        let mut mid = [b];
        summarize(&mut mid, "2026-11");
        assert_eq!(mid[0].status, "pending");
        assert_eq!(mid[0].date, "2026-11-27");
    }
}
