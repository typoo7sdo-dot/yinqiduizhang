//! Reuse only verified page text, never the previous month's parsed balances,
//! decisions, or account mappings. The formats below share the same Pages schema.
use super::Store;
use crate::{
    engine::{err, Pages, Res},
    storage::encode,
    Doc, Task,
};
use rusqlite::{params, OptionalExtension};

const PAGE_VERSIONS: [&str; 10] = [
    env!("CARGO_PKG_VERSION"),
    "0.9.1",
    "0.9.0",
    "0.8.0",
    "0.7.0",
    "0.6.0",
    "0.3.0",
    "0.2.0",
    "0.1.0",
    "v1",
];

fn cache_key(doc: &Doc, version: &str) -> String {
    format!("{version}-{}-{}", doc.kind, doc.hash)
}

impl Store {
    pub fn cached_pages(&self, doc: &Doc) -> Res<Option<Pages>> {
        if doc.hash.is_empty() {
            return Ok(None);
        }
        for version in PAGE_VERSIONS {
            let data: Option<String> = self
                .0
                .query_row(
                    "SELECT data FROM cache WHERE key=?",
                    [cache_key(doc, version)],
                    |r| r.get(0),
                )
                .optional()
                .map_err(err)?;
            let Some(pages) = data.and_then(|s| serde_json::from_str::<Pages>(&s).ok()) else {
                continue;
            };
            let count = pages.texts.len();
            if count == 0
                || !pages.warnings.is_empty()
                || (!pages.sheets.is_empty() && pages.sheets.len() != count)
                || pages.scanned.iter().any(|&p| p == 0 || p > count)
            {
                continue;
            }
            if doc.done
                && (doc.count != count
                    || doc.sheets != pages.sheets
                    || doc.scanned != pages.scanned)
            {
                continue;
            }
            return Ok(Some(pages));
        }
        Ok(None)
    }

    pub fn cache_pages(&self, doc: &Doc, pages: &Pages) -> Res<()> {
        if !doc.hash.is_empty() && pages.warnings.is_empty() && !pages.texts.is_empty() {
            self.0
                .execute(
                    "INSERT OR REPLACE INTO cache VALUES(?,?)",
                    params![cache_key(doc, PAGE_VERSIONS[0]), encode(pages)?],
                )
                .map_err(err)?;
        }
        Ok(())
    }

    /// Only hydrate legacy rows missing the adjustment fields entirely.
    /// An explicit unknown, a changed page range, or an existing manual
    /// confirmation must never be replaced by another version's parser.
    pub(super) fn restore_adjustments(&self, task: &mut Task) -> Res<()> {
        for (i, doc) in task
            .docs
            .iter()
            .enumerate()
            .filter(|(_, d)| d.done && d.kind == "form")
        {
            let mut rows = task
                .rows
                .iter_mut()
                .filter(|r| {
                    r.source == i
                        && r.adjustments.is_empty()
                        && !r.adjustments_confirmed
                        && !r.raw_account.is_empty()
                        && !r.id.starts_with("manual:")
                })
                .peekable();
            if rows.peek().is_none() {
                continue;
            }
            let Some(pages) = self.cached_pages(doc)? else {
                continue;
            };
            let raw = crate::forms::parse(&pages.texts, &task.month);
            for row in rows {
                let mut matches = raw.iter().filter(|parsed| {
                    parsed.page == row.page
                        && parsed.end_page == row.end_page
                        && parsed.account == row.raw_account
                        && parsed.currency == row.currency
                        && parsed.date == row.date
                });
                if let (Some(parsed), None) = (matches.next(), matches.next()) {
                    row.adjustments = parsed.adjustments.clone();
                    row.adjustment_notes = parsed.adjustment_notes.clone();
                }
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{engine, Rules};
    use std::path::Path;

    fn sample(version: &str) -> (Store, Task) {
        let store = Store::open(Path::new(":memory:")).unwrap();
        let pages = Pages {
            texts: vec!["银行余额调节表\n开户银行：测试 币种：美元 账号：000001\n截止日：2024.02.29\n企业日记账余额 12 银行余额 20\n加：银行已收，企业未收 8 加：企业已收，银行未收 0\n减：银行已付，企业未付 0 减：企业已付，银行未付 0\n企业调节后余额 20 银行调节后余额 20".into()],
            ..Default::default()
        };
        let mut doc = Doc {
            path: "test.pdf".into(),
            hash: "test-fingerprint".into(),
            kind: "form".into(),
            selected: true,
            ..Default::default()
        };
        store
            .0
            .execute(
                "INSERT INTO cache VALUES(?,?)",
                params![cache_key(&doc, version), encode(&pages).unwrap()],
            )
            .unwrap();
        let mut rows = engine::rows(&mut doc, 0, "2024-02", Ok(pages), &Rules::default());
        rows[0].adjustments.clear();
        rows[0].adjustment_notes.clear();
        let mut task = Task {
            id: "legacy".into(),
            month: "2024-02".into(),
            docs: vec![doc],
            rows,
            ..Default::default()
        };
        store.save(&mut task).unwrap();
        (store, task)
    }

    #[test]
    fn page_text_rehydrates_legacy_tasks_without_rewriting_originals() {
        for version in ["0.6.0", "0.1.0", "0.2.0", "v1"] {
            let (store, task) = sample(version);
            let original = store.data(&task.id).unwrap();
            let restored = store.load(&task.id).unwrap();
            assert_eq!(
                restored.rows[0].adjustments,
                ["8", "0", "0", "0"].map(|n| Some(n.to_string()))
            );
            assert_eq!(store.data(&task.id).unwrap(), original);
            assert_eq!(restored.updated, task.updated);
            let copy = Store::open(Path::new(":memory:")).unwrap();
            assert_eq!(copy.import_backup(&store).unwrap(), 1);
            assert_eq!(
                copy.load(&copy.list().unwrap()[0].id).unwrap().rows,
                restored.rows
            );
        }
    }

    #[test]
    fn incompatible_pages_and_manual_decisions_do_not_use_cached_amounts() {
        let (store, original) = sample("0.2.0");
        for n in 0..7 {
            let mut t = original.clone();
            match n {
                0 => t.rows[0].raw_account.push('1'),
                1 => t.docs[0].hash.push('0'),
                2 => t.docs[0].scanned.push(1),
                3 => t.rows[0].id = "manual:1".into(),
                4 => t.rows[0].adjustments = vec![None; 4],
                5 => t.rows[0].adjustments_confirmed = true,
                _ => t.rows[0].end_page = 2,
            }
            store.save(&mut t).unwrap();
            assert_eq!(store.load(&t.id).unwrap().rows, t.rows);
        }
    }
}
