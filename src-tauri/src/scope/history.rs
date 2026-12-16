//! Read only the current project's confirmed registers. A missing period
//! never authorizes carrying forward balances or adjustment evidence.
use super::{Account, Store};
use crate::{
    engine::{err, Res},
    month_end,
};
use rusqlite::OptionalExtension;
use std::collections::HashMap;

pub(super) fn latest(store: &Store, month: &str) -> Res<Option<(String, Vec<Account>)>> {
    month_end(month)?;
    let row: Option<(String, String)> = store
        .0
        .query_row(
            "SELECT json_extract(data,'$.month') AS period, json_extract(data,'$.scope.accounts')
         FROM tasks
         WHERE json_extract(data,'$.month') < ?1 AND json_extract(data,'$.scope.confirmed') = 1
         ORDER BY period DESC, json_extract(data,'$.scope.confirmed_at') DESC, id ASC LIMIT 1",
            [month],
            |row| Ok((row.get(0)?, row.get(1)?)),
        )
        .optional()
        .map_err(err)?;
    row.map(|(period, accounts)| Ok((period, serde_json::from_str(&accounts).map_err(err)?)))
        .transpose()
}

/// Apply each register in chronological order. Absence leaves a past closure
/// in place, while a later explicit open entry cancels that closure.
pub(crate) fn closed_before(store: &Store, month: &str) -> Res<HashMap<[String; 4], String>> {
    month_end(month)?;
    let first = format!("{month}-01");
    // Sort only row IDs, not entire task JSON or registers. Stream one register
    // at a time, without reloading statements, recomputing conflicts or OCR.
    let mut query = store
        .0
        .prepare(
            "SELECT rowid FROM tasks
         WHERE json_extract(data,'$.month') < ?1 AND json_extract(data,'$.scope.confirmed') = 1
         ORDER BY json_extract(data,'$.month'), json_extract(data,'$.scope.confirmed_at'), id DESC",
        )
        .map_err(err)?;
    let mut register = store
        .0
        .prepare("SELECT json_extract(data,'$.scope.accounts') FROM tasks WHERE rowid = ?1")
        .map_err(err)?;
    let mut rows = query.query([month]).map_err(err)?;
    let mut closed = HashMap::new();
    while let Some(row) = rows.next().map_err(err)? {
        let id: i64 = row.get(0).map_err(err)?;
        let json: String = register.query_row([id], |r| r.get(0)).map_err(err)?;
        for a in serde_json::from_str::<Vec<Account>>(&json).map_err(err)? {
            if !a.closed.is_empty() && a.closed < first {
                closed.insert(a.key(), a.closed);
            } else if !closed.is_empty() {
                closed.remove(&a.key());
            }
        }
    }
    Ok(closed)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{scope::seed, Task};
    use std::path::Path;

    fn account(number: &str, closed: &str) -> Account {
        Account {
            id: format!("id-{number}"),
            company: "子公司".into(),
            bank: "GT Bank".into(),
            account: number.into(),
            currency: "USD".into(),
            opened: "2025-01-01".into(),
            closed: closed.into(),
            waiver: "仅当月".into(),
            waived_at: "2026-09-01".into(),
            ..Default::default()
        }
    }
    fn task(month: &str) -> Task {
        Task {
            id: month.into(),
            month: month.into(),
            ..Default::default()
        }
    }
    fn save(store: &Store, month: &str, confirmed: bool, accounts: Vec<Account>) {
        let mut t = task(month);
        t.scope.accounts = accounts;
        t.scope.confirmed = confirmed;
        store.save(&mut t).unwrap();
    }

    #[test]
    fn seed_crosses_gaps_and_never_merges_older_accounts() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        save(&store, "2026-08", true, vec![account("older", "")]);
        save(
            &store,
            "2026-09",
            true,
            vec![account("001", "2027-01-01"), account("002", "2026-12-31")],
        );
        save(&store, "2026-12", false, vec![account("draft", "")]);
        save(&store, "2027-02", true, vec![account("future", "")]);
        let before = store.load("2026-09").unwrap();
        let mut next = task("2027-01");
        seed(&store, &mut next).unwrap();
        assert_eq!(next.scope.from_month, "2026-09");
        assert!(!next.scope.confirmed);
        assert_eq!(next.scope.accounts.len(), 1);
        let a = &next.scope.accounts[0];
        assert_eq!(a.account, "001");
        assert_eq!(a.id, "id-001");
        assert_eq!(a.opened, "2025-01-01");
        assert_eq!(a.closed, "2027-01-01");
        assert!(a.waiver.is_empty() && a.waived_at.is_empty());
        let old = store.load("2026-09").unwrap();
        assert_eq!(old.updated, before.updated);
        assert_eq!(old.scope.accounts[0].waiver, "仅当月");
        next.scope.accounts.clear();
        seed(&store, &mut next).unwrap();
        assert!(next.scope.accounts.is_empty());
    }

    #[test]
    fn closure_survives_omission_but_not_reactivation() {
        let store = Store::open(Path::new(":memory:")).unwrap();
        let mut reopened = account("002", "");
        reopened.bank = "GT".into();
        reopened.opened = "2026-11-03".into();
        save(
            &store,
            "2026-11",
            true,
            vec![reopened, account("003", "2027-01-01")],
        );
        save(
            &store,
            "2026-09",
            true,
            vec![
                account("001", "2026-09-30"),
                account("002", "2026-09-30"),
                account("003", "2026-09-30"),
            ],
        );
        save(&store, "2026-12", false, vec![account("001", "")]);
        save(&store, "2027-01", true, vec![account("001", "")]);
        let closed = closed_before(&store, "2027-01").unwrap();
        assert_eq!(closed.len(), 1);
        assert_eq!(closed[&account("001", "").key()], "2026-09-30");
        let later = closed_before(&store, "2027-02").unwrap();
        assert_eq!(later.len(), 1);
        assert_eq!(later[&account("003", "").key()], "2027-01-01");
    }
}
