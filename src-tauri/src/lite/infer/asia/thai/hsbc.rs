use super::*;
pub(super) fn hsbc_table<'a>(h: &[&str], lines: impl Iterator<Item = &'a str>) -> Option<Vec<Row>> {
    let (a, b, c, f, v, n) = (
        col(h, "Account number")?,
        col(h, "BIC")?,
        col(h, "Currency")?,
        col(h, "Closing ledger brought forward from")?,
        col(h, "Closing ledger balance")?,
        col(h, "Account name")?,
    );
    let mut groups = BTreeMap::new();
    for line in lines {
        let cells = line.split('\t').map(str::trim).collect::<Vec<_>>();
        if !matches!(cells.get(b), Some(&"HSBCTHBK") | Some(&"HSBCTHBKXXX")) {
            return None;
        }
        let id = account(cells.get(a)?);
        let ccy = *cells.get(c)?;
        let at = *cells.get(f)?;
        let day = date(at);
        let val = *cells.get(v)?;
        let closing = amount(val);
        let company = *cells.get(n)?;
        let key = (id.clone(), ccy, at);
        let r = groups.entry(key).or_insert_with(|| {
            let mut r = base(
                "HSBC",
                "hsbc-ledger-xlsx",
                "汇丰 · 账户流水工作表",
                "取 Closing ledger balance 和同列组结转日期，排除当前及可用余额",
                1,
            );
            r.account = id;
            r.currency = ccy.into();
            r.company = company.into();
            note(
                &mut r,
                &format!(
                    "BIC {} · Account number {} · Currency {}",
                    cells[b], cells[a], ccy
                ),
            );
            note(&mut r, &format!("{} {val} · {} {at}", h[v], h[f]));
            close(&mut r, day, closing);
            if !rx!(r"^[A-Z]{3}$").is_match(ccy) {
                r.currency.clear();
                add(&mut r.issues, "请核实币种")
            }
            r
        });
        if closing != amount(&r.balance) || r.company != company {
            add(&mut r.candidates, text(closing));
            add(&mut r.issues, "同一账户本期各行的期末余额或户名不一致");
            r.balance.clear();
            r.proof.closing.clear();
            note(r, &format!("{} {val} · {} {at}", h[v], h[f]));
        }
    }
    Some(groups.into_values().collect())
}

// HSBC's header may describe a later query date. Rebuild the in-range
// ledger, in reverse display order, and compare each leg with its balance.
pub(super) fn hsbc_pdf(pages: &[String]) -> Row {
    let p = &pages[0];
    let mut r = base(
        "HSBC",
        "hsbc-range",
        "汇丰 · 指定期间流水",
        "按指定期间内最近的 Balance as at close，逐笔核对至最早期初，不采用打印日余额",
        1,
    );
    r.end_page = pages.len();
    r.account = account(value(rx!(r"(?m)^Account number\s+([0-9-]+)\b"), p));
    r.currency = value(rx!(r"(?m)^Currency\s+([A-Z]{3})\b"), p).into();
    r.company = value(rx!(r"(?m)^Account name +(.+?) +Closing ledger balance"), p)
        .trim()
        .into();
    labelled(
        &mut r,
        p,
        &[
            "Specified date range",
            "Currency",
            "BIC ",
            "Account number ",
        ],
    );
    let interval =
        rx!(r"Specified date range +(\d{1,2} [A-Za-z]{3} \d{4}) to (\d{1,2} [A-Za-z]{3} \d{4})")
            .captures(p)
            .and_then(|c| date(&c[1]).zip(date(&c[2])));
    let mut valid = interval.is_some_and(|(a, b)| a <= b);
    let mut prior = None;
    let mut first = None;
    let mut previous_date = None;
    let mut open_day = None;
    let mut debit = Some(Decimal::ZERO);
    let mut credit = Some(Decimal::ZERO);
    let mut tx = 0;
    for (index, page) in pages.iter().enumerate() {
        let footer = rx!(r"Account number +([0-9-]+) +Page +(\d+) +of +(\d+)").captures(page);
        valid &= footer.is_some_and(|c| {
            c[1] == r.account && c[2].parse() == Ok(index + 1) && c[3].parse() == Ok(pages.len())
        });
        for line in page.lines() {
            if let Some(c)=rx!(r"^Balance (as at close|brought forward) +(\d{1,2} [A-Za-z]{3} \d{4}) +(\S+)\s*$").captures(line){
                let day=date(&c[2]);
                let x=amount(&c[3]);
                valid &= day.zip(interval).is_some_and(|(d,(a,b))|a<=d&&d<=b)&&x.is_some();
                if &c[1]=="as at close" {
                    valid &= open_day.is_none() && previous_date.is_none_or(|last|last>day);
                    if first.is_none() {
                        first=x;prior=x;
                        note(&mut r,line);
                    }
                    open_day=day;
                } else {
                    valid &= day==open_day;
                    previous_date=Some(day);
                    open_day=None;
                }
                valid &= prior==x;
            } else if let Some(c)=rx!(r"\d{1,2} [A-Za-z]{3} \d{4} +([+-]?[\d,.]+) +([+-]?[\d,.]+) +\d{2}:\d{2} +(\d{1,2} [A-Za-z]{3} \d{4})\s*$").captures(line){
                let delta=amount(&c[1]);
                valid &= open_day.is_some()&&date(&c[3])==open_day&&prior==amount(&c[2]);
                prior=prior.zip(delta).and_then(|(a,b)|a.checked_sub(b));
                if let Some(v)=delta{
                    if v<Decimal::ZERO {debit=debit.and_then(|a|a.checked_sub(v))}
                    else {credit=credit.and_then(|a|a.checked_add(v))}
                }
                tx+=1;
            } else if line.starts_with("Balance ") || rx!(r"\d{2}:\d{2} +\d{1,2} [A-Za-z]{3} \d{4}$").is_match(line) {
                valid=false;
            }
        }
    }
    if let Some(line) = pages
        .iter()
        .rev()
        .flat_map(|p| p.lines().rev())
        .find(|l| l.starts_with("Balance brought forward "))
    {
        note(&mut r, line)
    }
    close(&mut r, interval.map(|(_, b)| b), first);
    if valid && open_day.is_none() && tx > 0 {
        check(&mut r, prior, credit, debit);
        if !r.balance.is_empty() {
            r.proof.verification = format!("已核对 {tx} 笔流水、每日收支和余额衔接");
        }
    } else {
        add(
            &mut r.issues,
            "期间、页码或逐笔余额未完整衔接，请确认账期和末次日结",
        );
    }
    r
}
