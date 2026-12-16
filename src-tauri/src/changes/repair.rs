//! Offline maintenance command for an overwritten, still registered document
//! with exactly one dangling failed import. Uses the same guarded change as UI.
use super::*;
pub fn restore_original(args: Vec<std::ffi::OsString>) -> Res<()> {
    let [root, task, slot, old, failed, revision] = args.as_slice() else {
        return Err("需要项目、月份、原件序号、原件副本、失效序号及任务版本".into());
    };
    let index: usize = slot.to_string_lossy().parse().map_err(err)?;
    let dup: usize = failed.to_string_lossy().parse().map_err(err)?;
    let p = project::open(Path::new(root))?;
    let s = p.db()?;
    let t = s.load_current(&task.to_string_lossy(), &revision.to_string_lossy())?;
    let doc = t.docs.get(index).ok_or("未找到原件")?;
    let extra = t.docs.get(dup).ok_or("未找到失效记录")?;
    let issues = status(&p, &t);
    if t.closing.closed
        || issues.len() != 2
        || !issues
            .iter()
            .any(|v| v.index == index && v.state == "changed")
        || !issues
            .iter()
            .any(|v| v.index == dup && v.state == "missing")
        || !doc.done
        || !doc.error.is_empty()
        || doc.count == 0
    {
        return Err("项目状态与预检不符，停止恢复".into());
    }
    let op = prepare(&p, &t, index, "keep", Some(PathBuf::from(old)), |_| {
        Err("不应重新识别原件".into())
    })?;
    if op.preview.merge != [dup]
        || op.preview.manual + op.preview.pairs + op.preview.tracking + op.preview.drafts != 0
    {
        return Err("失效记录或人工数据与预检不符，已取消".into());
    }
    let current = disk::active_path(&p, &t, doc)?;
    let original = Path::new(old);
    let dir = project::subdir(
        &project::resolve(&p.root, "项目备份")?,
        &format!(
            "原件恢复前_{}",
            chrono::Local::now().format("%Y%m%d_%H%M%S_%6f")
        ),
    )?;
    for (from, hash, label) in [
        (original, &doc.hash, "核验旧版"),
        (&current, &extra.hash, "待换新原文件"),
    ] {
        disk::verify(from, hash)?;
        let to = project::resolve(&dir, &format!("{label}.{}", archive::extension(from)))?;
        disk::copy_verified(from, &to, hash)?;
    }
    let token = op.preview.token.clone();
    let result = commit(&p, op, &token, false, true)?;
    let expected: Vec<_> = t.rows.iter().filter(|r| r.source != dup).cloned().collect();
    if !status(&p, &result).is_empty()
        || !result.docs[index].pending_replace
        || result.docs[dup].selected
        || result.rows != expected
        || result.docs.iter().enumerate().any(|(i, d)| {
            i != index
                && i != dup
                && serde_json::to_value(&t.docs[i]).ok() != serde_json::to_value(d).ok()
        })
    {
        return Err("变更已提交，复核发现差异，请检查备份".into());
    }
    let snapshot = crate::workspace::snapshot(&s, &result.id, &result.updated)?;
    println!(
        "已核实有效原件 {}，原记录保留 {}，待换新 {}，复核组 {}，异常指纹 0",
        result.docs.iter().filter(|d| d.selected).count(),
        result.rows.len(),
        result
            .docs
            .iter()
            .filter(|d| d.selected && d.pending_replace)
            .count(),
        snapshot.checks.len()
    );
    println!("文件备份 {}", dir.display());
    Ok(())
}
