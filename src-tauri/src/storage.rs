mod dedup;
mod drafts;
mod pages;

use crate::{
    engine::{err, Res},
    *,
};
use rusqlite::{params, Connection, OptionalExtension};
use serde::Serialize;
use std::path::Path;
pub struct Store(pub Connection);
const STAMP: &str = "%Y-%m-%d %H:%M:%S%.6f";
pub fn now() -> String {
    chrono::Local::now().format(STAMP).to_string()
}

// The timestamp doubles as a revision for legacy tasks. Two saves can occur
// within one tick of the system clock, especially during cached recognition.
fn next_revision(previous: &str) -> String {
    let current = now();
    if current.as_str() <= previous {
        if let Ok(stamp) = chrono::NaiveDateTime::parse_from_str(previous, STAMP) {
            if let Some(next) = stamp.checked_add_signed(chrono::Duration::microseconds(1)) {
                return next.format(STAMP).to_string();
            }
        }
    }
    current
}
fn verify_revision(actual: &str, expected: &str) -> Res<()> {
    if expected.is_empty() || actual != expected {
        return Err("任务已更新，请从历史任务重新打开后再操作".into());
    }
    Ok(())
}
#[derive(Serialize)]
pub struct Summary {
    pub id: String,
    pub month: String,
    pub updated: String,
    pub files: usize,
    pub done: usize,
    pub ready: usize,
    pub total: usize,
}
pub fn encode(v: impl Serialize) -> Res<String> {
    serde_json::to_string(&v).map_err(err)
}
impl Store {
    pub fn open(path: &Path) -> Res<Self> {
        let c = Connection::open(path).map_err(err)?;
        c.busy_timeout(std::time::Duration::from_secs(10))
            .map_err(err)?;
        c.execute_batch(
            "PRAGMA journal_mode=WAL;
 CREATE TABLE IF NOT EXISTS tasks(id TEXT PRIMARY KEY, data TEXT NOT NULL);
 CREATE TABLE IF NOT EXISTS logs(task TEXT, created TEXT, action TEXT, payload TEXT);
 CREATE TABLE IF NOT EXISTS config(id INTEGER PRIMARY KEY,data TEXT);
 CREATE TABLE IF NOT EXISTS drafts(task TEXT NOT NULL, record TEXT NOT NULL, original TEXT NOT NULL, data TEXT NOT NULL, PRIMARY KEY(task,record));
 CREATE TABLE IF NOT EXISTS cache(key TEXT PRIMARY KEY, data TEXT NOT NULL);",
        )
        .map_err(err)?;
        Ok(Self(c))
    }
    fn data(&self, id: &str) -> Res<String> {
        self.0
            .query_row("SELECT data FROM tasks WHERE id=?", [id], |r| r.get(0))
            .map_err(err)
    }

    /// Recompute conflicts on load for older snapshots that did not store them.
    /// Validate source indices before indexing either the preview or the matcher.
    fn decode(data: &str) -> Res<Task> {
        let mut task: Task = serde_json::from_str(data).map_err(err)?;
        let mut ids = std::collections::HashSet::new();
        for row in &task.rows {
            if row.source >= task.docs.len() || !ids.insert(&row.id) {
                return Err("任务中存在无效的来源或重复记录标识".into());
            }
        }
        task.conflicts();
        Ok(task)
    }

    pub fn load(&self, id: &str) -> Res<Task> {
        let mut task = Self::decode(&self.data(id)?)?;
        self.restore_adjustments(&mut task)?;
        crate::duplicates::classify(&mut task);
        Ok(task)
    }

    // All carry-over decisions use the same edition. Editing a reminder or
    // importing an old backup must not move it ahead of a newer close.
    pub fn latest_period(&self, month: &str) -> Res<Option<Task>> {
        let id: Option<String> = self
            .0
            .query_row(
                "SELECT id FROM tasks WHERE json_extract(data, '$.month') = ?1
             ORDER BY json_extract(data, '$.closing.versions[#-1].at') DESC,
                      json_extract(data, '$.closing.closed') DESC,
                      json_extract(data, '$.scope.confirmed') DESC,
                      CASE WHEN json_extract(data, '$.closing.versions[#-1].at') IS NULL
                           THEN json_extract(data, '$.updated') END DESC, id ASC LIMIT 1",
                [month],
                |row| row.get(0),
            )
            .optional()
            .map_err(err)?;
        id.map(|id| self.load(&id)).transpose()
    }

    /// Call within the write transaction when updating the returned task.
    pub fn load_current(&self, id: &str, updated: &str) -> Res<Task> {
        let task = self.load(id)?;
        verify_revision(&task.updated, updated)?;
        Ok(task)
    }

    /// Check again after a long-running operation without reprocessing pages.
    pub fn require_current(&self, id: &str, updated: &str) -> Res<()> {
        #[derive(serde::Deserialize)]
        struct Revision {
            updated: String,
        }
        let revision: Revision = serde_json::from_str(&self.data(id)?).map_err(err)?;
        verify_revision(&revision.updated, updated)
    }
    pub fn list(&self) -> Res<Vec<Summary>> {
        let mut st = self
            .0
            .prepare("SELECT data FROM tasks ORDER BY id DESC")
            .map_err(err)?;
        let mut out = vec![];
        for item in st.query_map([], |r| r.get::<_, String>(0)).map_err(err)? {
            let t = Self::decode(&item.map_err(err)?)?;
            out.push(Summary {
                id: t.id,
                month: t.month,
                updated: t.updated,
                files: t.docs.iter().filter(|d| d.selected).count(),
                done: t.docs.iter().filter(|d| d.selected && d.done).count(),
                ready: t.rows.iter().filter(|r| r.ready()).count(),
                total: t.rows.len(),
            });
        }
        Ok(out)
    }
    pub fn log(&self, id: &str, action: &str, payload: impl Serialize) -> Res<()> {
        self.0
            .execute(
                "INSERT INTO logs VALUES(?,?,?,?)",
                params![id, now(), action, encode(payload)?],
            )
            .map_err(err)?;
        Ok(())
    }
    pub fn save(&self, t: &mut Task) -> Res<()> {
        crate::manual::guard(t)?;
        crate::combined::guard(t)?;
        t.conflicts();
        crate::monthly::check_seal(t)?;
        t.updated = next_revision(&t.updated);
        self.0
            .execute(
                "INSERT OR REPLACE INTO tasks VALUES(?,?)",
                params![&t.id, encode(&*t)?],
            )
            .map_err(err)?;
        Ok(())
    }
    pub fn rules(&self) -> Res<Rules> {
        let data: Option<String> = self
            .0
            .query_row("SELECT data FROM config WHERE id=1", [], |r| r.get(0))
            .optional()
            .map_err(err)?;
        data.map(|s| serde_json::from_str(&s).map_err(err))
            .unwrap_or_else(|| Ok(Rules::default()))
    }
    pub fn set_rules(&self, r: &Rules) -> Res<()> {
        self.0
            .execute("INSERT OR REPLACE INTO config VALUES(1,?)", [encode(r)?])
            .map_err(err)?;
        Ok(())
    }
    /// Recover into a separate task so current work is never overwritten.
    #[cfg(test)]
    pub fn import_backup(&self, other: &Store) -> Res<usize> {
        other
            .0
            .execute_batch("PRAGMA trusted_schema=OFF; PRAGMA query_only=ON;")
            .map_err(err)?;
        if other
            .0
            .query_row("PRAGMA quick_check", [], |r| r.get::<_, String>(0))
            .map_err(err)?
            != "ok"
        {
            return Err("备份完整性检查失败".into());
        }
        let tx = self.0.unchecked_transaction().map_err(err)?;
        let mut rules = self.rules()?;
        let backup_rules = other.rules()?;
        for (k, v) in backup_rules.accounts {
            rules.accounts.entry(k).or_insert(v);
        }
        for (k, v) in backup_rules.dash {
            rules.dash.entry(k).or_insert(v);
        }
        self.set_rules(&rules)?;
        let mut n = 0usize;
        for summary in other.list()?.iter().rev() {
            let mut t = other.load(&summary.id)?;
            crate::month_end(&t.month)?;
            if t.docs.iter().any(|d| {
                !matches!(d.kind.as_str(), "form" | "bank")
                    || !matches!(
                        std::path::Path::new(&d.path)
                            .extension()
                            .and_then(|e| e.to_str())
                            .map(str::to_ascii_lowercase)
                            .as_deref(),
                        Some("xlsx" | "pdf")
                    )
                    || d.path.starts_with(r"\\")
                    || d.path.starts_with("//")
            }) {
                return Err("备份含不受支持的文件，请只恢复本地 PDF 和 XLSX 任务".into());
            }
            for r in &t.rows {
                let d = t.docs.get(r.source).ok_or("备份中存在无效来源")?;
                if r.amounts.len() != if d.kind == "form" { 4 } else { 1 }
                    || r.dash.iter().any(|i| *i >= r.amounts.len())
                    || (r.ready()
                        && !r
                            .validate(crate::scope::valid_cutoff(&t, r), &d.kind)
                            .is_empty())
                {
                    return Err("备份中的记录格式不符合要求".into());
                }
            }
            t.id = format!("{}-{}", chrono::Utc::now().timestamp_micros(), n);
            self.save(&mut t)?;
            let mut st = other
                .0
                .prepare("SELECT created,action,payload FROM logs WHERE task=? ORDER BY rowid")
                .map_err(err)?;
            let iter = st
                .query_map([&summary.id], |r| {
                    Ok((
                        r.get::<_, String>(0)?,
                        r.get::<_, String>(1)?,
                        r.get::<_, String>(2)?,
                    ))
                })
                .map_err(err)?;
            for item in iter {
                let (time, action, payload) = item.map_err(err)?;
                self.0
                    .execute(
                        "INSERT INTO logs VALUES(?,?,?,?)",
                        params![t.id, time, action, payload],
                    )
                    .map_err(err)?;
            }
            self.log(&t.id, "恢复副本", &summary.id)?;
            n += 1;
        }
        tx.commit().map_err(err)?;
        Ok(n)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn choosing_uses_persisted_peers_and_rolls_back_unsafe_groups() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        let mut t = Task {
            id: "choose".into(),
            month: "2024-02".into(),
            docs: vec![Doc {
                kind: "bank".into(),
                company: "Test".into(),
                done: true,
                selected: true,
                count: 1,
                ..Default::default()
            }],
            rows: ["first", "second", "third"]
                .map(|id| Record {
                    id: id.into(),
                    page: 1,
                    end_page: 1,
                    account: "0001".into(),
                    bank: "Demo".into(),
                    currency: "USD".into(),
                    date: "2024-02-29".into(),
                    state: "auto".into(),
                    amounts: vec!["12".into()],
                    ..Default::default()
                })
                .to_vec(),
            ..Default::default()
        };
        t.rows[1].amounts[0] = "13".into();
        t.rows[2].date = "2024-01-31".into();
        store.save(&mut t).unwrap();
        assert!(store
            .review(&t.id, &t.updated, t.rows[0].clone(), "choose", false)
            .is_err());
        assert_eq!(store.load(&t.id).unwrap().rows, t.rows);
        t.rows[2].date = "2024-02-29".into();
        store.save(&mut t).unwrap();
        let mut edited = t.rows[0].clone();
        edited.account = "0002".into();
        assert!(store
            .review(&t.id, &t.updated, edited, "choose", false)
            .is_err());
        let mut chosen = t.rows[1].clone();
        chosen.conflict.clear();
        let result = store
            .review(&t.id, &t.updated, chosen, "choose", false)
            .unwrap();
        assert!(result.rows[1].ready());
        assert_eq!(result.rows[1].state, "confirmed");
        assert_eq!(result.rows[0].state, "excluded");
        assert_eq!(result.rows[2].state, "excluded");
        let logs: usize = store
            .0
            .query_row("SELECT count(*) FROM logs", [], |r| r.get(0))
            .unwrap();
        assert_eq!(logs, 3);
        assert!(store
            .review(&t.id, &t.updated, t.rows[0].clone(), "choose", false)
            .is_err());
    }

    #[test]
    fn revision_still_advances_when_clock_moves_back() {
        assert_eq!(
            next_revision("2099-01-01 00:00:00.000001"),
            "2099-01-01 00:00:00.000002"
        );
    }

    #[test]
    fn restore_keeps_active_tasks_and_rules() {
        let backup = Store::open(Path::new(":memory:")).unwrap();
        let live = Store::open(Path::new(":memory:")).unwrap();
        let mut old = Task {
            id: "1".into(),
            month: "2026-11".into(),
            ..Default::default()
        };
        backup.save(&mut old).unwrap();
        backup.log("1", "导出", "test").unwrap();
        old.month = "2026-12".into();
        live.save(&mut old).unwrap();
        let mut rules = Rules::default();
        rules.dash.insert("test".into(), "blank".into());
        backup.set_rules(&rules).unwrap();
        rules.dash.insert("test".into(), "0".into());
        live.set_rules(&rules).unwrap();
        assert_eq!(live.import_backup(&backup).unwrap(), 1);
        assert_eq!(live.load("1").unwrap().month, "2026-12");
        assert_eq!(live.list().unwrap().len(), 2);
        assert_eq!(live.rules().unwrap().dash["test"], "0");
    }
    #[test]
    fn memory_and_conflict() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        let row = Record {
            page: 1,
            end_page: 1,
            bank: "B".into(),
            raw_account: "A".into(),
            account: "01".into(),
            currency: "USD".into(),
            date: "2024-02-29".into(),
            amounts: vec!["0".into()],
            state: "pending".into(),
            ..Default::default()
        };
        let mut t = Task {
            month: "2024-02".into(),
            docs: vec![Doc {
                kind: "bank".into(),
                count: 1,
                done: true,
                ..Default::default()
            }],
            rows: vec![
                row.clone(),
                Record {
                    id: "2".into(),
                    ..row.clone()
                },
            ],
            ..Default::default()
        };
        store.save(&mut t).unwrap();
        assert_eq!(t.rows[0].conflict.len(), 1);
        let t = store
            .review("", &t.updated, row.clone(), "confirm", true)
            .unwrap();
        assert!(!t.rows[0].ready());
        let t = store
            .review("", &t.updated, t.rows[1].clone(), "exclude", false)
            .unwrap();
        assert!(t.rows[0].ready());
        assert_eq!(store.rules().unwrap().accounts.len(), 1);
        let mut bad = row;
        bad.date = "2024-02-28".into();
        assert!(store.review("", &t.updated, bad, "confirm", true).is_err());
    }
}
