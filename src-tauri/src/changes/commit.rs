use super::*;

// Simulate the precise same withdrawal and rule application in a rolled-back
// database transaction. Never let a pre-withdrawal alias appear as confirmed
// in the replacement preview.
pub(super) fn recognize(s: &Store, t: &mut Task, mut doc: Doc, pg: Pages) -> Res<usize> {
    let i = t.docs.len();
    let rows = engine::rows(&mut doc, i, &t.month, Ok(pg), &s.rules()?);
    if rows
        .iter()
        .any(|r| t.rows.iter().any(|existing| existing.id == r.id))
    {
        return Err("记录标识已被使用".into());
    }
    t.docs.push(doc);
    t.rows.extend(rows);
    t.conflicts();
    s.fold_duplicates(t, Some(i))?;
    crate::memory::on_import(s, t, i)?;
    Ok(i)
}
pub(super) fn preview_rows(
    s: &Store,
    t: &Task,
    indices: &[usize],
    mut doc: Doc,
    name: &str,
    pg: Pages,
) -> Res<Vec<Record>> {
    let tx = s.0.unchecked_transaction().map_err(err)?;
    s.require_current(&t.id, &t.updated)?;
    let mut workspace = t.clone();
    workspace.closing.closed = false;
    if !indices.is_empty() {
        withdraw::apply(s, &mut workspace, indices)?;
        workspace.rows.retain(|r| !indices.contains(&r.source));
        for &i in indices {
            workspace.docs[i].selected = false;
        }
        workspace.conflicts();
    }
    doc.path = name.into();
    let i = recognize(s, &mut workspace, doc, pg)?;
    let output = workspace
        .rows
        .into_iter()
        .filter(|r| r.source == i)
        .collect();
    tx.rollback().map_err(err)?;
    Ok(output)
}

impl Prepared {
    fn validate(&self, p: &Project, t: &Task, s: &Store) -> Res<()> {
        if guard(s, t)? != self.draft_guard {
            return Err("预览后草稿或账户规则已变化，请重新预览".into());
        }
        for (index, digest) in &self.observed {
            if current_hash(p, t, *index)? != *digest {
                return Err("预览后原件再次变化，请重新预览".into());
            }
        }
        if let Some(d) = &self.new {
            disk::verify(Path::new(&d.path), &d.hash)?;
        }
        Ok(())
    }
}

pub fn commit(p: &Project, op: Prepared, token: &str, reopen: bool, merge: bool) -> Res<Task> {
    if op.preview.token != token || (!op.preview.merge.is_empty() && !merge) {
        return Err("请核对预览并明确确认合并失效记录".into());
    }
    let s = p.db()?;
    recover(p, &s)?;
    let mut t = s.load_current(&op.id, &op.updated)?;
    let action = op.preview.action.as_str();
    if t.closing.closed && !reopen {
        return Err("请先确认重开本月核对，历史版本会保留".into());
    }
    op.validate(p, &t, &s)?;
    let backup = p.backup()?;
    let backup = project::relative(&p.root, &backup)?;
    let tx =
        rusqlite::Transaction::new_unchecked(&s.0, TransactionBehavior::Immediate).map_err(err)?;
    s.require_current(&op.id, &op.updated)?;
    op.validate(p, &t, &s)?;
    let mut plan = disk::Plan::new(p, &t);
    let keep = action == "keep";
    let accept = action == "accept";
    let mut retiring = op.preview.merge.clone();
    if !keep && !accept {
        retiring.extend(op.active)
    }
    if t.closing.closed {
        t.closing.closed = false;
        t.closing.reopened = "原件变更后重开本月核对".into();
        s.log(&t.id, "重开月结", &t.closing.reopened)?;
    }

    // If the new version already occupies the registered path, it stays
    // there. Otherwise move the actual bytes to safety before publication.
    let mut archived = HashMap::new();
    let mut installed = None;
    let mut moves = vec![];
    for (i, h) in &op.observed {
        let Some(hash) = h else { continue };
        let old = &t.docs[*i];
        if Some(*i) == op.active {
            if accept {
                continue;
            }
            if op.new.as_ref().is_some_and(|v| {
                v.hash == *hash
                    && archive::extension(Path::new(&old.path))
                        .eq_ignore_ascii_case(archive::extension(Path::new(&v.path)))
            }) {
                installed = Some(old.path.clone());
                continue;
            }
        }
        let path = plan.archive(
            p,
            old,
            hash,
            action == "remove" || op.preview.merge.contains(i),
        )?;
        moves.push((old.path.clone(), path.clone(), hash.clone()));
        archived.insert(hash.clone(), path);
    }
    for &i in &retiring {
        let doc = &t.docs[i];
        let path = archived.get(&doc.hash).cloned().or_else(|| {
            disk::existing(p, &t.month, doc).and_then(|v| project::relative(&p.root, &v).ok())
        });
        let entry = Archived {
            index: i,
            doc: doc.clone(),
            at: now(),
            path,
            action: if op.preview.merge.contains(&i) {
                "合并失效记录"
            } else if action == "remove" {
                "已移除"
            } else if action == "restore" {
                "恢复前版本"
            } else if action == "rescan" {
                "重新识别前"
            } else {
                "已替换"
            }
            .into(),
            drafts: drafts(&s, &t, i)?,
            rows: t.rows.iter().filter(|r| r.source == i).cloned().collect(),
        };
        s.log(&t.id, "原件版本", &entry)?;
        for r in &entry.rows {
            s.clear_draft(&t.id, &r.id)?;
        }
    }
    if !retiring.is_empty() {
        withdraw::apply(&s, &mut t, &retiring)?;
        t.rows.retain(|r| !retiring.contains(&r.source));
        for &i in &retiring {
            t.docs[i].selected = false;
        }
        t.conflicts();
    }
    let mut new_index = None;
    if accept {
        t.docs[op.index].pending_replace = false;
    }
    if let Some(mut d) = op.new {
        let src = PathBuf::from(&d.path);
        disk::retain(p, &t.month, &d, &src)?;
        if installed.is_none() && !keep && action == "replace" {
            // An untracked input placed by the user can be adopted directly.
            if let Ok(relative) = project::relative(&p.root, &src) {
                let (y, m) = t.month.split_once('-').unwrap();
                let area = if d.kind == "bank" {
                    project::BANK
                } else {
                    project::FORM
                };
                if relative.starts_with(&format!("{y}年/{m}月/{area}/"))
                    && !t
                        .docs
                        .iter()
                        .any(|v| v.selected && v.path.eq_ignore_ascii_case(&relative))
                    && !moves.iter().any(|(path, _, _)| *path == relative)
                {
                    installed = Some(relative);
                }
            }
        }
        let dest = match installed {
            Some(path) => path,
            None => plan.place(
                p,
                &t,
                &d,
                &src,
                &op.preview.name,
                keep.then_some(&t.docs[op.index].path),
            )?,
        };
        if keep {
            if t.docs[op.index].path != dest {
                return Err("恢复位置与登记不符".into());
            }
            t.docs[op.index].pending_replace = true;
            new_index = Some(op.index);
        } else {
            d.path = dest;
            let pg = op.pages.ok_or("预览已过期，请重新选择文件")?;
            s.cache_pages(&d, &pg)?;
            let i = recognize(&s, &mut t, d, pg)?;
            if !t
                .rows
                .iter()
                .filter(|r| r.source == i)
                .eq(op.preview.rows.iter())
            {
                return Err("原件识别结果或匹配依据与预览不一致，请重新预览".into());
            }
            new_index = Some(i);
        }
    }
    s.save(&mut t)?;
    s.log(&t.id,"单据变更",serde_json::json!({"txid":plan.txid,"action":action,"source":op.index,"retired":retiring,"new":new_index,"moves":moves,"backup":backup,"at":now()}))?;
    let result = (|| -> Res<()> {
        plan.run(p)?;
        if let Some(i) = new_index {
            let d = &t.docs[i];
            disk::verify(&disk::active_path(p, &t, d)?, &d.hash)?;
        }
        tx.commit().map_err(err)
    })();
    let recovery = recover(p, &s);
    match (result, recovery) {
        (Err(e), Err(r)) => Err(format!(
            "{e}。原件回退待处理，请保留项目备份并重新打开项目。{r}"
        )),
        (Err(e), _) => Err(e),
        (Ok(()), _) => Ok(t),
    }
}
