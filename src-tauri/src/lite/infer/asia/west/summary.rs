//! Summary layouts. Prefer a named closing / ledger balance, never the
//! "Available Balance" column, holds, or an undated transaction amount.
use super::*;

pub(super) fn boc(pages: &[String], japan: bool) -> Row {
    let mut r = row(
        pages,
        if japan {
            "中国银行（日本）"
        } else {
            "中国银行（马来西亚）"
        },
        "活期账户结单",
        if japan { "zh" } else { "ms" },
        "本期余额 · Balance for the Period",
    );
    let p = &plain(pages);
    r.account = fact(
        &mut r,
        p,
        rx!(r"(?im)Account *No[.]? */ *账号[:：] *([0-9]{6,24})\b"),
        1,
    );
    // Some local statements repeat an English-only account heading on
    // every continuation. Cross-check against the header, never a transaction.
    let repeated = fact(
        &mut r,
        p,
        rx!(r"(?im)^Account *No[.]? */ *Account *No[.]?[:：] *([0-9]{6,24})\b"),
        1,
    );
    if r.account.is_empty() && !repeated.is_empty() {
        r.account = repeated;
        add(&mut r.issues, "账号取自续页页首，请核实与首页一致");
    } else if !repeated.is_empty() && repeated != r.account {
        add(&mut r.issues, "首页与续页账号不一致，请核实页码范围");
    }
    r.company = holder(&mut r, p, rx!(r"(?im)Name/名称[:：] *(.+)$"), 1);
    r.currency = fact(&mut r, p, rx!(r"(?im)Currency/币种[:：] *([A-Z]{3})\b"), 1);
    let start = fact(&mut r, p, rx!(r"起始日期[:：] *(\d{8})\b"), 1);
    let end = fact(&mut r, p, rx!(r"截止日期[:：] *(\d{8})\b"), 1);
    period(&mut r, &start, &end);
    let opening = num(&mut r, p, rx!(r"上期余额[:：] *(\S+)"));
    let credit = num(&mut r, p, rx!(r"贷方发生额合计[:：] *(\S+)"));
    let debit = num(&mut r, p, rx!(r"借方发生额合计[:：] *(\S+)"));
    let closing = num(&mut r, p, rx!(r"本期余额[:：] *(\S+)"));
    totals(&mut r, opening, credit, debit, closing);
    let product = rx!(
        r"(?im)^(?:Current Deposit Corp|Demand Dep Corp [A-Z]{3}|enter saving acc [A-Z]{3}) ([A-Z]{3}) (\S+)$"
    );
    if let Some(c) = product.captures(&p[0]) {
        note(&mut r, 1, &c[0]);
        if c[1] != r.currency || money(&c[2]) != closing {
            add(&mut r.issues, "首页产品余额或币种与本期摘要不一致，请核实");
            add(&mut r.candidates, amount(money(&c[2])));
            r.balance.clear();
        }
    }
    if r.currency == "JPY"
        && [opening, credit, debit, closing]
            .into_iter()
            .flatten()
            .any(|v| v.scale() != 0)
    {
        add(&mut r.issues, "请核实日元整数金额");
    }
    r
}

pub(super) fn igtb(pages: &[String]) -> Row {
    let mut r = row(
        pages,
        "中国银行（马来西亚）",
        "iGTB 交易活动摘要",
        "zh",
        "交易活动摘要中的期末账户结余 · Closing Ledger Balance",
    );
    let p = &plain(pages);
    r.account = fact(&mut r, p, rx!(r"Account No: ([0-9]{6,24})\b"), 1);
    r.company = holder(&mut r, p, rx!(r"(?m)Account Name: (.+)$"), 1);
    r.currency = fact(&mut r, p, rx!(r"Currency: ([A-Z]{3})\b"), 1);
    let start = fact(
        &mut r,
        p,
        rx!(r"Transaction Date-Start Date: (\d{1,2} [A-Za-z]{3} \d{4})"),
        1,
    );
    let end = fact(
        &mut r,
        p,
        rx!(r"Transaction Date-End Date: (\d{1,2} [A-Za-z]{3} \d{4})"),
        1,
    );
    period(&mut r, &start, &end);
    let mut value = |re: &Regex| {
        let currency = fact(&mut r, p, re, 1);
        if currency != r.currency || currency.is_empty() {
            add(&mut r.issues, "摘要金额的币种缺失或与账户不符");
            None
        } else {
            money(&fact(&mut r, p, re, 2))
        }
    };
    let opening = value(rx!(r"Opening Ledger Balance: ([A-Z]{3}) (\S+)"));
    let credit = value(rx!(r"Gross Credit Amount: ([A-Z]{3}) (\S+)"));
    let debit = value(rx!(r"Gross Debit Amount: ([A-Z]{3}) (\S+)"));
    let closing = value(rx!(r"Closing Ledger Balance: ([A-Z]{3}) (\S+)"));
    totals(&mut r, opening, credit, debit, closing);
    if !p[0].contains("Debit/Credit: ALL")
        || !p[0].contains("Minimum Amount: --------")
        || !p[0].contains("Maximum Amount: --------")
    {
        add(
            &mut r.issues,
            "查询可能筛选了借贷方向或金额范围，请核实完整性",
        );
    }
    r
}

pub(super) fn ocbc(pages: &[String]) -> Row {
    let mut r = row(
        pages,
        "OCBC",
        "Daily Statement of Account",
        "en",
        "期间摘要 · Ledger Balance，排除可用余额与冻结款",
    );
    let p = &plain(pages);
    let id = rx!(r"(?i)Account *Number *(\d{6,22}) *- *([A-Z]{3})\b");
    r.account = fact(&mut r, p, id, 1);
    r.currency = fact(&mut r, p, id, 2);
    r.company = holder(&mut r, p, rx!(r"Account *Name (.+?) Ledger *Balance"), 1);
    let op = rx!(r"Opening *Balance (\S+) (\d{1,2}-[A-Za-z]{3}-\d{4})");
    let cl = rx!(r"Ledger *Balance (\S+) (\d{1,2}-[A-Za-z]{3}-\d{4})");
    let start = fact(&mut r, p, op, 2);
    let end = fact(&mut r, p, cl, 2);
    period(&mut r, &start, &end);
    let range = rx!(r"From (\d{1,2} [A-Za-z]{3} \d{4}) To (\d{1,2} [A-Za-z]{3} \d{4})");
    if day(&fact(&mut r, p, range, 1)) != day(&start)
        || day(&fact(&mut r, p, range, 2)) != day(&end)
    {
        add(&mut r.issues, "页首期间与账面余额日期不一致，请核实");
    }
    let opening = num(&mut r, p, op);
    let credit = num(&mut r, p, rx!(r"Credits *\d+ *Amount (\S+)"));
    let debit = num(&mut r, p, rx!(r"Debits *\d+ *Amount (\S+)"));
    let closing = num(&mut r, p, cl);
    totals(&mut r, opening, credit, debit, closing);
    r
}

pub(super) fn mufg(pages: &[String]) -> Row {
    let mut r = row(
        pages,
        "三菱UFJ银行",
        "BizSTATION 全明细",
        "ja",
        "取引後残高 · 全明细期末余额，日期取照会期間终日",
    );
    let p = &plain(pages);
    let id = rx!(r"(?m)照会口座 .+? (?:普通|当座|貯蓄) ([0-9]{5,10}) (.+)$");
    r.account = fact(&mut r, p, id, 1);
    r.company = holder(&mut r, p, id, 2);
    let range = rx!(r"照会期間 (\d{4}\.\d{1,2}\.\d{1,2}) *[～〜~] *(\d{4}\.\d{1,2}\.\d{1,2})");
    let start = fact(&mut r, p, range, 1);
    let end = fact(&mut r, p, range, 2);
    period(&mut r, &start, &end);
    let opening = num(&mut r, p, rx!(r"取引前残高 (\S+) 円"));
    let credit = num(&mut r, p, rx!(r"入金 \d+ 件 (\S+) 円"));
    let debit = num(&mut r, p, rx!(r"支払 \d+ 件 (\S+) 円"));
    let closing = num(&mut r, p, rx!(r"取引後残高 (\S+) 円"));
    if opening.is_some() || closing.is_some() {
        r.currency = "JPY".into()
    }
    if !p[0].contains("全明細")
        || [opening, credit, debit, closing]
            .into_iter()
            .flatten()
            .any(|x| x.scale() != 0)
    {
        add(&mut r.issues, "请核实全明细及日元整数金额");
    }
    totals(&mut r, opening, credit, debit, closing);
    r
}

pub(super) fn mizuho(pages: &[String]) -> Row {
    let mut r = row(
        pages,
        "Mizuho Bank",
        "Single Account Statements Summary",
        "en",
        "账期内最后 Close · 核对各日 Open 与上一日 Close 的衔接",
    );
    let p = &plain(pages);
    // The institution can be printed only as a graphical logo. The report
    // code is a layout hint, not a confirmation of the issuer.
    if !p[0]
        .lines()
        .take(3)
        .any(|l| l.to_uppercase().contains("MIZUHO"))
    {
        r.account_issue = "仅从报表版式推测开户行，请对照银行标志确认".into();
        add(&mut r.issues, r.account_issue.clone());
    }
    r.account = fact(&mut r, p, rx!(r"Account *No[.]?: *(\d{6,22})\b"), 1);
    r.company = holder(&mut r, p, rx!(r"(?m)Registered *Account *Name: *(.+)$"), 1);
    r.currency = fact(&mut r, p, rx!(r"Currency: *([A-Z]{3})\b"), 1);
    let range = rx!(r"From *(\d{2}/\d{2}/\d{4}) *- *To *(\d{2}/\d{2}/\d{4})");
    let start = fact(&mut r, p, range, 1);
    let end = fact(&mut r, p, range, 2);
    period(&mut r, &start, &end);
    let mut first = None;
    let mut last = None;
    let mut prev_day = None;
    let mut active = None;
    let mut ok = true;
    let (first_day, last_day) = (day(&start), day(&end));
    let mut last_line = None;
    for (i, page) in p.iter().enumerate() {
        if !rx!(r"Page: *(\d+)/(\d+)")
            .captures(page)
            .is_some_and(|c| c[1].parse() == Ok(i + 1) && c[2].parse() == Ok(p.len()))
        {
            ok = false;
        }
        for line in page.lines() {
            let Some(c) = rx!(r"^(\d{2}/\d{2}/\d{4}) (Open|Close) (\S+)$").captures(line) else {
                continue;
            };
            let (Some(d), Some(value)) = (day(&c[1]), money(&c[3])) else {
                ok = false;
                continue;
            };
            if Some(d) < first_day || Some(d) > last_day {
                ok = false;
            }
            if &c[2] == "Open" {
                if active.is_some()
                    || prev_day.is_some_and(|date| d <= date)
                    || last.is_some_and(|v| value != v)
                {
                    ok = false;
                }
                active = Some(d);
                if first.is_none() {
                    first = Some(value);
                    note(&mut r, i + 1, line)
                }
            } else {
                if active.take() != Some(d) {
                    ok = false
                }
                prev_day = Some(d);
                last = Some(value);
                last_line = Some((i + 1, line));
            }
        }
    }
    if let Some((i, line)) = last_line {
        note(&mut r, i, line)
    }
    if !ok || active.is_some() {
        add(&mut r.issues, "日结页码、日期或相邻余额不衔接，请核实");
    }
    let credit = num(&mut r, p, rx!(r"Credit *Total *Amount *= *(\S+)"));
    let debit = num(&mut r, p, rx!(r"Debit *Total *Amount *= *(\S+)"));
    totals(&mut r, first, credit, debit, last);
    r
}
