use super::*;
use crate::{changes, project::Project, storage::now};
use serde_json::Value;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Link {
    pub group: Group,
    pub at: String,
    signature: String,
    // Only the explicitly adopted opening candidates changed. Other bank
    // balances and the form are the original, independent source records.
    prior: Vec<Record>,
}
impl Link {
    pub fn adopted(&self, id: &str) -> bool {
        self.prior.iter().any(|r| r.id == id)
    }
    pub fn contains(&self, id: &str) -> bool {
        self.group.form_id == id || self.group.bank_ids.iter().any(|k| k == id)
    }
    pub fn touches(&self, t: &Task, indices: &[usize]) -> bool {
        t.rows
            .iter()
            .any(|r| indices.contains(&r.source) && self.contains(&r.id))
    }
    pub fn current(&self, t: &Task) -> bool {
        signature(t, &self.group).is_ok_and(|s| s == self.signature)
    }
}

#[derive(Default, Deserialize)]
#[serde(default)]
struct Request {
    action: String,
    form_id: String,
    bank_ids: Vec<String>,
    note: String,
    verified: bool,
    opening_verified: bool,
}

fn find<'a>(t: &'a Task, id: &str) -> Res<&'a Record> {
    t.rows
        .iter()
        .find(|r| r.id == id)
        .ok_or_else(|| "合并对账的来源不存在，请刷新后核实".into())
}

pub fn verify_sources(p: &Project, t: &Task, v: &Value) -> Res<()> {
    let req: Request = serde_json::from_value(v.clone()).map_err(err)?;
    let mut seen = HashSet::new();
    for id in req.bank_ids.iter().chain([&req.form_id]) {
        let r = find(t, id)?;
        if seen.insert(r.source) {
            changes::open_path(p, t, r.source)?;
        }
    }
    Ok(())
}

fn signature(t: &Task, group: &Group) -> Res<String> {
    let mut bytes = Vec::new();
    let mut ids = HashSet::new();
    if group.bank_ids.len() < 2 {
        return Err("合并来源不足".into());
    }
    for id in group.bank_ids.iter().chain([&group.form_id]) {
        let r = find(t, id)?;
        let d = &t.docs[r.source];
        if !ids.insert(id)
            || !d.selected
            || !d.done
            || !d.error.is_empty()
            || d.kind != if id == &group.form_id { "form" } else { "bank" }
            || !matches!(r.state.as_str(), "auto" | "confirmed")
        {
            return Err("合并对账原件已变更".into());
        }
        // Exclude derived conflict pointers and annotations. A new conflict
        // suspends settlement, but must not make a later submission impossible.
        serde_json::to_writer(
            &mut bytes,
            &(
                &t.month,
                (
                    &r.id, r.source, &d.hash, &d.company, &d.kind, r.page, r.end_page,
                ),
                (
                    &r.account,
                    &r.bank,
                    &r.currency,
                    &r.date,
                    &r.amounts,
                    &r.journal,
                ),
            ),
        )
        .map_err(err)?;
    }
    Ok(blake3::hash(&bytes).to_hex().to_string())
}

pub fn guard(t: &Task) -> Res<()> {
    let mut used = HashSet::new();
    for link in &t.combined {
        if !link.current(t)
            || link
                .group
                .bank_ids
                .iter()
                .chain([&link.group.form_id])
                .any(|id| !used.insert(id))
        {
            return Err("原件已参与合并对账，请先在「账户核对 → 合并对账 → 已合并」解除，再修改账户、余额或页码".into());
        }
    }
    Ok(())
}

fn no_drafts(s: &Store, t: &Task, group: &Group) -> Res<()> {
    for id in group.bank_ids.iter().chain([&group.form_id]) {
        if s.read_draft(&t.id, id)?.is_some() {
            return Err("所选账户或调节表还有复核草稿，请先保存或撤销".into());
        }
    }
    Ok(())
}

fn unlink(t: &mut Task, i: usize) -> Link {
    let entry = t.combined.remove(i);
    for old in &entry.prior {
        if let Some(row) = t.rows.iter_mut().find(|r| r.id == old.id) {
            // Identity and amounts were protected; keep unrelated annotations.
            row.date.clone_from(&old.date);
            row.amounts.clone_from(&old.amounts);
            row.blanks.clone_from(&old.blanks);
            row.state.clone_from(&old.state);
        }
    }
    entry
}

pub fn withdraw(s: &Store, t: &mut Task, indices: &[usize]) -> Res<()> {
    for i in (0..t.combined.len()).rev() {
        if t.combined[i].touches(t, indices) {
            let link = unlink(t, i);
            s.log(&t.id, "原件变更解除合并对账", link)?;
        }
    }
    Ok(())
}

pub fn apply(store: &Store, t: &mut Task, value: Value) -> Res<()> {
    if t.closing.closed {
        return Err("请先重开本月再更改合并对账".into());
    }
    let op: Request = serde_json::from_value(value).map_err(err)?;
    if op.action == "undo" {
        let index = t
            .combined
            .iter()
            .position(|l| l.group.form_id == op.form_id)
            .ok_or("此合并关系已解除")?;
        no_drafts(store, t, &t.combined[index].group)?;
        let link = unlink(t, index);
        store.log(&t.id, "解除合并对账", link)?;
        t.conflicts();
        return Ok(());
    }
    if op.action != "link" || !op.verified {
        return Err("请核实同一调节表涵盖所选银行账户和截止日".into());
    }
    let note = op.note.trim();
    if note.is_empty() || note.chars().count() > 1000 {
        return Err("请填写 1 至 1000 字的合并依据".into());
    }
    if op
        .bank_ids
        .iter()
        .chain([&op.form_id])
        .any(|id| linked(t, id))
    {
        return Err("同一份记录不能重复参与合并对账".into());
    }
    let view = data(t);
    let f = view
        .forms
        .iter()
        .find(|f| f.id == op.form_id)
        .ok_or("调节表不可用，请先复核原件")?;
    let members = validate_set(&view, f, &op.bank_ids)?;
    if let Some(g) = view.groups.iter().find(|g| g.form_id == f.id) {
        if !g.warning.is_empty() && g.note.trim() == note {
            return Err("原件与备注存在差异，请核实并填写人工判断依据".into());
        }
        if g.note.trim() == note
            && (members.len() != g.bank_ids.len()
                || members.iter().any(|b| !g.bank_ids.contains(&b.id)))
        {
            return Err("所选账户与备注不同，请核实并填写人工判断依据".into());
        }
    }
    let group = Group {
        bank_ids: op.bank_ids,
        form_id: op.form_id,
        confirmed: true,
        note: note.into(),
        warning: String::new(),
    };
    no_drafts(store, t, &group)?;
    let mut prior = vec![];
    for b in members {
        if t.rows.iter().any(|r| {
            r.state != "excluded"
                && r.id != b.id
                && r.id != f.id
                && norm(&r.account) == norm(&b.account)
                && norm(&r.currency) == b.currency
        }) {
            return Err(format!(
                "账号 {} 还有其他同币种原件，请先核实冲突",
                b.account
            ));
        }
        if !b.opening {
            continue;
        }
        if !op.opening_verified {
            return Err("仅有期初账面余额，请先独立核实截止日对应的期末余额".into());
        }
        let row = t
            .rows
            .iter_mut()
            .find(|r| r.id == b.id)
            .ok_or("找不到原件")?;
        prior.push(row.clone());
        row.amounts = vec![b.amount.clone()];
        row.blanks = vec![false];
        row.date = b.date.clone();
        row.state = "confirmed".into();
    }
    t.conflicts();
    for id in group.bank_ids.iter().chain([&group.form_id]) {
        let r = find(t, id)?;
        if !r.ready()
            || !r
                .validate(crate::scope::valid_cutoff(t, r), &t.docs[r.source].kind)
                .is_empty()
        {
            return Err("选中记录存在冲突或字段不完整，请先核实".into());
        }
    }
    let link = Link {
        signature: signature(t, &group)?,
        group,
        at: now(),
        prior,
    };
    store.log(&t.id, "确认本月合并对账", &link)?;
    t.combined.push(link);
    Ok(())
}
