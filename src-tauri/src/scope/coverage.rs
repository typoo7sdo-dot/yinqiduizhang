use super::*;
use std::collections::HashMap;

#[derive(Default, Serialize, Debug)]
pub struct Summary {
    pub suggestions: Vec<super::draft::Suggestion>,
    pub draft_missing: usize,
    pub confirmed: bool,
    pub total: usize,
    pub covered: usize,
    pub matched: usize,
    pub waived: usize,
    pub outside: usize,
    pub missing: usize,
    pub positions: Vec<Position>,
    pub outside_accounts: Vec<Account>,
}
#[derive(Default, Serialize, Debug)]
pub struct Position {
    pub id: String,
    pub active: bool,
    pub cutoff: String,
    pub bank: String,
    pub form: String,
    pub journal: String,
    pub status: String,
}

fn cutoff(a: &Account, end: &str) -> String {
    if !a.closed.is_empty() && a.closed.as_str() < end {
        a.closed.clone()
    } else {
        end.to_owned()
    }
}

pub fn is_waived(t: &Task, c: &Check) -> bool {
    if !t.scope.confirmed {
        return false;
    }
    let start = format!("{}-01", t.month);
    let end = month_end(&t.month).unwrap_or_default();
    let key = Account::from_check(c, String::new()).key();
    t.scope.accounts.iter().any(|a| {
        !a.waiver.is_empty()
            && a.active(&start, &end)
            && a.key() == key
            && c.date == cutoff(a, &end)
    })
}

fn open_item(a: &Account, date: &str, early: bool) -> Check {
    let mut reason = "应核账户未匹配到银行对账单和余额调节表，请核实账号及两类原件".to_owned();
    if early {
        reason.push_str("。本月销户，请核实销户日原件")
    }
    Check {
        company: a.company.clone(),
        bank: a.bank.clone(),
        currency: a.currency.clone(),
        date: date.to_owned(),
        account: a.account.clone(),
        status: matching::MANUAL.into(),
        next_action: NextAction::Statement,
        reason,
        adjustments: vec![String::new(); 4],
        ..Default::default()
    }
}

/// Counts use one register entry per company, bank, account and currency.
/// Material on exempt accounts remains visible but never increases completion.
pub fn summarize(t: &Task, checks: &mut Vec<Check>) -> Summary {
    let start = format!("{}-01", t.month);
    let end = month_end(&t.month).unwrap_or_default();
    let mut s = Summary {
        confirmed: t.scope.confirmed,
        ..Default::default()
    };
    let mut index = HashMap::new();
    for (i, c) in checks.iter().enumerate() {
        let key = Account::from_check(c, String::new()).key();
        index.insert((key, c.date.clone()), i);
    }
    let mut assigned = HashSet::new();
    let rows = t.rows.iter().map(|r| (&r.id, r)).collect::<HashMap<_, _>>();
    let mut placeholders = vec![];
    for a in &t.scope.accounts {
        let active = a.active(&start, &end);
        let mut position = Position {
            id: a.id.clone(),
            active,
            cutoff: if active {
                cutoff(a, &end)
            } else {
                String::new()
            },
            bank: "未收到".into(),
            form: "未收到".into(),
            ..Default::default()
        };
        if !active {
            position.status = if a.opened > end {
                "未启用"
            } else {
                "已销户"
            }
            .into();
            s.positions.push(position);
            continue;
        }
        let waived = !a.waiver.is_empty();
        if waived {
            s.waived += 1
        } else {
            s.total += 1
        }
        if let Some(&i) = index.get(&(a.key(), position.cutoff.clone())) {
            assigned.insert(i);
            let c = &checks[i];
            let receipt = |ids: &[String], bank: bool| -> &str {
                match ids {
                    [] => "未收到",
                    [id] if rows.get(id).is_some_and(|r| {
                        r.ready()
                            && (!bank
                                || r.amounts
                                    .first()
                                    .and_then(|v| matching::amount(v))
                                    .is_some())
                    }) =>
                    {
                        "已核实"
                    }
                    [_] => "待复核",
                    _ if ids
                        .iter()
                        .all(|id| rows.get(id).is_some_and(|r| r.conflict_kind == "duplicate")) =>
                    {
                        "重复待合并"
                    }
                    _ if ids
                        .iter()
                        .any(|id| rows.get(id).is_some_and(|r| r.conflict_kind == "balance")) =>
                    {
                        "余额冲突"
                    }
                    _ => "待核实",
                }
            };
            position.bank = receipt(&c.banks, true).into();
            position.form = receipt(&c.forms, false).into();
            position.journal = c.journal_source.clone();
            position.status = c.status.clone();
            if !waived && position.bank == "已核实" {
                s.covered += 1;
                if c.passed() {
                    s.matched += 1;
                }
            }
        } else if !waived {
            s.missing += 1;
            position.status = "两类均缺".into();
            if s.confirmed {
                placeholders.push(open_item(a, &position.cutoff, position.cutoff != end))
            }
        }
        if waived {
            position.status = "本月豁免".into()
        }
        s.positions.push(position)
    }
    for (i, c) in checks.iter().enumerate() {
        if !assigned.contains(&i) {
            s.outside_accounts
                .push(Account::from_check(c, c.date.clone()))
        }
    }
    s.outside = s.outside_accounts.len();
    s.draft_missing = s.missing;
    if s.confirmed {
        checks.extend(placeholders);
    } else {
        // Draft counts support the register preview only. No monthly ratios yet.
        s.total = 0;
        s.covered = 0;
        s.matched = 0;
        s.outside = 0;
        s.missing = 0;
        s.waived = 0;
    }
    s
}
