//! Fold only in a write transaction after checking the active project and sources.
//! Reading history, rendering previews and exporting are deliberately read-only.
use crate::{
    duplicates,
    engine::{err, Res},
    storage::Store,
    Task,
};
use std::collections::HashSet;

impl Store {
    /// On first opening an older month, keep all excluded rows and their original
    /// evidence. Never silently rewrite a sealed month or overwrite a concurrent edit.
    pub(crate) fn open_duplicates(&self, task: &mut Task) -> Res<usize> {
        if task.closing.closed || !task.rows.iter().any(|r| !r.conflict.is_empty()) {
            return Ok(0);
        }
        let tx = self.0.unchecked_transaction().map_err(err)?;
        self.require_current(&task.id, &task.updated)?;
        let count = self.fold_duplicates(task, None)?;
        if count > 0 {
            self.save(task)?;
        }
        tx.commit().map_err(err)?;
        Ok(count)
    }

    /// For recognition and review, restrict changes to the verified document.
    pub(crate) fn fold_duplicates(&self, task: &mut Task, source: Option<usize>) -> Res<usize> {
        if task.closing.closed {
            return Ok(0);
        }
        debug_assert!(!self.0.is_autocommit());
        task.conflicts();
        if !task.rows.iter().any(|r| !r.conflict.is_empty()) {
            return Ok(0);
        }
        let mut protected = self
            .0
            .prepare("SELECT record FROM drafts WHERE task=?")
            .map_err(err)?
            .query_map([&task.id], |row| row.get::<_, String>(0))
            .map_err(err)?
            .collect::<Result<HashSet<_>, _>>()
            .map_err(err)?;
        protected.extend(
            task.rows
                .iter()
                .filter(|r| r.retain_separate)
                .map(|r| r.id.clone()),
        );
        let removed = match source {
            None => duplicates::fold(task, &protected),
            Some(_) => duplicates::fold_source(task, &protected, source),
        };
        if !removed.is_empty() {
            // Store the actual copies and the retained record, even if the original
            // document is later rescanned and the rows are replaced.
            for (id, kept) in &removed {
                let find = |key: &str| {
                    task.rows
                        .iter()
                        .find(|r| r.id == key)
                        .ok_or("找不到去重记录")
                };
                self.log(&task.id, "同页自动去重", (find(id)?, find(kept)?))?;
            }
            task.conflicts();
        }
        Ok(removed.len())
    }
}

#[cfg(test)]
mod tests;
