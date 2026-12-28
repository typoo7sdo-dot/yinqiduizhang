//! Statement activity rather than a dated ledger summary. Every dated movement
//! participates in the chain. Query time and available balances never win.
use super::*;

#[derive(Default)]
struct Flow {
    previous: Option<Decimal>,
    credit: Decimal,
    debit: Decimal,
    count: usize,
}
impl Flow {
    fn next(&mut self, c: Decimal, d: Decimal, b: Decimal) -> bool {
        if c < Decimal::ZERO
            || d < Decimal::ZERO
            || self
                .previous
                .is_some_and(|p| p.checked_add(c).and_then(|v| v.checked_sub(d)) != Some(b))
        {
            return false;
        }
        let (Some(credit), Some(debit)) = (self.credit.checked_add(c), self.debit.checked_add(d))
        else {
            return false;
        };
        self.credit = credit;
        self.debit = debit;
        self.previous = Some(b);
        self.count += 1;
        true
    }
    // Some PDF readers flatten the debit/credit columns. Derive direction
    // only when the change in running balance exactly equals the printed movement.
    fn movement(&mut self, movement: Decimal, b: Decimal) -> bool {
        let Some(prev) = self.previous else {
            return false;
        };
        if b < prev {
            self.next(Decimal::ZERO, movement, b)
        } else {
            self.next(movement, Decimal::ZERO, b)
        }
    }
}

pub(super) fn uob(pages: &[String]) -> Row {
    let mut r = row(
        pages,
        "UOB",
        "Account Activities",
        "en",
        "按 Statement Date 升序核对期间流水，取期间最后一笔 Ledger Balance",
    );
    let pages = &plain(pages);
    let id = rx!(r"(?m)^Account Ledger Balance\n([0-9]{6,22}) [^\n]+ ([A-Z]{3}) (\S+)$");
    r.account = fact(&mut r, pages, id, 1);
    r.currency = fact(&mut r, pages, id, 2);
    let instant = money(&fact(&mut r, pages, id, 3));
    r.company = holder(
        &mut r,
        pages,
        rx!(r"(?m)^Company Available Balance\n([^\n]+) [A-Z]{3} [0-9,.-]+$"),
        1,
    );
    let range = rx!(r"Withdrawal and Deposit (\d{2}/\d{2}/\d{4}) - (\d{2}/\d{2}/\d{4})");
    let start = fact(&mut r, pages, range, 1);
    let end = fact(&mut r, pages, range, 2);
    period(&mut r, &start, &end);
    let count = fact(&mut r, pages, rx!(r"(?im)^([0-9]+) record(?:s|\(s\)) "), 1)
        .parse::<usize>()
        .ok();
    if count == Some(0) && pages[0].contains("No Records Found") {
        close(&mut r, instant);
        r.proof.balance_basis = "当期无交易 · 页首 Ledger Balance 仅作候选".into();
        r.proof.verification = "页首余额未注明所属日期，无法由当期流水验证".into();
        add(
            &mut r.issues,
            "账期无交易，请核实页首账面余额是否属于查询期末",
        );
        return r;
    }
    let mut flow = Flow::default();
    let mut ok = true;
    let mut last_day = None;
    let mut last_line = None;
    let mut final_total = None;
    let mut observed = 0;
    let (start_date, end_date) = (day(&start), day(&end));
    let mut has_column = false;
    for (i, p) in pages.iter().enumerate() {
        if !rx!(r"(?m)^(\d+) of (\d+)$")
            .captures(p)
            .is_some_and(|c| c[1].parse() == Ok(i + 1) && c[2].parse() == Ok(pages.len()))
        {
            ok = false;
        }
        for c in rx!(r"Ledger Balance\(([A-Z]{3})\)").captures_iter(p) {
            has_column = true;
            if c[1] != r.currency {
                ok = false;
            }
        }
        for line in p.lines() {
            let Some(c)=rx!(r"^(\d{2}/\d{2}/\d{4}) (?:.* )?(-?[0-9,]+\.\d{2}) (-?[0-9,]+\.\d{2}) (-?[0-9,]+\.\d{2})$").captures(line) else {continue};
            observed += 1;
            let (Some(d), Some(incoming), Some(outgoing), Some(balance)) =
                (day(&c[1]), money(&c[2]), money(&c[3]), money(&c[4]))
            else {
                ok = false;
                continue;
            };
            if Some(d) < start_date
                || Some(d) > end_date
                || Some(d) < last_day
                || !flow.next(incoming, outgoing, balance)
            {
                ok = false;
            }
            last_day = Some(d);
            last_line = Some((i + 1, line, balance));
        }
        if let Some(c) =
            rx!(r"(?m)^Total Deposits\(([A-Z]{3})\) Total Withdrawals\(([A-Z]{3})\)\n(\S+) (\S+)$")
                .captures(p)
        {
            if final_total.is_some() || c[1] != r.currency || c[2] != r.currency {
                ok = false;
            }
            final_total = Some((money(&c[3]), money(&c[4])));
            note(&mut r, i + 1, &c[0]);
        }
    }
    if let Some((i, line, b)) = last_line {
        note(&mut r, i, line);
        close(&mut r, Some(b));
        if instant.is_some_and(|v| v != b) {
            r.proof
                .balance_basis
                .push_str("。页首余额未标明账期，与期间末笔不同，未采用页首金额");
        }
    }
    if let Some((cr, dr)) = final_total {
        r.proof.credit = amount(cr);
        r.proof.debit = amount(dr);
    }
    if ok
        && has_column
        && observed > 0
        && count == Some(observed)
        && final_total == Some((Some(flow.credit), Some(flow.debit)))
    {
        r.proof.verification =
            format!("已核对 {observed} 笔交易、相邻余额及收支合计。未列期初，未作期初复算");
    } else {
        r.balance.clear();
        r.proof.verification = "页码、笔数、币种、顺序、相邻余额或收支合计未通过全部核验".into();
        add(
            &mut r.issues,
            "未能核实流水完整性与连续性，请检查期间末笔账面余额",
        );
    }
    r
}

pub(super) fn rhb(pages: &[String]) -> Row {
    let mut r = row(
        pages,
        "RHB",
        "Reflex 交易查询",
        "en",
        "查询期内最后一笔流水余额 · 仅作候选",
    );
    let pages = &plain(pages);
    r.account = fact(&mut r, pages, rx!(r"Account Number\n([0-9]{6,22}) /"), 1);
    let range = rx!(r"From To\n(\d{2}-\d{2}-\d{4}) (\d{2}-\d{2}-\d{4})");
    let start = fact(&mut r, pages, range, 1);
    let end = fact(&mut r, pages, range, 2);
    period(&mut r, &start, &end);
    let opening = num(&mut r, pages, rx!(r"OPENING (\S+)\nBALANCE"));
    let mut flow = Flow {
        previous: opening,
        ..Default::default()
    };
    let mut last = None;
    let mut ok = pages.len() == 1 && pages[0].contains("View Page 1 of 1");
    for (i, p) in pages.iter().enumerate() {
        for line in p.lines() {
            let Some(c) = rx!(r"^\d{2}-\d{2}-(?:\d{4})? .* ([\d,]+\.\d{2}) (-?[\d,]+\.\d{2})$")
                .captures(line)
            else {
                continue;
            };
            let (Some(change), Some(balance)) = (money(&c[1]), money(&c[2])) else {
                ok = false;
                continue;
            };
            ok &= flow.movement(change, balance);
            last = Some((i + 1, line, balance));
        }
    }
    if let Some((p, line, b)) = last {
        note(&mut r, p, line);
        if ok {
            totals(
                &mut r,
                opening,
                Some(flow.credit),
                Some(flow.debit),
                Some(b),
            );
            r.proof.verification = format!(
                "{} 笔余额变动与单笔金额一致，收支方向由相邻余额推算",
                flow.count
            );
        } else {
            add(&mut r.candidates, b.to_string());
        }
    }
    add(
        &mut r.issues,
        "仅有交易流水，未明确标记期末，请核实账期及末笔余额",
    );
    r
}

/// Some Singapore statements straddle a month end: opening balance on the
/// preceding month end, a complete month, then the first day of another month.
/// Preserve the printed cut-off in evidence. A monthly slice is a *candidate*
/// only after independently checking both the whole statement and the slice.
pub(super) fn hsbc(pages: &[String], month: &str) -> Row {
    let mut r = row(
        pages,
        "HSBC",
        "新加坡 Account Statement",
        "en",
        "AS AT · 整单结余",
    );
    let pages = &plain(pages);
    r.account = fact(
        &mut r,
        pages,
        rx!(r"Account Number ([0-9]{3}-[0-9]{6}-[0-9]{3})\b"),
        1,
    );
    r.currency = fact(&mut r, pages, rx!(r"(?m)^Currency ([A-Z]{3})$"), 1);
    // The printed details block can include a company line before its
    // address. Do not take payees or transfer descriptions as the holder.
    r.company = holder(
        &mut r,
        &pages[..1],
        rx!(r"(?im)^Account Details\n([^\n]{2,150} (?:LTD\.?|LIMITED|LLP|PTE\.? LTD\.?))$"),
        1,
    );
    let issue = day(&fact(
        &mut r,
        pages,
        rx!(r"Statement Date (\d{2}[A-Z]{3}\d{4})"),
        1,
    ));
    let brought = rx!(r"(?m)^(\d{2}[A-Z]{3}\d{4}) BALANCE BROUGHT FORWARD (\S+)$");
    let start = day(&fact(&mut r, pages, brought, 1));
    let opening = money(&fact(&mut r, pages, brought, 2));
    let withdrawn = rx!(r"WITHDRAWALS ([0-9,.]+)(?:DR)? AS AT (\d{2}[A-Z]{3}\d{4})");
    let end = day(&fact(&mut r, pages, withdrawn, 2));
    let debit = num(&mut r, pages, withdrawn);
    let deposited = rx!(r"DEPOSITS ([0-9,.]+) BALANCE CARRIED FORWARD (\S+)");
    let credit = num(&mut r, pages, deposited);
    let closing = money(&fact(&mut r, pages, deposited, 2));
    if let Some(d) = end {
        r.date = d.to_string();
    }
    if end.is_none()
        || issue != end
        || start.is_none()
        || start >= end
        || !pages.last().is_some_and(|s| s.contains("END OF STATEMENT"))
    {
        add(&mut r.issues, "请核实出单日、余额日及完整页码");
    }
    let mut ok = true;
    let mut tx_day = None;
    let mut flow = Flow {
        previous: opening,
        ..Default::default()
    };
    let mut selected = None;
    for (i, p) in pages.iter().enumerate() {
        if !rx!(r"Page (\d+) of (\d+)")
            .captures(p)
            .is_some_and(|c| c[1].parse() == Ok(i + 1) && c[2].parse() == Ok(pages.len()))
        {
            ok = false;
        }
        let mut active = false;
        for line in p.lines() {
            if line.contains("BALANCE BROUGHT FORWARD") {
                active = true;
                if line.split_whitespace().last().and_then(money) != flow.previous {
                    ok = false
                }
                continue;
            }
            if line.contains("BALANCE CARRIED FORWARD") {
                if line.split_whitespace().last().and_then(money) != flow.previous {
                    ok = false
                }
                active = false;
                continue;
            }
            if !active {
                continue;
            }
            // A fee description may include "01... TO 31...". Only a REF
            // marker in a date column advances the posting date.
            if let Some(c) = rx!(r"^(\d{2}[A-Z]{3}\d{4}) REF\b").captures(line) {
                let current = day(&c[1]);
                if current < tx_day || current <= start || current > end {
                    ok = false
                }
                tx_day = current;
            }
            if let Some(c) =
                rx!(r"(?:^| )([0-9,]+\.\d{2}) (-?[0-9,]+\.\d{2}(?:DR)?)$").captures(line)
            {
                let (Some(n), Some(b), Some(d)) = (money(&c[1]), money(&c[2]), tx_day) else {
                    ok = false;
                    continue;
                };
                if !flow.movement(n, b) {
                    ok = false
                }
                if Some(d) < end {
                    selected = Some((i + 1, line, d, b, flow.credit, flow.debit));
                }
            }
        }
    }
    ok &= Some(flow.credit) == credit && Some(flow.debit) == debit && flow.previous == closing;
    if !ok {
        add(
            &mut r.issues,
            "流水、相邻页结转或整单汇总不衔接，请核对完整原件",
        );
    }
    if let (Some(a), Some(z)) = (start, end) {
        if z.day() == 1
            && ok
            && issue == end
            && z.pred_opt()
                .is_some_and(|d| d.format("%Y-%m").to_string() == month)
            && a.succ_opt().is_some_and(|d| {
                d.day() == 1 && d.checked_add_months(chrono::Months::new(1)) == Some(z)
            })
        {
            if let Some((i, line, d, b, c, dr)) = selected {
                note(&mut r, i, line);
                r.date = z.pred_opt().unwrap().to_string();
                totals(&mut r, opening, Some(c), Some(dr), Some(b));
                r.proof.balance_basis = format!(
                    "按原件跨月区间截取月末候选，最后交易日 {d}。原件结余日 {z}，整单余额 {}",
                    amount(closing)
                );
                r.proof.verification =
                    "整单流水及收支合计已核对。月内收支按逐笔变动汇总，未计入次月交易".into();
                add(
                    &mut r.issues,
                    "原件结余日为次月首日，已提取上月末候选，请确认所需账期和余额",
                );
                return r;
            }
        }
    }
    totals(&mut r, opening, credit, debit, closing);
    if end.is_some_and(|d| d.succ_opt().is_none_or(|n| n.day() != 1)) {
        add(&mut r.issues, "原件结余日不是自然月末，请确认账期及余额");
    }
    r
}
