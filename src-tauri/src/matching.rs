//! One auditable decision per group. Never derive a workflow action from a
//! translated message, and never compute a balance for unverified sources.
use crate::Task;
use serde::Serialize;

mod balances;
pub(crate) mod intraday;
mod sources;
#[cfg(test)]
mod tests;

pub use balances::amount;
pub(crate) use balances::exact;
pub(crate) use sources::bank_key;

pub const MANUAL: &str = "待人工确认";
pub const OK: &str = "余额一致";
pub const BALANCED: &str = "调节后相符";
pub const WRONG: &str = "调节不符";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum NextAction {
    Done,
    Conflict,
    Review,
    Statement,
    Journal,
    Form,
    Adjust,
    #[default]
    Investigate,
}

impl NextAction {
    pub fn label(self) -> &'static str {
        match self {
            Self::Done => "无需处理",
            Self::Conflict => "核对各条来源，合并重复或处理差异",
            Self::Review => "对照原件复核来源记录",
            Self::Statement => "核实账号并补齐银行对账单",
            Self::Journal => "补录企业日记账余额",
            Self::Form => "补齐余额调节表并人工确认差异",
            Self::Adjust => "对照调节表确认四项调节金额",
            Self::Investigate => "核查差异原因及调节依据",
        }
    }
}

enum Decision {
    Equal,
    Balanced,
    Mismatch,
    Pending(NextAction),
}

#[derive(Clone, Default, Debug, Serialize, serde::Deserialize)]
#[serde(default)]
pub struct Check {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub combined_accounts: Vec<String>,
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub combined_balances: Vec<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub intraday: Option<intraday::Proposal>,
    pub company: String,
    pub bank: String,
    pub account: String,
    pub currency: String,
    pub date: String,
    pub journal: String,
    pub statement: String,
    pub initial_diff: String,
    pub form_bank: String,
    pub adjusted_book: String,
    pub adjusted_bank: String,
    pub calc_book: String,
    pub calc_bank: String,
    pub final_diff: String,
    pub status: String,
    pub next_action: NextAction,
    pub reason: String,
    pub journal_source: String,
    pub bank_source: String,
    pub form_source: String,
    pub note: String,
    pub adjustments: Vec<String>,
    pub banks: Vec<String>,
    pub forms: Vec<String>,
    pub evidence: Vec<String>,
    pub verified: bool,
}

impl Check {
    fn why(&mut self, s: impl AsRef<str>) {
        if !self.reason.is_empty() {
            self.reason.push('；')
        }
        self.reason.push_str(s.as_ref())
    }

    pub fn passed(&self) -> bool {
        matches!(self.status.as_str(), OK | BALANCED)
    }

    fn conclude(&mut self, decision: Decision) {
        let (status, action) = match decision {
            Decision::Equal => (OK, NextAction::Done),
            Decision::Balanced => (BALANCED, NextAction::Done),
            Decision::Mismatch => (WRONG, NextAction::Investigate),
            Decision::Pending(action) => (MANUAL, action),
        };
        self.status = status.into();
        self.next_action = action;
    }
}

pub fn reconcile(t: &Task) -> Vec<Check> {
    sources::groups(t)
        .map(|group| {
            let mut c = group.snapshot();
            for l in &t.manual_links {
                if l.state == "linked"
                    && c.banks.contains(&l.bank_id)
                    && c.forms.contains(&l.form_id)
                {
                    if !c.note.is_empty() {
                        c.note.push_str(" / ");
                    }
                    c.note
                        .push_str(&format!("手工匹配 · {} · 已核实账户归属和账期", l.at));
                    if !l.note.is_empty() {
                        c.note.push_str(" · ");
                        c.note.push_str(&l.note);
                    }
                }
            }
            let decision = match group.blocker(&mut c) {
                Some(action) => Decision::Pending(action),
                None => c.compare(group.needs_adjustment_review()),
            };
            if t.rows.iter().any(|r| {
                t.docs[r.source].pending_replace
                    && (c.forms.contains(&r.id) || c.banks.contains(&r.id))
            }) {
                c.why("该组原件为待换新旧版，请在文件清单替换或确认继续使用");
                c.conclude(Decision::Pending(NextAction::Review));
            } else {
                c.conclude(decision);
            }
            c
        })
        .collect()
}
