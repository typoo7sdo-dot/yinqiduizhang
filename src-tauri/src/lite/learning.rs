//! Only labelled, independently readable, single-record fields can be taught.
//! Raw samples are private to the month's rows. Rules never store a financial
//! value, a date, or a filename as part of a label.
use super::*;
use crate::bank;
use std::collections::BTreeSet;

#[derive(Clone, Debug, Default, Deserialize, Serialize, PartialEq)]
#[serde(default)]
pub struct Labels {
    pub account: String,
    pub bank: String,
    pub currency: String,
    pub balance: String,
    pub date: String,
}

pub(super) fn aliases(values: &[String], primary: &str) -> Res<Vec<String>> {
    let mut seen = HashSet::from([norm(primary)]);
    if values.len() > 24 {
        return Err("每户最多维护 24 个其他账号".into());
    }
    let mut out = vec![];
    for v in values {
        let id = account_no(v)?;
        if norm(&id).len() < 5 || !id.chars().any(|c| c.is_ascii_digit()) {
            return Err("其他账号应为完整的本地账号、清算号或 IBAN".into());
        }
        if seen.insert(norm(&id)) {
            out.push(id)
        }
    }
    Ok(out)
}
pub(super) fn validate_aliases(a: &Account, accounts: &[Account]) -> Res<()> {
    for b in accounts.iter().filter(|b| {
        a.id != b.id
            && (a.currency == b.currency || a.currency.is_empty() || b.currency.is_empty())
            && (a.bank.is_empty() || b.bank.is_empty() || b.matches_bank(&a.bank))
    }) {
        if a.aliases
            .iter()
            .any(|v| norm(v) == norm(&b.account) || b.aliases.iter().any(|w| norm(w) == norm(v)))
            || b.aliases.iter().any(|v| norm(v) == norm(&a.account))
        {
            return Err("其他账号已被同银行同币种的另一账户使用，请核对归属".into());
        }
    }
    Ok(())
}

pub(super) fn capture(pages: &[String]) -> Vec<String> {
    // Bound the stored snippets and avoid retaining full transaction histories.
    let mut lines = Vec::new();
    for (i, p) in pages.iter().enumerate() {
        if i > 1 && i + 2 < pages.len() {
            continue;
        }
        let all: Vec<_> = p.lines().collect();
        for (j, l) in all.iter().enumerate() {
            let s = l.trim();
            if (j >= 50 && j + 20 < all.len())
                || s.is_empty()
                || s.len() > 420
                || !s.chars().next().is_some_and(char::is_alphabetic)
            {
                continue;
            }
            if !lines.iter().any(|v| v == s) {
                lines.push(s.into());
            }
        }
    }
    lines
}
fn candidate(key: &str, txt: &str) -> Option<String> {
    let s = txt.trim_start_matches([' ', ':', '：', '=', '|', '\t']);
    match key {
        "account" => account_no(s)
            .ok()
            .filter(|v| v.chars().any(|c| c.is_ascii_digit())),
        "bank" => bank_name(s)
            .ok()
            .filter(|v| !v.is_empty() && !v.chars().any(|c| c.is_ascii_digit())),
        "currency" if s.len() == 3 && s.bytes().all(|b| b.is_ascii_alphabetic()) => Some(norm(s)),
        "balance" => bank::first_money(&bank::normalize(s)).map(|v| v.to_string()),
        "date" => {
            let raw = bank::normalize(s);
            let ds = bank::dates(&raw, false);
            if let [d] = ds.as_slice() {
                if d.start != 0
                    || bank::dates(&raw, true)
                        .first()
                        .is_some_and(|d2| d2.day != d.day)
                {
                    return None;
                }
                Some(d.day.to_string())
            } else if s.len() == 8 {
                let dates: BTreeSet<_> = ["%d%m%Y", "%Y%m%d"]
                    .iter()
                    .filter_map(|fmt| NaiveDate::parse_from_str(s, fmt).ok())
                    .filter(|d| date(&d.to_string()).is_ok())
                    .collect();
                if dates.len() == 1 {
                    Some(dates.first()?.to_string())
                } else {
                    None
                }
            } else {
                None
            }
        }
        _ => None,
    }
}
fn values<'a>(r: &'a Row, l: &'a Labels) -> impl Iterator<Item = (&'static str, &'a str, &'a str)> {
    [
        ("account", l.account.as_str(), r.account.as_str()),
        ("bank", &l.bank, &r.bank),
        ("currency", &l.currency, &r.currency),
        ("balance", &l.balance, &r.balance),
        ("date", &l.date, &r.date),
    ]
    .into_iter()
    .filter(|(_, label, _)| !label.trim().is_empty())
}
fn same(k: &str, a: &str, b: &str) -> bool {
    if k == "balance" {
        amount(a).is_some() && amount(a) == amount(b)
    } else if k == "bank" {
        bank_id(a) == bank_id(b)
    } else {
        norm(a) == norm(b)
    }
}
fn found(lines: &[String], k: &str, l: &str) -> Option<String> {
    let label = bank::normalize(l)
        .trim_end_matches([' ', ':', '='])
        .to_string();
    if label.is_empty() {
        return None;
    }
    let mut hits = BTreeSet::new();
    for line in lines {
        let s = bank::normalize(line);
        let Some(tail) = s.strip_prefix(&label) else {
            continue;
        };
        if !tail.starts_with([' ', ':', '=', '|']) {
            continue;
        }
        hits.insert(candidate(k, tail)?);
    }
    (hits.len() == 1).then(|| hits.pop_first().unwrap())
}

impl Book {
    pub(super) fn teach_fields(
        &mut self,
        raw: &Row,
        review: &Row,
        labels: Option<Labels>,
        apply: bool,
    ) -> Res<()> {
        let Some(labels) = labels else { return Ok(()) };
        let Some(id) = self.taught.get(&raw.id).cloned() else {
            return Ok(());
        };
        let rule = self
            .rules
            .iter_mut()
            .find(|r| r.id == id)
            .ok_or("版式已变更")?;
        for (key, label, target) in values(review, &labels) {
            if label.chars().count() > 90
                || label.chars().any(|c| c.is_numeric() || c.is_control())
                || label.chars().filter(|c| c.is_alphabetic()).count() < 2
            {
                return Err("请只选字段标题，不能包含账号、金额、日期值或换行".into());
            }
            let upper = norm(label);
            if key == "balance"
                && [
                    "OPENING",
                    "AVAILABLE",
                    "BROUGHTFORWARD",
                    "STARTSALDO",
                    "期初",
                    "可用",
                    "上期",
                    "承上页",
                ]
                .iter()
                .any(|v| upper.contains(v))
            {
                return Err("不能将期初、可用或承前余额设为期末余额".into());
            }
            if !found(&raw.anchors, key, label).is_some_and(|v| same(key, &v, target)) {
                return Err(format!("无法由「{label}」唯一读出已确认值，请选行首到数值之前的完整标题，或取消该字段学习"));
            }
        }
        rule.labels = labels;
        if apply {
            for e in &mut self.entries {
                if e.raw.format == raw.format
                    && e.raw.id != raw.id
                    && !e.excluded
                    && e.review.is_none()
                    && !e.raw.template_ids.contains(&id)
                {
                    e.raw.template_ids.push(id.clone())
                }
            }
        }
        Ok(())
    }
    pub(super) fn attach_templates(&self, r: &mut Row) {
        r.template_ids = self
            .rules
            .iter()
            .filter(|v| {
                !r.format.is_empty() && v.format == r.format && v.labels != Labels::default()
            })
            .map(|v| v.id.clone())
            .collect();
    }
    pub(super) fn learned_values(&self, row: &mut Row) {
        if row.template_ids.is_empty() || row.anchors.is_empty() {
            return;
        }
        let mut learned = HashMap::<&str, BTreeSet<String>>::new();
        for rule in self.rules.iter().filter(|r| {
            row.template_ids.contains(&r.id)
                && r.format == row.format
                && (row.raw_bank.is_empty()
                    || r.bank.is_empty()
                    || bank_id(&row.raw_bank) == bank_id(&r.bank))
        }) {
            for (k, l, _) in values(row, &rule.labels) {
                if let Some(value) = found(&row.anchors, k, l) {
                    learned.entry(k).or_default().insert(value);
                }
            }
        }
        let mut fields: Vec<_> = learned.into_iter().collect();
        fields.sort_by_key(|p| p.0);
        for (k, hits) in fields {
            let slot = match k {
                "account" => &mut row.raw_account,
                "bank" => &mut row.raw_bank,
                "balance" => &mut row.balance,
                "currency" => &mut row.currency,
                "date" => &mut row.date,
                _ => continue,
            };
            if hits.len() != 1 || (!slot.is_empty() && !same(k, slot, hits.first().unwrap())) {
                row.issues
                    .push("所学字段与已有证据不一致，请核对原件".into());
                continue;
            }
            if slot.is_empty() {
                slot.clone_from(hits.first().unwrap());
                if !row.issues.iter().any(|s| s.starts_with("按版式")) {
                    row.issues.push("按版式补全的候选值，请对照原件确认".into());
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn anchors_handle_zero_and_refuse_ties() {
        let lines = vec!["Solde à terme : 0,00".into()];
        assert_eq!(
            found(&lines, "balance", "Solde à terme").as_deref(),
            Some("0.00")
        );
        assert_eq!(
            found(
                &["End: 22.00".into(), "End: 18.00".into()],
                "balance",
                "End"
            ),
            None
        );
        assert!(found(&["Date: 04/05/2026".into()], "date", "Date").is_none());
    }

    fn sample(id: &str, acct: &str, val: &str) -> Entry {
        Entry {
            raw: Row {
                id: id.into(),
                format: "example-fields".into(),
                raw_account: acct.into(),
                account: acct.into(),
                raw_bank: "DEMO".into(),
                bank: "DEMO".into(),
                date: "2026-11-30".into(),
                currency: "USD".into(),
                anchors: vec![format!("Closing total: {val}")],
                ..Default::default()
            },
            ..Default::default()
        }
    }
    #[test]
    fn one_template_rereads_the_original_value_and_can_be_forgotten() -> Res<()> {
        let mut book = Book {
            month: "2026-11".into(),
            entries: vec![
                sample("A", "000100", "10.00"),
                sample("B", "000200", "0.00"),
            ],
            ..Default::default()
        };
        book.apply(Action {
            action: "review".into(),
            id: "A".into(),
            account: "000100".into(),
            bank: "DEMO".into(),
            currency: "USD".into(),
            date: "2026-11-30".into(),
            balance: "10.00".into(),
            remember: true,
            labels: Some(Labels {
                balance: "Closing total".into(),
                ..Default::default()
            }),
            apply_similar: true,
            ..Default::default()
        })?;
        let other = book.identify(&book.entries[1]);
        assert_eq!(other.account, "000200");
        assert_eq!(other.balance, "0.00");
        assert_eq!(other.status, "pending");
        let mut next = sample("C", "000300", "-2.00");
        book.attach_templates(&mut next.raw);
        assert_eq!(book.identify(&next).balance, "-2.00");
        book.apply(Action {
            action: "forget".into(),
            id: book.rules[0].id.clone(),
            ..Default::default()
        })?;
        assert!(book.identify(&next).balance.is_empty());
        assert_eq!(book.identify(&book.entries[0]).balance, "10.00");
        Ok(())
    }
    #[test]
    fn alias_must_be_exact_and_compatible() -> Res<()> {
        let mut book = Book::default();
        book.apply(Action {
            action: "account".into(),
            bank: "DEMO".into(),
            currency: "USD".into(),
            account: "000500".into(),
            aliases: vec!["0000012345".into()],
            ..Default::default()
        })?;
        let right = sample("A", "0000012345", "0.00");
        assert_eq!(book.identify(&right).account, "000500");
        assert!(book.identify(&sample("B", "12345", "0")).matched.is_empty());
        let mut wrong = right.clone();
        wrong.raw.currency = "EUR".into();
        assert!(book.identify(&wrong).matched.is_empty());
        assert!(book
            .apply(Action {
                action: "account".into(),
                bank: "DEMO".into(),
                currency: "USD".into(),
                account: "0000012345".into(),
                ..Default::default()
            })
            .is_err());
        Ok(())
    }
}
