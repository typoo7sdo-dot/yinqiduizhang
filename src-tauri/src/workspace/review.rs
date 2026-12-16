//! Review commands write the edited row, related exclusions, remembered rules,
//! and their audit entries in the same SQLite transaction.
use crate::{
    engine::{err, Res},
    model::*,
    storage::Store,
};

fn manual(task: &Task, input: &Record) -> Res<Record> {
    let doc = task.docs.get(input.source).ok_or("来源无效")?;
    if !doc.done || !doc.selected {
        return Err("请先识别原件".into());
    }
    let page = input.page.max(1);
    if task.rows.iter().any(|r| {
        r.source == input.source
            && r.page == page
            && r.id.starts_with("manual:")
            && r.state == "draft"
            && r.account.trim().is_empty()
            && r.amounts.iter().all(|v| v.trim().is_empty())
    }) {
        return Err("本页已有未填写的新增记录，请先完成或排除该记录".into());
    }
    let id = format!("manual:{}", chrono::Utc::now().timestamp_micros());
    if task.rows.iter().any(|r| r.id == id) {
        return Err("请稍后重试新增记录".into());
    }
    Ok(Record {
        id,
        source: input.source,
        page: input.page.max(1),
        end_page: input.page.max(1),
        state: "pending".into(),
        amounts: vec![String::new(); if doc.kind == "bank" { 1 } else { 4 }],
        issues: vec!["手工新增，请核对原件".into()],
        ..Default::default()
    })
}

/// Only editable fields come from the desktop. Keep evidence, page identity
/// metadata, adjustment history and all other fields on the persisted record.
fn merge_input(old: &Record, input: Record, doc: &Doc) -> Res<(Record, bool)> {
    let mut edited = Record {
        account: input.account.trim().to_string(),
        currency: norm(&input.currency),
        bank: input.bank,
        date: input.date,
        note: input.note,
        page: input.page,
        end_page: input.end_page,
        amounts: input.amounts,
        blanks: input.blanks,
        ..old.clone()
    };
    if edited.page == 0 || edited.end_page < edited.page || edited.end_page > doc.count.max(1) {
        return Err("请检查来源页码范围".into());
    }
    if edited.amounts.len() != old.amounts.len() {
        return Err("余额项数不符".into());
    }
    edited.blanks.resize(edited.amounts.len(), false);
    for (v, blank) in edited.amounts.iter_mut().zip(&mut edited.blanks) {
        *v = v.trim().to_string();
        if !v.is_empty() {
            *blank = false;
        }
    }
    let pages_changed = old.page != edited.page || old.end_page != edited.end_page;
    let changed_source = pages_changed
        || old.account != edited.account
        || old.currency != edited.currency
        || old.date != edited.date
        || old.bank != edited.bank;
    if changed_source {
        edited.memory_note.clear();
        edited.journal = None;
        edited.journal_evidence.clear();
        edited.journal_note.clear();
        edited.adjustments_confirmed = false;
        if pages_changed {
            edited.opening_balance = None;
            edited.adjustments = vec![None; 4];
            edited.adjustment_notes = vec!["页码范围已更改，需核实调节项目".into()];
        }
    }
    Ok((edited, changed_source))
}

fn exclude_peers(store: &Store, task: &mut Task, old: &Record, changed_source: bool) -> Res<()> {
    let doc = &task.docs[old.source];
    if changed_source
        || old.conflict.is_empty()
        || norm(&old.bank).is_empty()
        || norm(&doc.company).is_empty()
    {
        return Err("仅可选用身份和页码未变、银行和公司明确的冲突记录，请逐条复核".into());
    }
    // The peer list has been recomputed from the current database revision.
    for peer in task
        .rows
        .iter_mut()
        .filter(|r| old.conflict.contains(&r.id))
    {
        let source = &task.docs[peer.source];
        if norm(&source.company) != norm(&doc.company)
            || source.kind != doc.kind
            || norm(&peer.bank) != norm(&old.bank)
            || norm(&peer.account) != norm(&old.account)
            || norm(&peer.currency) != norm(&old.currency)
            || peer.date != old.date
        {
            return Err("冲突记录的公司、银行、账号、币种或账期不同，请逐条核实".into());
        }
        if store.read_draft(&task.id, &peer.id)?.is_some() {
            return Err("其他来源有未提交的复核草稿，请先保存或撤销草稿".into());
        }
        let before = peer.clone();
        peer.state = "excluded".into();
        peer.conflict.clear();
        peer.conflict_kind.clear();
        peer.retain_separate = false;
        store.log(&task.id, "exclude", (&before, &*peer))?;
    }
    Ok(())
}

fn remember_rules(store: &Store, task: &mut Task, edited: &Record) -> Res<()> {
    let mut rules = store.rules()?;
    let doc = &task.docs[edited.source];
    if !edited.bank.is_empty() {
        for alias in std::iter::once(&edited.raw_account)
            .chain(&edited.aliases)
            .filter(|s| !s.is_empty())
        {
            let key = rule_key(doc, edited, alias);
            if rules
                .accounts
                .get(&key)
                .is_some_and(|a| a != &edited.account)
            {
                return Err("已有不同的账号档案，请先在账户档案中移除原映射或取消记忆".into());
            }
            rules.accounts.insert(key, edited.account.clone());
        }
    }
    if !edited.layout.is_empty() && doc.kind == "form" {
        for &i in &edited.dash {
            if edited.blanks[i]
                || edited.amounts[i]
                    .parse::<rust_decimal::Decimal>()
                    .is_ok_and(|v| v.is_zero())
            {
                rules.dash.insert(
                    dash_key(doc, edited, i),
                    if edited.blanks[i] { "blank" } else { "0" }.into(),
                );
            }
        }
    }
    store.set_rules(&rules)?;
    for row in &mut task.rows {
        let manually_linked = task
            .manual_links
            .iter()
            .any(|l| l.state == "linked" && (l.bank_id == row.id || l.form_id == row.id));
        if row.id != edited.id && row.state == "pending" && !manually_linked {
            row.apply(&task.docs[row.source], &rules, &task.month)
        }
    }
    Ok(())
}

impl Store {
    pub fn review(
        &self,
        id: &str,
        updated: &str,
        input: Record,
        action: &str,
        remember: bool,
    ) -> Res<Task> {
        let tx = self.0.unchecked_transaction().map_err(err)?;
        let mut task = self.load_current(id, updated)?;
        if task.closing.closed {
            return Err("本月已月结，请先重开本月再复核".into());
        }
        let (pos, input) = if action == "add" {
            let created = manual(&task, &input)?;
            task.rows.push(created.clone());
            (task.rows.len() - 1, created)
        } else {
            let index = task
                .rows
                .iter()
                .position(|r| r.id == input.id)
                .ok_or("未找到记录")?;
            (index, input)
        };
        let old = task.rows[pos].clone();
        if (old.state == "excluded") != (action == "restore") {
            return Err("这条记录的排除状态已变更，请刷新后重试".into());
        }
        let doc = &task.docs[old.source];
        let (mut edited, changed_source) = merge_input(&old, input, doc)?;
        match action {
            "confirm" | "choose" => {
                let issues = edited.validate(crate::scope::valid_cutoff(&task, &edited), &doc.kind);
                if !issues.is_empty() {
                    return Err(issues.join(" · "));
                }
                if action == "choose" {
                    if old.conflict_kind == "duplicate"
                        && (edited.amounts != old.amounts
                            || (0..edited.amounts.len()).any(|i| {
                                edited.blanks.get(i).copied().unwrap_or_default()
                                    != old.blanks.get(i).copied().unwrap_or_default()
                            }))
                    {
                        return Err("余额已修改，请先确认更正，再重新核实重复项".into());
                    }
                    exclude_peers(self, &mut task, &old, changed_source)?;
                    edited.retain_separate = false;
                }
                edited.state = "confirmed".into();
                if remember {
                    remember_rules(self, &mut task, &edited)?;
                }
            }
            "exclude" => edited.state = "excluded".into(),
            "restore" => {
                edited.duplicate_of.clear();
                edited.retain_separate = true;
                edited.state = "draft".into();
            }
            "add" | "draft" => edited.state = "draft".into(),
            _ => return Err("未知操作".into()),
        }
        task.rows[pos] = edited;
        self.clear_draft(id, &old.id)?;
        if action == "confirm" {
            self.fold_duplicates(&mut task, Some(old.source))?;
        }
        self.save(&mut task)?;
        if action == "choose" && !task.rows[pos].ready() {
            return Err("应用记忆规则后出现新冲突，本次选用已撤销，请逐条核实".into());
        }
        self.log(id, action, (&old, &task.rows[pos]))?;
        tx.commit().map_err(err)?;
        Ok(task)
    }

    pub fn supplement(
        &self,
        id: &str,
        updated: &str,
        row_id: &str,
        values: Vec<String>,
    ) -> Res<Task> {
        let tx = self.0.unchecked_transaction().map_err(err)?;
        let mut task = super::completed(self, id, updated)?;
        let checks = crate::matching::reconcile(&task);
        let r = task
            .rows
            .iter_mut()
            .find(|r| r.id == row_id)
            .ok_or("记录不存在")?;
        if !r.ready() {
            return Err("请先完成来源记录复核并解决冲突".into());
        }
        let before = r.clone();
        match task.docs[r.source].kind.as_str() {
            "bank" if matches!(values.len(), 1 | 3) => {
                if !checks
                    .iter()
                    .any(|c| c.banks.len() == 1 && c.banks[0] == r.id && c.forms.is_empty())
                {
                    return Err("该账户需使用调节表中的日记账余额".into());
                }
                let v = values[0].trim();
                r.journal_evidence.clear();
                r.journal_note.clear();
                if !v.is_empty() && values.len() == 3 {
                    let evidence = values[1].trim();
                    let note = values[2].trim();
                    if evidence.is_empty() || note.is_empty() {
                        return Err("请填写日记账来源和复核意见".into());
                    }
                    r.journal_evidence = evidence.into();
                    r.journal_note = note.into();
                }
                r.journal = if v.is_empty() {
                    None
                } else {
                    Some(
                        crate::matching::amount(v)
                            .ok_or("请填写有效的日记账余额")?
                            .to_string(),
                    )
                };
            }
            "form" if values.len() == 4 => {
                let mut items = vec![];
                for v in values {
                    let value = crate::matching::amount(&v)
                        .filter(|n| !n.is_sign_negative())
                        .ok_or("调节项请填写非负金额，无发生填 0，无法确认请勿提交")?;
                    items.push(Some(value.to_string()));
                }
                r.adjustments = items;
                r.adjustments_confirmed = true;
            }
            _ => return Err("输入项目数量不正确".into()),
        }
        self.log(id, "对账补录", (&before, &*r))?;
        self.save(&mut task)?;
        tx.commit().map_err(err)?;
        Ok(task)
    }
}
