//! Continental statement layouts. Each daily close belongs to its own
//! account and date. Never use the physical order of the pages for recency.
use super::*;

fn tail(s: &str) -> Option<Decimal> {
    money(s.split_whitespace().last()?)
}
fn field<'a>(s: &'a str, label: &str) -> Option<&'a str> {
    s.split_once(label)?
        .1
        .trim_start_matches([':', ' '])
        .split_whitespace()
        .next()
}
fn after(s: &str, label: &str) -> Option<Decimal> {
    field(s, label).and_then(money)
}
fn valid_header(s: &str) -> bool {
    compact(s).starts_with("STARTDATUMENDDATUMSUMMESOLLSUMMEHABENSTARTSALDOENDSALDOWÄHRUNG")
}

pub(super) fn german(pages: &[String]) -> Vec<Row> {
    let mut entries = vec![];
    let mut current: Option<(Row, Option<Decimal>)> = None;
    for (i, p) in pages.iter().enumerate() {
        let lines = lines(p);
        let label = lines.iter().position(|l| compact(l) == "BANKKONTOINHABER");
        let account_line = lines
            .iter()
            .find(|s| s.contains("Kontonummer"))
            .copied()
            .unwrap_or_default();
        let local = field(account_line, "Kontonummer").unwrap_or_default();
        if let Some(header) = lines.iter().position(|s| valid_header(s)) {
            if let Some(old) = current.take() {
                entries.push(old)
            }
            let owner = label
                .and_then(|j| lines.get(j + 1))
                .map(|l| columns(l))
                .unwrap_or_default();
            let mut r = new(
                "DE · Kontoauszüge",
                owner.first().copied().unwrap_or_default(),
                i + 1,
                i + 1,
            );
            r.company = owner.get(1).copied().unwrap_or_default().into();
            let alternate = lines
                .iter()
                .find(|l| l.starts_with("BIC") && l.contains("IBAN"))
                .and_then(|l| iban(l));
            if alternate.as_ref().is_some_and(|v| !v.ends_with(local)) {
                add(&mut r.issues, "本地账号与 IBAN 不一致，请核实")
            }
            account(&mut r, local, alternate);
            note(&mut r, account_line);
            let mut opening = None;
            if let Some(values) = lines.get(header + 1) {
                note(&mut r, lines[header]);
                note(&mut r, values);
                if let [_, last, debit, credit, start, end, code] =
                    values.split_whitespace().collect::<Vec<_>>().as_slice()
                {
                    r.currency = bank::currency(code).unwrap_or_default().into();
                    balance(&mut r, date(last), money(end));
                    opening = money(start);
                    verify(&mut r, opening, money(debit), money(credit));
                }
            }
            current = Some((r, opening));
        }
        if let Some((r, _)) = current.as_mut() {
            r.end_page = i + 1;
            if !local.is_empty() && r.account != local {
                add(&mut r.issues, "续页账号不符，请核对账户与页码")
            }
            for s in lines.iter().filter(|s| s.starts_with("Endsaldo vom ")) {
                note(r, s);
                if let [_, _, day, n, code] = s.split_whitespace().collect::<Vec<_>>().as_slice() {
                    if let (Some(day), Some(n)) = (date(day), money(n)) {
                        if r.date != day.to_string() || r.currency != *code {
                            add(&mut r.issues, "摘要与末页的日期或币种不符");
                        }
                        corroborate(r, n)
                    }
                }
            }
        }
    }
    if let Some(last) = current {
        entries.push(last)
    }
    latest(entries)
}

pub(super) fn camt(pages: &[String]) -> Vec<Row> {
    let mut days = vec![];
    let mut opening = None;
    let mut start = 1;
    let mut from = String::new();
    for (j, p) in pages.iter().enumerate() {
        let ls = lines(p);
        let header = ls
            .iter()
            .take(10)
            .find(|s| s.starts_with("DE") && iban(s).is_some())
            .copied()
            .unwrap_or_default();
        let alternate = iban(header);
        let english = ls
            .iter()
            .take(4)
            .any(|s| s.starts_with("Electronic Account Statement"));
        let meta = ls.iter().take(9).find_map(|s| {
            let mut words = s.split_whitespace().filter(|v| *v != "|");
            let (id, code, bic) = (words.next()?, words.next()?, words.next()?);
            if !acct(id).is_empty()
                && bank::currency(code) == Some(code)
                && matches!(bic.len(), 8 | 11)
            {
                Some((id, code, bic, *s))
            } else {
                None
            }
        });
        let (local, code, bic, info) = meta.unwrap_or_default();
        let mut debit = None;
        let mut credit = None;
        for (n, s) in ls.iter().enumerate() {
            let next = ls.get(n + 1).copied().unwrap_or_default();
            let value = next.split_whitespace().next().and_then(money);
            if s.starts_with("Startsaldo vom ") || s.starts_with("Opening balance as per ") {
                opening = value;
                from = local.into();
                start = j + 1;
            } else if matches!(*s, "Summe Soll" | "Sum of debit transactions") {
                debit = value
            } else if matches!(*s, "Summe Haben" | "Sum of credit transactions") {
                credit = value
            } else if s.starts_with("Schlusssaldo vom ") || s.starts_with("Closing balance as per ")
            {
                let bank = if bic.starts_with("COBADEFF") {
                    "Commerzbank"
                } else {
                    ""
                };
                let mut r = new(
                    if english { "EN · CAMT" } else { "DE · CAMT" },
                    bank,
                    start,
                    j + 1,
                );
                if alternate.as_ref().is_some_and(|v| !v.ends_with(local)) || from != local {
                    add(&mut r.issues, "账号、IBAN 或起止页账户不符")
                }
                account(&mut r, local, alternate.clone());
                r.currency = code.into();
                note(&mut r, header);
                note(&mut r, info);
                note(&mut r, &format!("第 {} 页 · {s} {next}", j + 1));
                // A non-ambiguous date in a CAMT English header establishes
                // the month/day order for all columns of this statement.
                let mdy = rx!(r"\b\d\d/(?:1[3-9]|[23]\d)/\d{4}\b").is_match(header);
                let dmy = rx!(r"\b(?:1[3-9]|[23]\d)/\d\d/\d{4}\b").is_match(header);
                let day = bank::dates(s, english && !dmy).first().map(|v| v.day);
                if english
                    && rx!(r"\b(?:0[1-9]|1[0-2])/(?:0[1-9]|1[0-2])/[0-9]{4}\b").is_match(s)
                    && mdy == dmy
                {
                    add(&mut r.issues, "月、日先后不明确，请核实日期");
                }
                let through = if english { " to " } else { " bis " };
                if let Some((_, end)) = header.split_once(through) {
                    if bank::dates(end, english && !dmy)
                        .first()
                        .map(|date| date.day)
                        != day
                    {
                        add(&mut r.issues, "账期与期末余额日期不一致，请核实");
                    }
                }
                if !next.ends_with(code) {
                    add(&mut r.issues, "余额行币种与账户币种不符")
                }
                balance(&mut r, day, value);
                verify(&mut r, opening, debit, credit);
                days.push((r, opening.take()));
                start = j + 2;
                from.clear();
            }
        }
    }
    let mut rows = latest(days);
    if opening.is_some() {
        for r in &mut rows {
            add(&mut r.issues, "存在缺少结尾的日结单，请核对原件")
        }
    }
    rows
}

/// db-direct repeats the issuer on continuation pages but not necessarily
/// the account number. Keep unlabelled continuations inside the same day.
pub(super) fn db(pages: &[String]) -> Vec<Row> {
    let mut days = vec![];
    let mut starts: Vec<_> = pages
        .iter()
        .enumerate()
        .filter_map(|(j, p)| {
            (j == 0
                || p.lines()
                    .take(9)
                    .any(|l| l.trim().starts_with("Kontonummer:")))
            .then_some(j)
        })
        .collect();
    starts.push(pages.len());
    for w in starts.windows(2) {
        let ls: Vec<_> = pages[w[0]..w[1]].iter().flat_map(|p| lines(p)).collect();
        let get = |s: &str| {
            ls.iter()
                .take(9)
                .find(|l| l.starts_with(s))
                .copied()
                .unwrap_or_default()
        };
        let info = get("Kontonummer:");
        let acct = field(info, "Kontonummer").unwrap_or_default();
        let refline = get("IBAN:");
        let day = field(refline, "Auszugsdatum").and_then(date);
        let closings: Vec<_> = ls
            .iter()
            .filter(|s| s.starts_with("Abschluss-Saldo:"))
            .collect();
        let end = closings.last().copied().copied().unwrap_or_default();
        let mut r = new("DE · Tagesauszug", "Deutsche Bank", w[0] + 1, w[1]);
        account(&mut r, acct, iban(refline));
        r.company = get("Kontobezeichnung")
            .split_once("Firmenname:")
            .map(|(_, s)| plain(s))
            .unwrap_or_default();
        r.currency = field(get("Währung:"), "Währung")
            .and_then(bank::currency)
            .unwrap_or_default()
            .into();
        let opening = ls
            .iter()
            .rev()
            .find(|s| s.starts_with("Eröffnungssaldo:"))
            .and_then(|l| tail(l));
        let debit = ls
            .iter()
            .find(|s| s.starts_with("Summe Belastungen"))
            .and_then(|l| tail(l));
        let credit = ls
            .iter()
            .find(|s| s.starts_with("Summe Gutschriften"))
            .and_then(|l| tail(l));
        note(&mut r, info);
        note(&mut r, refline);
        note(&mut r, &format!("第 {} 页 · {end}", w[1]));
        balance(&mut r, day, tail(end));
        for n in closings.iter().filter_map(|v| tail(v)) {
            corroborate(&mut r, n)
        }
        verify(&mut r, opening, debit, credit);
        days.push((r, opening));
    }
    latest(days)
}

pub(super) fn austria(pages: &[String]) -> Vec<Row> {
    let mut days = vec![];
    for (j, p) in pages.iter().enumerate() {
        let mut ls = lines(p);
        ls.truncate(25);
        let get = |label: &str| {
            ls.iter()
                .find(|s| s.contains(label))
                .copied()
                .unwrap_or_default()
        };
        let dt = get("Auszugsdatum");
        if dt.is_empty() || dt.starts_with("Letztes") {
            continue;
        }
        let current = get("Aktueller Saldo");
        let loc = get("Kontonummer");
        let bankline = ls
            .iter()
            .find(|s| s.starts_with("Konto ") && s.contains("Bank"))
            .copied()
            .unwrap_or_default();
        let mut r = new(
            "AT · Kontoauszug",
            bankline
                .split_once("Bank ")
                .map(|(_, s)| s.trim())
                .unwrap_or_default(),
            j + 1,
            j + 1,
        );
        let local = field(loc, "Kontonummer").unwrap_or_default();
        let mut owner = bankline
            .trim_start_matches("Konto ")
            .split("    Bank ")
            .next()
            .unwrap_or_default()
            .trim()
            .to_string();
        if let Some(i) = ls.iter().position(|s| *s == bankline) {
            if let Some(s) = ls.get(i + 1).and_then(|s| s.strip_suffix(local)) {
                if !s.trim().is_empty() {
                    owner = format!("{owner} {}", s.trim());
                }
            }
        }
        if !owner.contains("    ") {
            r.company = owner;
        }
        account(&mut r, local, iban(get("IBAN ")));
        r.currency = field(get("Währung"), "Währung")
            .and_then(bank::currency)
            .unwrap_or_default()
            .into();
        let day = field(dt, "Auszugsdatum").and_then(date);
        let opening = after(get("Vorheriger Saldo"), "Vorheriger Saldo");
        let dr = after(get("Gesamt Soll"), "Gesamt Soll");
        let cr = after(get("Gesamt Haben"), "Gesamt Haben");
        note(&mut r, loc);
        note(&mut r, dt);
        note(&mut r, current);
        balance(&mut r, day, after(current, "Aktueller Saldo"));
        verify(&mut r, opening, dr, cr);
        days.push((r, opening))
    }
    latest(days)
}

pub(super) fn index(pages: &[String]) -> Vec<Row> {
    let mut days = vec![];
    for (i, p) in pages.iter().enumerate() {
        let ls = lines(p);
        for a in ls.windows(3) {
            let Some(alt) = iban(a[2]) else { continue };
            let words: Vec<_> = a[0].split_whitespace().collect();
            let [owner @ .., _, value, code, end] = words.as_slice() else {
                continue;
            };
            let (Some(n), Some(day), Some(curr)) = (money(value), date(end), bank::currency(code))
            else {
                continue;
            };
            let local = acct(a[1]);
            if local.is_empty() {
                continue;
            }
            // BKS's printed domestic bank code occurs in positions 5–9
            // of an Austrian IBAN. Use only checksum-validated numbers.
            let bank = if alt.get(..2) == Some("AT") && alt.get(4..9) == Some("17000") {
                "BKS BANK AG"
            } else {
                ""
            };
            let mut r = new("AT · Kontoauszüge", bank, i + 1, i + 1);
            r.currency = curr.into();
            r.company = owner.join(" ");
            if !alt.ends_with(&local) {
                add(&mut r.issues, "本地账号与 IBAN 不一致，请核实")
            }
            account(&mut r, &local, Some(alt));
            balance(&mut r, Some(day), Some(n));
            note(&mut r, a[0]);
            note(&mut r, &format!("{} · {}", a[1], a[2]));
            days.push((r, None))
        }
    }
    latest(days)
}
