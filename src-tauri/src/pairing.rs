//! Proposed identities are evidence for a human, never matching rules on their own.
use crate::{
    engine::{err, Res},
    matching::{self, Check},
    month_end, norm, rule_key,
    storage::Store,
    Record, Task,
};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};

#[cfg(test)]
mod tests;

#[derive(Clone, Default, Debug, Serialize, Deserialize)]
pub struct Pairing {
    decisions: Vec<Decision>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
struct Decision {
    pair: Candidate,
    // A reused row id after re-reading a document is not proof of identity.
    signature: String,
    inserted: Vec<String>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Candidate {
    pub bank_id: String,
    pub form_id: String,
    pub bank_name: String,
    pub form_name: String,
    pub bank_account: String,
    pub form_account: String,
    pub local_account: String,
    pub verified_bank: String,
    pub remembered: bool,
    pub state: String,
}

#[derive(Deserialize)]
struct Action {
    action: String,
    bank_id: String,
    form_id: String,
    #[serde(default)]
    local_account: String,
    #[serde(default)]
    verified_bank: String,
    #[serde(default)]
    bank_verified: bool,
    #[serde(default)]
    remember: bool,
}

// Keep leading zeros and all letters. Never strip masking characters into an
// apparently complete number. This is only used for suggestions, not grouping.
fn compact(s: &str) -> Option<String> {
    let s = norm(s).replace(['-', '/', '.', '‐', '‑', '–', '－'], "");
    (s.len() >= 5
        && s.bytes().all(|c| c.is_ascii_alphanumeric())
        && s.bytes().any(|c| c.is_ascii_digit())
        && !s.contains("XXX"))
    .then_some(s)
}

impl Candidate {
    fn positions(&self, t: &Task) -> Option<[usize; 2]> {
        let find = |id: &str| {
            t.rows
                .iter()
                .position(|r| r.id == id && r.state != "excluded")
        };
        Some([find(&self.bank_id)?, find(&self.form_id)?])
    }

    fn signature(&self, t: &Task) -> Option<String> {
        let collect = |i: usize| {
            let r = &t.rows[i];
            let d = &t.docs[r.source];
            (
                &r.id,
                r.source,
                &d.hash,
                &d.kind,
                &d.company,
                r.page,
                r.end_page,
                &r.date,
                &r.currency,
                &r.raw_account,
                &r.bank,
                &r.account,
            )
        };
        let bytes = serde_json::to_vec(&self.positions(t)?.map(collect)).ok()?;
        Some(blake3::hash(&bytes).to_string())
    }
}

pub fn decided(t: &Task, id: &str) -> bool {
    t.pairing.decisions.iter().any(|d| {
        d.pair.state == "confirmed"
            && (d.pair.bank_id == id || d.pair.form_id == id)
            && d.pair.signature(t).as_deref() == Some(&d.signature)
    })
}

pub fn candidates(t: &Task, checks: &[Check]) -> Vec<Candidate> {
    let mut history: Vec<_> = t
        .pairing
        .decisions
        .iter()
        .filter(|d| d.pair.signature(t).as_deref() == Some(&d.signature))
        .map(|d| d.pair.clone())
        .collect();
    let Ok(cutoff) = month_end(&t.month) else {
        return history;
    };
    let rows: HashMap<_, _> = t.rows.iter().map(|r| (&r.id, r)).collect();
    let mut statements = vec![];
    let mut forms = vec![];
    for c in checks {
        let (id, is_bank) = match (c.banks.as_slice(), c.forms.as_slice()) {
            ([id], []) => (id, true),
            ([], [id]) => (id, false),
            _ => continue,
        };
        let Some(&r) = rows.get(id) else { continue };
        let doc = &t.docs[r.source];
        if !r.conflict.is_empty()
            || r.state == "excluded"
            || r.date != cutoff
            || r.currency.len() != 3
            || !r.currency.bytes().all(|c| c.is_ascii_uppercase())
            || doc.company.trim().is_empty()
            || doc.kind != if is_bank { "bank" } else { "form" }
        {
            continue;
        }
        let Some(digits) = compact(&r.account) else {
            continue;
        };
        let item = (r, norm(&doc.company), digits);
        if is_bank {
            statements.push(item)
        } else {
            forms.push(item)
        }
    }

    // Resolve ambiguity before comparing amounts. A matching balance must never
    // decide which of multiple plausible account numbers should be chosen.
    let mut edges = vec![];
    let mut count = HashMap::new();
    for (b, company, long) in statements {
        for &(f, ref other, ref short) in &forms {
            if &company != other
                || b.currency != f.currency
                || !(long.contains(short) || short.contains(&long))
            {
                continue;
            }
            edges.push((b, f));
            *count.entry(&b.id).or_insert(0) += 1;
            *count.entry(&f.id).or_insert(0) += 1;
        }
    }
    let mut result = vec![];
    for (b, f) in edges {
        if count[&b.id] != 1
            || count[&f.id] != 1
            || history
                .iter()
                .any(|p| p.bank_id == b.id && p.form_id == f.id)
        {
            continue;
        }
        let Some(value) = b.amounts.first().and_then(|v| matching::amount(v)) else {
            continue;
        };
        if value.is_zero() || f.amounts.get(1).and_then(|v| matching::amount(v)) != Some(value) {
            continue;
        }
        result.push(Candidate {
            bank_id: b.id.clone(),
            form_id: f.id.clone(),
            bank_name: b.bank.clone(),
            form_name: f.bank.clone(),
            bank_account: b.account.clone(),
            form_account: f.account.clone(),
            state: "pending".into(),
            verified_bank: String::new(),
            local_account: String::new(),
            remembered: false,
        });
    }
    result.append(&mut history);
    result
}

fn set_identity(r: &mut Record, account: &str, bank: &str) {
    if r.account != account || r.bank != bank {
        r.account = account.into();
        r.bank = bank.into();
        r.adjustments_confirmed = false;
        r.journal = None;
        r.journal_evidence.clear();
        r.journal_note.clear();
    }
}

fn remember(store: &Store, t: &Task, ids: [usize; 2], account: &str) -> Res<Vec<String>> {
    let mut rules = store.rules()?;
    let mut inserted = vec![];
    for i in ids {
        let r = &t.rows[i];
        let d = &t.docs[r.source];
        if r.bank.trim().is_empty()
            || r.raw_account.trim().is_empty()
            || norm(&r.raw_account) != norm(&r.account)
        {
            return Err("银行或原账号缺失，或账号已经更正。请取消记忆，仅核实本月".into());
        }
        // Do not learn unselected IBANs or other alternatives just because
        // they were found in the same file.
        for alias in std::iter::once(&r.raw_account).chain(&r.aliases) {
            if let Some(existing) = rules.accounts.get(&rule_key(d, r, alias)) {
                if norm(existing) != norm(account) {
                    return Err("与已有账号映射冲突，请先核实账户档案或取消记忆".into());
                }
            }
        }
        let key = rule_key(d, r, &r.raw_account);
        if !rules.accounts.contains_key(&key) {
            inserted.push(key.clone());
            rules.accounts.insert(key, account.into());
        }
    }
    store.set_rules(&rules)?;
    Ok(inserted)
}

impl Decision {
    fn touches(&self, ids: &HashSet<String>) -> bool {
        ids.contains(&self.pair.bank_id) || ids.contains(&self.pair.form_id)
    }
}

pub(crate) fn impact(t: &Task, ids: &HashSet<String>) -> usize {
    t.pairing
        .decisions
        .iter()
        .filter(|d| d.touches(ids))
        .count()
}

// Legacy account rules (config 1) do not store reference counts. A decision
// only owns the keys it inserted. Protect independent confirmations, including
// those made later in another month or under the original bank spelling.
fn protect_shared(t: &Task, removed: &HashSet<String>, keys: &mut HashMap<String, String>) {
    for r in t
        .rows
        .iter()
        .filter(|r| r.state == "confirmed" && !removed.contains(&r.id))
    {
        let d = &t.docs[r.source];
        for alias in std::iter::once(&r.raw_account).chain(&r.aliases) {
            let key = rule_key(d, r, alias);
            if keys.get(&key).is_some_and(|v| norm(v) == norm(&r.account)) {
                keys.remove(&key);
            }
        }
    }
    for decision in &t.pairing.decisions {
        let p = &decision.pair;
        if !p.remembered || decision.touches(removed) {
            continue;
        }
        for (id, bank, alias) in [
            (&p.bank_id, &p.bank_name, &p.bank_account),
            (&p.form_id, &p.form_name, &p.form_account),
        ] {
            if let Some(r) = t.rows.iter().find(|r| &r.id == id) {
                let original = Record {
                    bank: bank.clone(),
                    currency: r.currency.clone(),
                    ..Default::default()
                };
                let key = rule_key(&t.docs[r.source], &original, alias);
                if keys
                    .get(&key)
                    .is_some_and(|v| norm(v) == norm(&p.local_account))
                {
                    keys.remove(&key);
                }
            }
        }
    }
}

pub(crate) fn withdraw(store: &Store, t: &mut Task, ids: &HashSet<String>) -> Res<()> {
    let mut keys = HashMap::new();
    let mut paired = ids.clone();
    for d in t.pairing.decisions.iter().filter(|d| d.touches(ids)) {
        store.log(&t.id, "撤下原件解除长短号决定", d)?;
        let p = &d.pair;
        if p.state != "confirmed" {
            continue;
        }
        for key in &d.inserted {
            keys.insert(key.clone(), p.local_account.clone());
        }
        let current = p.signature(t).as_deref() == Some(&d.signature);
        for (id, bank, account) in [
            (&p.bank_id, &p.bank_name, &p.bank_account),
            (&p.form_id, &p.form_name, &p.form_account),
        ] {
            paired.insert(id.clone());
            if ids.contains(id) || crate::manual::linked(t, id) {
                continue;
            }
            let Some(r) = t.rows.iter_mut().find(|r| &r.id == id) else {
                continue;
            };
            if r.state == "excluded" || r.account != p.local_account || r.bank != p.verified_bank {
                continue;
            }
            if current {
                set_identity(r, account, bank);
            } else if &r.account != account || &r.bank != bank {
                // An edit may have superseded this decision. Never restore
                // fields from a stale signature over a later correction.
                r.state = "pending".into();
                r.issues
                    .insert(0, "长短号依据已撤下，请重新核实账号和银行".into());
            }
        }
    }
    t.pairing.decisions.retain(|d| !d.touches(ids));
    if keys.is_empty() {
        return Ok(());
    }
    protect_shared(t, &paired, &mut keys);
    let mut stmt = store
        .0
        .prepare("SELECT id FROM tasks WHERE id <> ?")
        .map_err(err)?;
    for id in stmt
        .query_map([&t.id], |row| row.get::<_, String>(0))
        .map_err(err)?
    {
        if keys.is_empty() {
            break;
        }
        protect_shared(&store.load(&id.map_err(err)?)?, &HashSet::new(), &mut keys);
    }
    let mut rules = store.rules()?;
    keys.retain(|key, account| rules.accounts.get(key) == Some(account));
    if !keys.is_empty() {
        for key in keys.keys() {
            rules.accounts.remove(key);
        }
        store.set_rules(&rules)?;
        store.log(&t.id, "撤回长短号映射", &keys)?;
    }
    Ok(())
}

// Caller owns a SQLite transaction, revision guard, task save and audit log.
pub fn apply(store: &Store, t: &mut Task, payload: serde_json::Value) -> Res<()> {
    let op: Action = serde_json::from_value(payload).map_err(err)?;
    let mut pair = candidates(t, &matching::reconcile(t))
        .into_iter()
        .find(|p| p.bank_id == op.bank_id && p.form_id == op.form_id)
        .ok_or("候选关系已变更，请刷新并重新核实")?;
    let ids = pair.positions(t).ok_or("来源记录已变更")?;
    if op.action == "undo" {
        let signature = pair.signature(t).ok_or("来源记录已变更")?;
        let at = t
            .pairing
            .decisions
            .iter()
            .position(|d| d.signature == signature)
            .ok_or("此关系没有可撤销的决定")?;
        let decision = &t.pairing.decisions[at];
        if !decision.inserted.is_empty() {
            let mut rules = store.rules()?;
            for key in &decision.inserted {
                if rules.accounts.get(key) == Some(&pair.local_account) {
                    rules.accounts.remove(key);
                }
            }
            store.set_rules(&rules)?;
        }
        if pair.state == "confirmed" {
            set_identity(&mut t.rows[ids[0]], &pair.bank_account, &pair.bank_name);
            set_identity(&mut t.rows[ids[1]], &pair.form_account, &pair.form_name);
        }
        t.pairing.decisions.remove(at);
        t.conflicts();
        return Ok(());
    }
    if pair.state != "pending" {
        return Err("请先撤销已有决定".into());
    }
    let mut inserted = vec![];
    match op.action.as_str() {
        "reject" => pair.state = "rejected".into(),
        "confirm" => {
            let bank = op.verified_bank.trim();
            let account = op.local_account.trim();
            if !op.bank_verified
                || matching::bank_key(bank).is_empty()
                || bank.chars().any(char::is_control)
            {
                return Err("请核实并填写两份原件对应的开户银行".into());
            }
            if account.is_empty()
                || ![pair.bank_account.trim(), pair.form_account.trim()].contains(&account)
            {
                return Err("请从两份材料中选择本地账号，如有错误请先更正原件记录".into());
            }
            let currency = &t.rows[ids[0]].currency;
            if t.rows.iter().enumerate().any(|(i, r)| {
                !ids.contains(&i)
                    && r.state != "excluded"
                    && &r.currency == currency
                    && norm(&r.account) == norm(account)
            }) {
                return Err("该账号及币种另有记录，请先排查重复或冲突".into());
            }
            if op.remember {
                inserted = remember(store, t, ids, account)?
            }
            for i in ids {
                set_identity(&mut t.rows[i], account, bank)
            }
            pair.state = "confirmed".into();
            pair.local_account = account.into();
            pair.verified_bank = bank.into();
            pair.remembered = op.remember;
        }
        _ => return Err("未知的账号核对操作".into()),
    }
    let signature = pair.signature(t).ok_or("来源记录已变更")?;
    t.pairing.decisions.push(Decision {
        pair,
        signature,
        inserted,
    });
    t.conflicts();
    Ok(())
}
