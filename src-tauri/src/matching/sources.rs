//! Build independent source groups before looking at any amounts.
use super::{intraday, Check, NextAction};
use crate::{norm, Record, Task};
use std::{collections::BTreeMap, path::Path};

pub(crate) fn bank_key(s: &str) -> String {
    let name = norm(s).replace(['-', '.'], "").replace('É', "E");
    match name.as_str() {
        "ECO" | "ECOBANK" => "ECOBANK",
        "GT" | "GTBANK" | "GUARANTYTRUSTBANK" => "GTBANK",
        "SOCIETE" | "SOCIETEGENERALE" | "法兴" | "法兴银行" => "SOCIETEGENERALE",
        "FAB" | "FIRSTATLANTICBANK" => "FAB",
        "VISTAGUI" | "VISTA" | "VISTABANK" => "VISTA",
        "STANBIC" | "STANBICBANK" | "STANBICIBTCBANK" => "STANBIC",
        "ACCESS" | "ACCESSBANK" => "ACCESS",
        "PROVIDUS" | "PROVIDUSBANK" => "PROVIDUS",
        "ZENITH" | "ZENITHBANK" => "ZENITH",
        _ => &name,
    }
    .to_string()
}

fn source(task: &Task, r: &Record) -> String {
    let d = &task.docs[r.source];
    let file = Path::new(&d.path)
        .file_name()
        .unwrap_or_default()
        .to_string_lossy();
    let part = if let Some(sheet) = d.sheets.get(r.page.saturating_sub(1)) {
        format!("工作表 {sheet}")
    } else if r.page == r.end_page {
        format!("第 {} 页", r.page)
    } else {
        format!("第 {}–{} 页", r.page, r.end_page)
    };
    format!("{file} · {part}")
}

/// Retain the input order of notes and preserve all alternatives for review.
/// A field can be copied from a side only when that side has a single record.
pub(super) struct Sources<'a> {
    task: &'a Task,
    rows: Vec<&'a Record>,
    banks: Vec<&'a Record>,
    forms: Vec<&'a Record>,
    proposal: Option<intraday::Proposal>,
    combined: Option<&'a crate::combined::Link>,
}

pub(super) fn groups(task: &Task) -> impl Iterator<Item = Sources<'_>> {
    let mut groups = BTreeMap::new();
    let mut proposals = intraday::pairs(task);
    let mut membership = BTreeMap::new();
    for link in task.combined.iter().filter(|l| l.current(task)) {
        if let Some(form) = task.rows.iter().find(|f| f.id == link.group.form_id) {
            for id in link.group.bank_ids.iter().chain([&form.id]) {
                membership.insert(id.as_str(), (form, link));
            }
        }
    }
    for r in task.rows.iter().filter(|r| r.state != "excluded") {
        let d = &task.docs[r.source];
        // Only project the peer's identity for grouping. The source record
        // remains untouched until a reviewer explicitly adopts the values.
        let pair = proposals.remove(r.id.as_str());
        let combined = membership.get(r.id.as_str()).copied();
        let key = combined
            .map(|(f, _)| f)
            .unwrap_or_else(|| pair.as_ref().map_or(r, |(form, _)| *form));
        // Incomplete identities must not silently coalesce into a new account.
        let identity =
            if key.account.trim().is_empty() || key.currency.is_empty() || key.date.is_empty() {
                r.id.as_str()
            } else {
                ""
            };
        let (rows, proposal) = groups
            .entry((
                norm(&d.company),
                norm(&key.account),
                norm(&key.currency),
                &key.date,
                identity,
                combined.map(|(form, _)| form.id.as_str()),
            ))
            .or_insert_with(|| (Vec::new(), None));
        rows.push(r);
        if let Some((_, evidence)) = pair {
            *proposal = Some(evidence);
        }
    }
    groups.into_values().map(move |(rows, proposal)| {
        let combined = membership.get(rows[0].id.as_str()).map(|(_, link)| *link);
        let (banks, forms) = rows
            .iter()
            .copied()
            .partition(|r| task.docs[r.source].kind == "bank");
        Sources {
            task,
            rows,
            banks,
            forms,
            proposal,
            combined,
        }
    })
}

fn unique<'a>(records: &[&'a Record]) -> Option<&'a Record> {
    match records {
        [r] => Some(*r),
        _ => None,
    }
}

impl Sources<'_> {
    pub fn snapshot(&self) -> Check {
        let positions = |rs: &[&Record]| {
            rs.iter()
                .map(|r| source(self.task, r))
                .collect::<Vec<_>>()
                .join(" / ")
        };
        let bank = unique(&self.banks);
        let form = unique(&self.forms);
        let anchor = if self.proposal.is_some() {
            form
        } else {
            bank.or(form)
        }
        .unwrap_or(self.rows[0]);
        let mut c = Check {
            intraday: self.proposal.clone(),
            company: self.task.docs[self.rows[0].source].company.clone(),
            bank: anchor.bank.clone(),
            account: anchor.account.clone(),
            currency: anchor.currency.clone(),
            date: anchor.date.clone(),
            banks: self.banks.iter().map(|r| r.id.clone()).collect(),
            forms: self.forms.iter().map(|r| r.id.clone()).collect(),
            bank_source: positions(&self.banks),
            form_source: positions(&self.forms),
            adjustments: vec![String::new(); 4],
            note: self
                .rows
                .iter()
                .flat_map(|r| [r.note.as_str(), r.memory_note.as_str()])
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" / "),
            ..Default::default()
        };
        if let Some(link) = self.combined {
            let parts = self
                .banks
                .iter()
                .map(|b| {
                    c.combined_accounts.push(b.account.clone());
                    let value = b.amounts.first().cloned().unwrap_or_default();
                    c.combined_balances.push(value.clone());
                    let origin = if link.adopted(&b.id) {
                        "（已核实期初报表口径）"
                    } else {
                        ""
                    };
                    format!("{} {}{}", b.account, value, origin)
                })
                .collect::<Vec<_>>();
            c.statement = crate::combined::sum(c.combined_balances.iter().map(String::as_str))
                .map(|v| v.to_string())
                .unwrap_or_default();
            if !c.note.is_empty() {
                c.note.push_str(" / ");
            }
            c.note.push_str(&format!(
                "本月合并对账 · {} = {} {} · {} · {}",
                parts.join(" + "),
                c.currency,
                c.statement,
                link.group.note,
                link.at
            ));
        }
        if let Some(b) = bank {
            c.statement = b.amounts.first().cloned().unwrap_or_default();
            if self.forms.is_empty() {
                if let Some(j) = &b.journal {
                    c.journal = j.clone();
                    c.journal_source = "手工补录".into();
                    if !b.journal_evidence.is_empty() {
                        c.journal_source
                            .push_str(&format!(" · {}", b.journal_evidence));
                    }
                    if !b.journal_note.is_empty() {
                        if !c.note.is_empty() {
                            c.note.push_str(" / ");
                        }
                        c.note
                            .push_str(&format!("补录复核意见　{}", b.journal_note));
                    }
                }
            }
        }
        if let Some(f) = form {
            c.journal_source = "余额调节表".into();
            let at = |i: usize| f.amounts.get(i).cloned().unwrap_or_default();
            c.journal = at(0);
            c.form_bank = at(1);
            c.adjusted_book = at(2);
            c.adjusted_bank = at(3);
            for (v, x) in c.adjustments.iter_mut().zip(&f.adjustments) {
                *v = x.clone().unwrap_or_default();
            }
            c.evidence = f.adjustment_notes.clone();
            c.verified = f.adjustments_confirmed;
        }
        c
    }

    /// List every source problem, then recommend the first actionable one.
    /// A correction can change group membership, so resolve conflicts and
    /// review sources before asking for missing documents.
    pub fn blocker(&self, c: &mut Check) -> Option<NextAction> {
        if let Some(link) = self.combined {
            if self.task.rows.iter().any(|r| {
                r.state != "excluded"
                    && !link.contains(&r.id)
                    && self.task.docs[r.source].selected
                    && norm(&r.currency) == norm(&c.currency)
                    && self
                        .banks
                        .iter()
                        .any(|b| norm(&b.account) == norm(&r.account))
            }) {
                c.why("合并成员另有同账号同币种的原件，请先解除合并并核实来源");
                return Some(NextAction::Conflict);
            }
        }
        if self.combined.is_none() && unique(&self.forms).is_some_and(|f| f.allocation.is_some()) {
            c.why("调节表备注列出多个银行账户，请在「合并对账」中核实分项和合计");
            return Some(NextAction::Review);
        }
        if let Some(p) = &self.proposal {
            c.why(format!("已按完整账号配对，币种与截止日来自调节表。{} 日间报告的可用余额 {} 与调节表银行余额{}，请核实月末账面余额", p.report_date, p.available, if p.agrees { "相同" } else { "不符" }));
            return Some(NextAction::Review);
        }
        if self.banks.is_empty() {
            c.why("未匹配到银行原始对账单，不能用调节表的银行余额代替")
        }
        let conflict = self.rows.iter().any(|r| !r.conflict.is_empty());
        for (name, records) in [("银行对账单", &self.banks), ("余额调节表", &self.forms)]
        {
            if records.is_empty()
                || ((records.len() == 1 || self.combined.is_some())
                    && records.iter().all(|r| r.conflict.is_empty()))
            {
                continue;
            }
            let count = records.len().max(records[0].conflict.len() + 1);
            let reason = match records[0].conflict_kind.as_str() {
                "duplicate" => "记录重复，余额相同，请核对来源后合并",
                "balance" => "余额冲突，请对照原件核实金额",
                _ => "账号和币种相同，请逐条核实账户归属、账期与余额",
            };
            c.why(format!("{count} 条{name}{reason}"));
        }
        let unreviewed = self
            .rows
            .iter()
            .any(|r| !matches!(r.state.as_str(), "confirmed" | "auto"));
        if unreviewed {
            c.why("来源记录尚未通过复核");
            for r in &self.rows {
                if !r.ready() {
                    if let Some(msg) = r.issues.first() {
                        if !c.reason.contains(msg) {
                            c.why(msg);
                        }
                    }
                }
            }
        }
        let invalid = self
            .rows
            .iter()
            .any(|row| !crate::scope::valid_cutoff(self.task, row))
            || c.account.trim().is_empty()
            || c.currency.len() != 3
            || c.company.trim().is_empty();
        if invalid {
            c.why("公司、账号、币种或月末日期待核实");
        }
        let bank_discrepancy = unique(&self.banks)
            .zip(unique(&self.forms))
            .filter(|(b, f)| {
                let bank = bank_key(&b.bank);
                bank.is_empty() || bank != bank_key(&f.bank)
            });
        if let Some((b, f)) = bank_discrepancy {
            c.why(format!(
                "银行名称需核实（对账单 {}，调节表 {}）",
                b.bank, f.bank
            ));
        }
        let action = if conflict
            || (self.combined.is_none() && self.banks.len() > 1)
            || self.forms.len() > 1
        {
            NextAction::Conflict
        } else if unreviewed || invalid || bank_discrepancy.is_some() {
            NextAction::Review
        } else if self.banks.is_empty() {
            NextAction::Statement
        } else {
            return None;
        };
        if self.forms.is_empty() {
            c.why("未匹配到余额调节表")
        }
        Some(action)
    }

    pub fn needs_adjustment_review(&self) -> bool {
        unique(&self.forms).is_some_and(|f| {
            !f.adjustments_confirmed
                && (f.state == "confirmed"
                    || f.page != f.end_page
                    || self.task.docs[f.source]
                        .scanned
                        .iter()
                        .any(|p| (f.page..=f.end_page).contains(p)))
        })
    }
}
