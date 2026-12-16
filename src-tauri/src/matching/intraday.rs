//! Same-page Ecobank Ghana blocks. A pair is an identity proposal only.
//! No statement date, currency, or closing balance is written by the matcher.
use super::{amount, bank_key};
use crate::{bank, engine::Res, month_end, norm, storage::Store, Record, Task};
use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
#[cfg(test)]
mod tests;
use std::{
    borrow::Cow,
    collections::{HashMap, HashSet},
};

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Proposal {
    pub available: String,
    pub report_date: String,
    pub agrees: bool,
}

fn unreviewed(t: &Task, r: &Record) -> bool {
    let d = &t.docs[r.source];
    d.kind == "bank"
        && d.selected
        && d.done
        && !d.pending_replace
        && d.error.is_empty()
        && !d.scanned.contains(&r.page)
        && r.page == r.end_page
        && r.state == "pending"
        && !r.id.starts_with("manual:")
        && r.bank == "ECOBANK"
        && !r.account.is_empty()
        && r.raw_account == r.account
        && r.account.bytes().all(|b| b.is_ascii_digit())
        && r.aliases.is_empty()
        && r.date.is_empty()
        && r.journal.is_none()
        && r.conflict.is_empty()
        && !t
            .manual_links
            .iter()
            .any(|l| l.bank_id == r.id && l.current(t))
        && matches!(r.amounts.as_slice(), [s] if s.is_empty())
        && bank::only_intraday_gaps(r)
}

// Older releases already split the page correctly, but didn't retain the report
// header on every row. Read the original cached page into a temporary view.
// Never rewrite a previous confirmation, draft base, or month-end seal on load.
pub fn view<'a>(s: &Store, t: &'a Task) -> Res<Cow<'a, Task>> {
    let mut view = Cow::Borrowed(t);
    if t.closing.closed {
        return Ok(view);
    }
    let sources: HashSet<_> = t
        .rows
        .iter()
        .filter(|r| {
            r.layout.is_empty()
                && unreviewed(t, r)
                && r.candidates.is_empty()
                && r.evidence.iter().any(|v| v.contains("CURRENT AVAILABLE"))
        })
        .map(|r| r.source)
        .collect();
    for i in sources {
        let Some(pages) = s.cached_pages(&t.docs[i])? else {
            continue;
        };
        let rows = bank::parse(&pages.texts, &t.month);
        for (pos, old) in t.rows.iter().enumerate().filter(|(_, r)| {
            r.source == i && unreviewed(t, r) && r.layout.is_empty() && r.candidates.is_empty()
        }) {
            let mut matches = rows.iter().filter(|r| {
                r.layout == bank::INTRADAY
                    && r.page == old.page
                    && r.account == old.raw_account
                    && r.currency == old.currency
                    && old.evidence.iter().all(|line| r.evidence.contains(line))
            });
            let Some(fresh) = matches.next() else {
                continue;
            };
            if matches.next().is_some() {
                continue;
            }
            let preview = &mut view.to_mut().rows[pos];
            preview.layout.clone_from(&fresh.layout);
            preview.report_date.clone_from(&fresh.report_date);
            preview.candidates.clone_from(&fresh.candidates);
        }
    }
    Ok(view)
}

pub(super) fn pairs(t: &Task) -> HashMap<&str, (&Record, Proposal)> {
    let mut out = HashMap::new();
    if t.closing.closed
        || !t
            .rows
            .iter()
            .any(|r| r.layout == bank::INTRADAY && unreviewed(t, r))
    {
        return out;
    }
    let Ok(end) = month_end(&t.month) else {
        return out;
    };
    let mut groups = HashMap::<_, Vec<&Record>>::new();
    for r in t
        .rows
        .iter()
        .filter(|r| r.state != "excluded" && !r.account.is_empty())
    {
        let d = &t.docs[r.source];
        if d.selected && !norm(&d.company).is_empty() {
            groups
                .entry((norm(&d.company), norm(&r.account)))
                .or_default()
                .push(r);
        }
    }
    for group in groups.values() {
        // Resolve uniqueness before inspecting the amounts. Never use a
        // matching amount to choose between two possible accounts.
        let &[a, b] = group.as_slice() else { continue };
        let (r, f) = if t.docs[a.source].kind == "bank" {
            (a, b)
        } else {
            (b, a)
        };
        let fd = &t.docs[f.source];
        if r.layout != bank::INTRADAY
            || !unreviewed(t, r)
            || fd.kind != "form"
            || f.allocation.is_some()
            || !fd.done
            || fd.pending_replace
            || !fd.error.is_empty()
            || !f.ready()
            || f.date != end
            || bank_key(&f.bank) != "ECOBANK"
            || !f.errors(&t.month, "form").is_empty()
            || (!r.currency.is_empty() && norm(&r.currency) != norm(&f.currency))
            || matches!(f.currency.as_str(), "UNK" | "XXX")
            // The four-column export has no company field. Match the
            // cross-company collision guard used by manual confirmation.
            || t.rows.iter().any(|other| other.id != r.id && other.id != f.id
                && other.state != "excluded" && norm(&other.account) == norm(&f.account)
                && norm(&other.currency) == norm(&f.currency))
            || t.manual_links
                .iter()
                .any(|l| l.current(t) && (l.bank_id == r.id || l.form_id == f.id))
        {
            continue;
        }
        let Ok(day) = NaiveDate::parse_from_str(&r.report_date, "%Y-%m-%d") else {
            continue;
        };
        if day.pred_opt().is_none_or(|d| d.to_string() != end) {
            continue;
        }
        let [available] = r.candidates.as_slice() else {
            continue;
        };
        let Some(value) = amount(available) else {
            continue;
        };
        let Some(peer) = f.amounts.get(1).and_then(|s| amount(s)) else {
            continue;
        };
        out.insert(
            r.id.as_str(),
            (
                f,
                Proposal {
                    available: available.clone(),
                    report_date: r.report_date.clone(),
                    agrees: value == peer,
                },
            ),
        );
    }
    out
}
