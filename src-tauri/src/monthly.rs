//! Period controls, kept independent of the four accounting outcomes.
use crate::{
    engine::{err, Res},
    matching::{self, bank_key, Check, NextAction},
    norm, pairing, scope,
    storage::{now, Store},
    tracking, workspace, Task,
};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

#[cfg(test)]
mod tests;

#[derive(Clone, Debug, Serialize, Deserialize, Default)]
#[serde(default)]
pub struct Closing {
    pub closed: bool,
    pub versions: Vec<Version>,
    pub reopened: String,
    previous: Vec<Previous>,
    pub continuity_notes: BTreeMap<String, String>,
    pub reminders: BTreeMap<String, Reminder>,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Reminder {
    pub status: String,
    pub note: String,
    pub time: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Version {
    pub at: String,
    pub operator: String,
    pub open: usize,
    pub checks: Vec<Check>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub register: Option<scope::Scope>,
    seal: String,
}
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq, PartialOrd, Ord)]
struct Previous {
    key: String,
    statement: String,
}
#[derive(Serialize)]
pub struct Continuity {
    pub key: String,
    pub row: String,
    pub previous: String,
    pub opening: String,
    pub note: String,
}
#[derive(Serialize)]
pub struct Gate {
    pub issues: Vec<String>,
    pub continuity: Vec<Continuity>,
    pub changed: Vec<String>,
    pub prior: Option<PriorNotice>,
}
#[derive(Serialize)]
pub struct PriorNotice {
    pub token: String,
    pub message: String,
    pub can_refresh: bool,
}
fn identity(c: &Check, account: &str) -> String {
    serde_json::to_string(&(
        norm(&c.company),
        bank_key(&c.bank),
        norm(account),
        norm(&c.currency),
    ))
    .unwrap()
}
pub fn predecessor(store: &Store, month: &str) -> Res<Option<Task>> {
    store.latest_period(&scope::previous(month)?)
}

// The comparison total belongs only to the period's combined check. Never
// carry that total as the primary bank account's closing ledger balance.
fn bank_component(c: &Check, i: usize) -> Option<(&str, &str)> {
    match (
        c.banks.len(),
        c.combined_accounts.as_slice(),
        c.combined_balances.as_slice(),
    ) {
        (1, [], []) if i == 0 => Some((&c.account, &c.statement)),
        (n, accounts, values) if n > 1 && n == accounts.len() && n == values.len() => {
            Some((accounts.get(i)?, values.get(i)?))
        }
        _ => None,
    }
}

fn prior_balances(prior: Option<&Task>) -> Vec<Previous> {
    let mut list = prior
        .filter(|p| p.closing.closed)
        .and_then(|p| p.closing.versions.last())
        .into_iter()
        .flat_map(|v| &v.checks)
        .filter(|c| c.passed() && !c.statement.is_empty() && !c.bank.trim().is_empty())
        .flat_map(|c| {
            (0..c.banks.len()).filter_map(move |i| {
                let (account, balance) = bank_component(c, i)?;
                matching::amount(balance)?;
                Some(Previous {
                    key: identity(c, account),
                    statement: balance.to_owned(),
                })
            })
        })
        .collect::<Vec<_>>();
    list.sort();
    list
}
pub fn seed(store: &Store, t: &mut Task) -> Res<()> {
    t.closing.previous = prior_balances(predecessor(store, &t.month)?.as_ref());
    Ok(())
}

fn prior_notice(t: &Task, prior: Option<&Task>) -> Option<PriorNotice> {
    let mut old = t.closing.previous.clone();
    old.sort();
    let balances_changed = old != prior_balances(prior);
    let items_changed = tracking::prior_changed(t, prior);
    let pending = prior.is_some_and(|p| !p.closing.closed && !p.closing.versions.is_empty());
    let sources_changed = prior.is_some_and(|p| !p.tracking.pending.is_empty());
    if !(balances_changed || items_changed || pending || sources_changed) {
        return None;
    }
    let message = if sources_changed {
        "上月单据已变更，请先核实上月未达事项来源"
    } else if pending {
        "上月已重开，请先完成上月核对"
    } else if balances_changed && items_changed {
        "上月期末和未达事项已变更，请更新结转并复核"
    } else if balances_changed {
        "上月期末余额已更新，请重新核对本月期初"
    } else {
        "上月未达事项有变更，请核对结转和核销凭证"
    };
    Some(PriorNotice {
        message: message.into(),
        can_refresh: !pending && !sources_changed,
        token: prior
            .map(|p| format!("{}@{}", p.id, p.updated))
            .unwrap_or_else(|| "missing".into()),
    })
}
pub fn check_prior(store: &Store, t: &Task) -> Res<Option<PriorNotice>> {
    Ok(prior_notice(t, predecessor(store, &t.month)?.as_ref()))
}
pub fn compare_opening(task: &Task, checks: &mut [Check]) -> Vec<Continuity> {
    let mut gaps = vec![];
    for c in checks {
        for (i, id) in c.banks.iter().enumerate() {
            let Some((account, _)) = bank_component(c, i) else {
                continue;
            };
            let Some(row) = task.rows.iter().find(|r| r.id == *id && r.ready()) else {
                continue;
            };
            let Some(open) = row.opening_balance.as_ref() else {
                continue;
            };
            let key = identity(c, account);
            let mut candidates = task.closing.previous.iter().filter(|p| p.key == key);
            let Some(prev) = candidates.next() else {
                continue;
            };
            if candidates.next().is_some()
                || matching::amount(open) == matching::amount(&prev.statement)
            {
                continue;
            }
            let d = &task.docs[row.source];
            let signature = blake3::hash(
                serde_json::to_string(&(
                    &key,
                    &d.hash,
                    open,
                    &prev.statement,
                    row.page,
                    row.end_page,
                ))
                .unwrap()
                .as_bytes(),
            )
            .to_hex()
            .to_string();
            let note = task
                .closing
                .continuity_notes
                .get(&signature)
                .cloned()
                .unwrap_or_default();
            let label = if c.combined_accounts.is_empty() {
                String::new()
            } else {
                format!("账户 {account} ")
            };
            c.reason.push_str(&format!(
                "。{label}上月已核期末 {} 与本月期初 {} 不同",
                prev.statement, open
            ));
            if note.is_empty() {
                if c.passed() {
                    c.status = matching::MANUAL.into();
                    c.next_action = NextAction::Investigate;
                }
            } else {
                c.reason.push_str(&format!("，已核实原因为{note}"));
            }
            gaps.push(Continuity {
                key: signature,
                row: id.clone(),
                previous: prev.statement.clone(),
                opening: open.clone(),
                note,
            });
        }
    }
    gaps
}

pub fn gate(
    t: &Task,
    checks: &[Check],
    s: &scope::Summary,
    tr: &tracking::Summary,
    continuity: Vec<Continuity>,
) -> Gate {
    let mut issues = vec![];
    if t.docs.iter().any(|d| d.selected && d.pending_replace) {
        issues.push("请先完成待换新单据的替换或处理".into());
    }
    if !tr.changed.is_empty() {
        issues.push(format!(
            "{} 项未达事项来源已变更，请到未达跟踪重新核实",
            tr.changed.len()
        ));
    }
    if !s.confirmed {
        issues.push("请先核定本月应对账清单".into());
    } else {
        if s.total == 0 {
            issues.push("本月没有可核对的应核账户".into())
        }
        if s.outside > 0 {
            issues.push(format!("{} 组在应核清单以外，请核实归属", s.outside))
        }
        if s.covered < s.total {
            issues.push(format!(
                "{} 个应核账户缺少可靠银行原件",
                s.total - s.covered
            ))
        }
        if s.matched < s.total && s.covered == s.total {
            issues.push(format!("{} 个应核账户尚未对平", s.total - s.matched))
        }
    }
    let mut uncertain = 0;
    let mut evidence = 0;
    for c in checks {
        if !c.passed()
            && (!scope::is_waived(t, c)
                || c.status == matching::WRONG
                || c.next_action == NextAction::Conflict)
        {
            uncertain += 1
        }
        if c.forms.is_empty()
            && c.banks.len() == 1
            && t.rows.iter().any(|r| {
                r.id == c.banks[0]
                    && r.journal.is_some()
                    && (r.journal_evidence.trim().is_empty() || r.journal_note.trim().is_empty())
            })
        {
            evidence += 1
        }
    }
    if uncertain > 0 {
        issues.push(format!("{uncertain} 组仍待确认或调节不符"))
    }
    if evidence > 0 {
        issues.push(format!("{evidence} 组旧版补录缺少日记账来源或复核意见"))
    }
    if tr.unassigned > 0 {
        issues.push(format!(
            "{} 项未达事项尚未登记或落实责任人和检查日期",
            tr.unassigned
        ))
    }
    let mut changed = vec![];
    if let Some(version) = t.closing.versions.last() {
        let current = |list: &[Check]| {
            list.iter()
                .map(|c| {
                    (
                        identity(c, &c.account),
                        (
                            format!("{} · {} · {} {}", c.company, c.bank, c.account, c.currency),
                            serde_json::to_string(c).unwrap(),
                        ),
                    )
                })
                .collect::<BTreeMap<_, _>>()
        };
        let a = current(&version.checks);
        let b = current(checks);
        for (id, (label, v)) in &a {
            match b.get(id) {
                None => changed.push(format!("移除　{label}")),
                Some((_, new)) if new != v => changed.push(format!("变更　{label}")),
                _ => (),
            }
        }
        for (id, (label, _)) in &b {
            if !a.contains_key(id) {
                changed.push(format!("新增　{label}"))
            }
        }
    }
    Gate {
        issues,
        continuity,
        changed,
        prior: None,
    }
}
fn seal(t: &Task) -> Res<String> {
    let files = t
        .docs
        .iter()
        .map(|d| (&d.hash, &d.company, &d.kind, d.selected, d.done))
        .collect::<Vec<_>>();
    let mut value = serde_json::to_value((
        &t.month,
        files,
        &t.rows,
        &t.scope,
        &t.closing.continuity_notes,
    ))
    .map_err(err)?;
    // Preserve the original seal for historical months without manual links.
    if !t.combined.is_empty() {
        if let Some(parts) = value.as_array_mut() {
            parts.push(serde_json::to_value(&t.combined).map_err(err)?);
        }
    }
    if !t.manual_links.is_empty() {
        if let Some(parts) = value.as_array_mut() {
            parts.push(serde_json::to_value(&t.manual_links).map_err(err)?);
        }
    }
    Ok(blake3::hash(&serde_json::to_vec(&value).map_err(err)?)
        .to_hex()
        .to_string())
}
pub fn check_seal(t: &mut Task) -> Res<()> {
    if t.closing.closed {
        let stamp = seal(t)?;
        if !t.closing.versions.last().is_some_and(|v| v.seal == stamp) {
            t.closing.closed = false;
            t.closing.reopened = "单据、账户范围或复核依据有变更，请重新核定变更项".into();
        }
    }
    Ok(())
}
pub fn report_label(t: &Task, s: &workspace::Snapshot) -> String {
    if !s.scope.confirmed {
        return format!("{} · 按已收到材料初核，范围未核定", t.month);
    }
    let stage = if s.gate.prior.is_some() {
        "上月依据变更，待重新核实"
    } else if t.closing.closed {
        "已完成核对"
    } else {
        "阶段报告"
    };
    format!(
        "{} · {stage} · 应核 {} · 已相符 {} · 跟踪中 {}",
        t.month, s.scope.total, s.scope.matched, s.tracking.open
    )
}
fn field<'a>(value: &'a Value, name: &str) -> Res<&'a str> {
    value
        .get(name)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty() && s.chars().count() < 1000)
        .ok_or("请填写完整的处理信息".to_string())
}
pub fn apply(store: &Store, id: &str, updated: &str, area: &str, payload: Value) -> Res<Task> {
    let tx = store.0.unchecked_transaction().map_err(err)?;
    let mut task = workspace::completed(store, id, updated)?;
    let before = task.clone();
    match area {
        "combined" => crate::combined::apply(store, &mut task, payload.clone())?,
        "manual" => crate::manual::apply(store, &mut task, payload.clone())?,
        "scope" => scope::apply(store, &mut task, payload.clone())?,
        "pairing" => pairing::apply(store, &mut task, payload.clone())?,
        "refresh_prior" => {
            if task.closing.closed {
                return Err("请先重开本月核对".into());
            }
            let prior = predecessor(store, &task.month)?;
            let notice =
                prior_notice(&task, prior.as_ref()).ok_or("上月资料已更新，请重新打开本期任务")?;
            if !notice.can_refresh {
                return Err(notice.message);
            }
            if field(&payload, "token")? != notice.token {
                return Err("上月资料有新变化，请重新核实".into());
            }
            field(&payload, "note")?;
            task.closing.previous = prior_balances(prior.as_ref());
            tracking::refresh_prior(&mut task, prior.as_ref());
        }
        "tracking" => {
            if matches!(
                payload["action"].as_str(),
                Some("clear" | "link" | "void" | "verify_source")
            ) {
                let prior = predecessor(store, &task.month)?;
                if prior
                    .as_ref()
                    .is_some_and(|p| !p.tracking.pending.is_empty())
                {
                    return Err("请先核实上月单据变更涉及的未达事项来源".into());
                }
                if tracking::prior_changed(&task, prior.as_ref()) {
                    return Err("上月未达事项已变化，请先到月结与版本核实结转".into());
                }
            }
            tracking::apply(store, &mut task, payload.clone())?;
            if task.closing.closed
                && tracking::summarize(&task, &matching::reconcile(&task)).unassigned > 0
            {
                task.closing.closed = false;
                task.closing.reopened = "未达事项的责任人或检查日期需补齐".into();
            }
        }
        "continuity" => {
            let key = field(&payload, "key")?;
            if !workspace::project(&task)
                .gate
                .continuity
                .iter()
                .any(|c| c.key == key)
            {
                return Err("期初证据已更新".into());
            }
            task.closing
                .continuity_notes
                .insert(key.into(), field(&payload, "note")?.into());
        }
        "reminder" => {
            let key = field(&payload, "key")?;
            let status = field(&payload, "status")?;
            if !["未提醒", "已提醒", "等待回复", "已补件", "需退回"].contains(&status)
            {
                return Err("无效的补件状态".into());
            }
            task.closing.reminders.insert(
                key.into(),
                Reminder {
                    status: status.into(),
                    note: payload["note"].as_str().unwrap_or("").trim().into(),
                    time: now(),
                },
            );
        }
        "close" => {
            if task.closing.closed {
                return Err("本期已完成核对".into());
            }
            let state = workspace::current_project(store, &task)?;
            if !state.gate.issues.is_empty() {
                return Err(state.gate.issues.join("，"));
            }
            let version = Version {
                operator: field(&payload, "operator")?.into(),
                at: now(),
                open: state.tracking.open,
                checks: state.checks,
                register: Some(task.scope.clone()),
                seal: seal(&task)?,
            };
            task.closing.versions.push(version);
            task.closing.closed = true;
            task.closing.reopened.clear();
        }
        "reopen" => {
            if !task.closing.closed {
                return Err("本期尚未完成核对".into());
            }
            task.closing.closed = false;
            task.closing.reopened = field(&payload, "note")?.into();
        }
        _ => return Err("未支持的月度操作".into()),
    }
    store.save(&mut task)?;
    store.log(id, area, (&before, &payload, &task.updated))?;
    tx.commit().map_err(err)?;
    Ok(task)
}
