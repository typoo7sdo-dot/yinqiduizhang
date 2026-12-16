//! Project-local recovery buffers never count as accepted review evidence.
use super::{encode, Store};
use crate::{
    engine::{err, Res},
    Record,
};
use rusqlite::{params, OptionalExtension};

impl Store {
    pub fn read_draft(&self, id: &str, record: &str) -> Res<Option<Record>> {
        let data: Option<(String, String)> = self
            .0
            .query_row(
                "SELECT original,data FROM drafts WHERE task=? AND record=?",
                params![id, record],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(err)?;
        let Some((original, data)) = data else {
            return Ok(None);
        };
        let mut old: Record = serde_json::from_str(&original).map_err(err)?;
        let mut draft: Record = serde_json::from_str(&data).map_err(err)?;
        // A pre-0.7 draft has no classification. Preserve full source and peer checks.
        let task = self.load(id)?;
        let Some(current) = task.rows.iter().find(|r| r.id == record) else {
            return Ok(None);
        };
        old.conflict_kind.clone_from(&current.conflict_kind);
        draft.conflict_kind.clone_from(&current.conflict_kind);
        if old.id != record
            || draft.id != record
            || draft.source != old.source
            || old.state == "excluded"
            || current != &old
        {
            return Ok(None);
        }
        Ok(Some(draft))
    }
    pub fn write_draft(&self, id: &str, original: &Record, row: Option<&Record>) -> Res<()> {
        let tx = self.0.unchecked_transaction().map_err(err)?;
        if let Some(draft) = row {
            if draft.id != original.id
                || draft.source != original.source
                || original.state == "excluded"
                || !self.load(id)?.rows.contains(original)
            {
                return Err("原件记录已更新，不能暂存旧版本的修改".into());
            }
            self.0
                .execute(
                    "INSERT OR REPLACE INTO drafts(task,record,original,data) VALUES(?,?,?,?)",
                    params![id, original.id, encode(original)?, encode(draft)?],
                )
                .map_err(err)?;
        } else {
            let mut legacy = original.clone();
            legacy.conflict_kind.clear();
            self.0
                .execute(
                    "DELETE FROM drafts WHERE task=? AND record=? AND original IN (?,?)",
                    params![id, original.id, encode(original)?, encode(legacy)?],
                )
                .map_err(err)?;
        }
        tx.commit().map_err(err)
    }
    pub fn clear_draft(&self, id: &str, record: &str) -> Res<()> {
        self.0
            .execute(
                "DELETE FROM drafts WHERE task=? AND record=?",
                params![id, record],
            )
            .map_err(err)?;
        Ok(())
    }
}

#[test]
fn buffers_do_not_change_conclusions_or_replay_on_replaced_rows() {
    use crate::{Doc, Task};
    let store = Store::open(std::path::Path::new(":memory:")).unwrap();
    let mut t = Task {
        id: "2026-11".into(),
        month: "2026-11".into(),
        docs: vec![Doc::default()],
        rows: vec![Record {
            id: "0".into(),
            account: "A".into(),
            ..Default::default()
        }],
        ..Default::default()
    };
    store.save(&mut t).unwrap();
    let orig = t.rows[0].clone();
    let mut draft = orig.clone();
    draft.account = "B".into();
    store.write_draft(&t.id, &orig, Some(&draft)).unwrap();
    assert_eq!(store.read_draft(&t.id, "0").unwrap(), Some(draft.clone()));
    assert_eq!(store.load(&t.id).unwrap().rows[0], orig);
    store.write_draft(&t.id, &orig, None).unwrap();
    assert!(store.read_draft(&t.id, "0").unwrap().is_none());
    store.write_draft(&t.id, &orig, Some(&draft)).unwrap();
    t.rows[0].account = "C".into();
    store.save(&mut t).unwrap();
    assert!(store.read_draft(&t.id, "0").unwrap().is_none());
    assert!(store.write_draft(&t.id, &orig, Some(&draft)).is_err());
}
