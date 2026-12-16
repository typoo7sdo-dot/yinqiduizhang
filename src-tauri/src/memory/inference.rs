//! Re-evaluate current originals. A rule may explain a known spelling; an
//! incomplete identity is only a proposal and never updates the source.
use super::*;
use crate::{
    manual::{Data, Recommendation},
    matching::amount,
    monthly, scope,
};

#[derive(Serialize, Clone)]
pub struct Hint {
    pub bank_id: String,
    pub form_id: String,
    pub bank: String,
    pub account: String,
    pub month: String,
    pub reason: String,
    pub state: &'static str,
}
fn is_bank(name: &str, rule: &Rule, original: &str) -> bool {
    valid_bank(name)
        && [original, rule.bank.as_str()]
            .iter()
            .any(|n| bank_key(n) == bank_key(name))
}
fn names(r: &Record) -> Vec<String> {
    [&r.account, &r.raw_account]
        .into_iter()
        .map(|x| norm(x))
        .filter(|x| !x.is_empty())
        .collect()
}
fn same_currency(t: &Task, b: &Record, r: &Rule) -> bool {
    let d = &t.docs[b.source];
    d.selected
        && d.done
        && !d.pending_replace
        && d.error.is_empty()
        && norm(&d.company) == norm(&r.company)
        && norm(&b.currency) == r.currency
}
fn fits(b: &Record, raw: &str, rule: &Rule) -> bool {
    names(b)
        .iter()
        .all(|x| *x == norm(&rule.account) || *x == norm(raw))
}
fn explicit(b: &Record, raw: &str, r: &Rule) -> bool {
    valid_account(&b.raw_account)
        && valid_account(&b.account)
        && fits(b, raw, r)
        && b.aliases.is_empty()
        && !b.id.starts_with("manual:")
}
fn in_period(t: &Task, r: &Record) -> bool {
    r.date.is_empty() || r.date == t.month || r.date.starts_with(&format!("{}-", t.month))
}
fn key_for(t: &Task, b: &Record) -> [String; 4] {
    [
        norm(&t.docs[b.source].company),
        bank_key(&b.bank),
        norm(&b.account),
        norm(&b.currency),
    ]
}
fn opening(previous: Option<&Task>, b: &Record, r: &Rule) -> Option<bool> {
    let v = b.opening_balance.as_deref().and_then(amount)?;
    let p = previous?;
    let mut matches = p.rows.iter().filter(|x| {
        x.ready()
            && !p.docs[x.source].pending_replace
            && p.docs[x.source].kind == "bank"
            && key_for(p, x) == r.identity()
            && scope::valid_cutoff(p, x)
    });
    let last = matches.next()?.amounts.first().and_then(|a| amount(a))?;
    matches.next().is_none().then_some(last == v)
}

#[derive(Clone, Copy)]
struct Evidence<'a> {
    rule: &'a Rule,
    month: &'a str,
}

struct Context<'a> {
    active: Vec<Evidence<'a>>,
    previous: Option<Task>,
    inactive: HashSet<[String; 4]>,
}
impl<'a> Context<'a> {
    fn new(store: &Store, t: &Task, book: &'a Book) -> Res<Self> {
        let mut active: Vec<_> = book
            .rules
            .iter()
            .filter(|rule| rule.enabled)
            .filter_map(|rule| {
                Some(Evidence {
                    rule,
                    month: rule.evidence_month(&t.month)?,
                })
            })
            .collect();
        if active.is_empty() {
            return Ok(Self {
                active,
                previous: None,
                inactive: HashSet::new(),
            });
        }
        // Prefer the latest earlier reference, then the earliest later one.
        // Ordering only breaks ties between equivalent account identities.
        active.sort_by(
            |a, b| match (a.month < t.month.as_str(), b.month < t.month.as_str()) {
                (true, true) => b.month.cmp(a.month),
                (false, false) => a.month.cmp(b.month),
                (earlier_a, earlier_b) => earlier_b.cmp(&earlier_a),
            },
        );
        let mut inactive: HashSet<_> = scope::closed_before(store, &t.month)?.into_keys().collect();
        let start = format!("{}-01", t.month);
        let end = crate::month_end(&t.month)?;
        for a in &t.scope.accounts {
            if (!a.closed.is_empty() && a.closed < start) || a.opened > end {
                inactive.insert([
                    norm(&a.company),
                    bank_key(&a.bank),
                    norm(&a.account),
                    norm(&a.currency),
                ]);
            }
        }
        Ok(Self {
            active,
            previous: monthly::predecessor(store, &t.month)?,
            inactive,
        })
    }
    fn known(&self, t: &Task, b: &Record) -> Vec<Evidence<'a>> {
        let mut out = BTreeMap::new();
        let layout = format(&t.docs[b.source], b);
        for &evidence in &self.active {
            let r = evidence.rule;
            if !same_currency(t, b, r)
                || !is_bank(&b.bank, r, &r.source_bank)
                || !fits(b, &r.source_account, r)
            {
                continue;
            }
            if names(b).is_empty() && layout != r.format {
                continue;
            }
            let entry = out.entry(r.identity()).or_insert(evidence);
            if layout == r.format && layout != entry.rule.format {
                *entry = evidence;
            }
        }
        out.into_values().collect()
    }
    fn blocked(&self, t: &Task, r: &Rule) -> bool {
        self.inactive.contains(&r.identity())
            || (t.scope.confirmed
                && !t.scope.accounts.iter().any(|a| {
                    [
                        norm(&a.company),
                        bank_key(&a.bank),
                        norm(&a.account),
                        norm(&a.currency),
                    ] == r.identity()
                }))
    }
}
fn form_match(t: &Task, f: &Record, r: &Rule) -> bool {
    same_currency(t, f, r)
        && in_period(t, f)
        && is_bank(&f.bank, r, &r.form_bank)
        && !names(f).is_empty()
        && fits(f, &r.form_account, r)
}
fn other_accounts(t: &Task, b: &Record, r: &Rule) -> bool {
    let different =
        |s: &str| !s.is_empty() && norm(s) != norm(&r.account) && norm(s) != norm(&r.form_account);
    t.scope.accounts.iter().any(|a| {
        norm(&a.company) == norm(&r.company)
            && norm(&a.currency) == r.currency
            && is_bank(&a.bank, r, &r.source_bank)
            && different(&a.account)
    }) || t.rows.iter().any(|x| {
        x.id != b.id
            && x.state != "excluded"
            && same_currency(t, x, r)
            && (is_bank(&x.bank, r, &r.source_bank) || is_bank(&x.bank, r, &r.form_bank))
            && different(&x.account)
    })
}
pub fn suggest(store: &Store, t: &Task, data: &mut Data) -> Res<()> {
    let Some(book) = read(store)? else {
        return Ok(());
    };
    data.remembered = t
        .manual_links
        .iter()
        .filter(|l| l.state == "linked" && book.remembers(&key(t, l)))
        .map(|l| Pair {
            bank_id: l.bank_id.clone(),
            form_id: l.form_id.clone(),
        })
        .collect();
    if t.closing.closed || data.banks.is_empty() {
        return Ok(());
    }
    let ctx = Context::new(store, t, &book)?;
    let mut preferred = Vec::new();
    let mut ambiguous_banks = HashSet::new();
    for b in t.rows.iter().filter(|b| data.banks.contains(&b.id)) {
        if !in_period(t, b) {
            continue;
        }
        let known = ctx.known(t, b);
        let missing = names(b).is_empty();
        let identities = known.len();
        for Evidence { rule, month } in known {
            let forms: Vec<_> = t
                .rows
                .iter()
                .filter(|f| data.forms.contains(&f.id) && form_match(t, f, rule))
                .collect();
            let another = missing && other_accounts(t, b, rule);
            let many = identities > 1
                || forms.len() > 1
                || another
                || t.rows.iter().any(|x| {
                    x.id != b.id
                        && data.banks.contains(&x.id)
                        && ctx
                            .known(t, x)
                            .iter()
                            .any(|other| other.rule.identity() == rule.identity())
                });
            let gap = opening(ctx.previous.as_ref(), b, rule);
            let mut reason = vec![if missing {
                "本页缺少账号，银行、币种及单据版式与已确认记录一致"
            } else {
                "账户与已确认的匹配记录对应"
            }];
            if month > t.month.as_str() {
                reason.push("参考较晚月份的账户身份，余额和截止日仍须按本月原件核实");
            }
            let mut state = if missing { "suggest" } else { "exact" };
            if many {
                state = "multiple";
                reason.push("存在多个可能的账户或来源，请逐一选择");
            }
            if let Some(ok) = gap {
                if ok {
                    reason.push("本月期初与上月已核期末一致");
                } else {
                    state = "warning";
                    reason.push("本月期初与上月已核期末不同，请查明原因");
                }
            }
            if ctx.blocked(t, rule) {
                state = "warning";
                reason.push("开户或销户日期不符，或未列入本月已核定清单，请核实");
            }
            if !missing && !fits(b, "", rule) {
                state = "warning";
                reason.push("原账号与本地账号不同，请核实对应关系");
            }
            if t.rows.iter().any(|f| {
                data.forms.contains(&f.id)
                    && same_currency(t, f, rule)
                    && is_bank(&f.bank, rule, &rule.form_bank)
                    && names(f)
                        .iter()
                        .any(|n| *n == norm(&rule.account) || *n == norm(&rule.form_account))
                    && !fits(f, "", rule)
            }) {
                state = "warning";
                reason.push("调节表原账号与本地账号不同，请核实对应关系");
            }
            if t.rows.iter().any(|f| {
                data.forms.contains(&f.id)
                    && same_currency(t, f, rule)
                    && names(f)
                        .iter()
                        .any(|n| *n == norm(&rule.account) || *n == norm(&rule.form_account))
                    && !is_bank(&f.bank, rule, &rule.form_bank)
            }) {
                state = "warning";
                reason.push("调节表中的开户银行与历史记录不符，请核对原件");
            }
            if forms.is_empty() && another && identities == 1 {
                state = "warning";
                reason.push("当前资料另有账号，不能自动关联");
            }
            if many || state == "warning" {
                ambiguous_banks.insert(b.id.clone());
            }
            let mut push = |form_id: &str| {
                if data
                    .links
                    .iter()
                    .any(|l| l.bank_id == b.id && l.form_id == form_id)
                {
                    return;
                }
                let hint = Hint {
                    bank_id: b.id.clone(),
                    form_id: form_id.to_string(),
                    account: rule.account.clone(),
                    bank: rule.bank.clone(),
                    month: month.to_owned(),
                    reason: reason.join("。"),
                    state,
                };
                if !form_id.is_empty() && state != "warning" {
                    preferred.push(Recommendation {
                        bank_id: b.id.clone(),
                        form_id: form_id.to_string(),
                        reason: format!("{} 匹配记忆 · {}", month, hint.reason),
                    });
                }
                data.hints.push(hint);
            };
            if forms.is_empty() {
                push("");
            }
            for f in forms {
                push(&f.id);
            }
        }
    }
    let mut seen = HashSet::new();
    preferred.extend(
        data.recommendations
            .drain(..)
            .filter(|p| !ambiguous_banks.contains(&p.bank_id)),
    );
    preferred.retain(|p| seen.insert((p.bank_id.clone(), p.form_id.clone())));
    data.recommendations = preferred;
    Ok(())
}

// Apply unambiguous spellings only while importing the new source. A later
// rule edit cannot rewrite an already reviewed or previously closed month.
pub fn on_import(store: &Store, t: &mut Task, index: usize) -> Res<()> {
    if t.closing.closed {
        return Ok(());
    }
    let Some(book) = read(store)? else {
        return Ok(());
    };
    let ctx = Context::new(store, t, &book)?;
    if ctx.active.is_empty() {
        return Ok(());
    }
    let d = t.docs.get(index).ok_or("无效的匹配来源")?;
    if !d.done || !d.selected || d.pending_replace || !d.error.is_empty() {
        return Ok(());
    }
    let is_stmt = d.kind == "bank";
    let mut changes = vec![];
    for (i, r) in t.rows.iter().enumerate().filter(|(_, r)| r.source == index) {
        if !matches!(r.state.as_str(), "auto" | "pending")
            || crate::manual::linked(t, &r.id)
            || !r.conflict.is_empty()
            || !scope::valid_cutoff(t, r)
            || r.raw_account.is_empty()
            || !valid_bank(&r.bank)
            || !r.memory_note.is_empty()
        {
            continue;
        }
        let mut candidates = BTreeMap::new();
        let mut issue = None;
        for &evidence in &ctx.active {
            let rule = evidence.rule;
            if !same_currency(t, r, rule) {
                continue;
            }
            let (original_bank, original_account) = if is_stmt {
                (&rule.source_bank, &rule.source_account)
            } else {
                (&rule.form_bank, &rule.form_account)
            };
            if !is_bank(&r.bank, rule, original_bank) {
                continue;
            }
            let direct = norm(&r.raw_account) == norm(&rule.account);
            let alias =
                !original_account.is_empty() && norm(&r.raw_account) == norm(original_account);
            if !direct && !alias {
                continue;
            }
            if !fits(r, original_account, rule) {
                issue = Some("当前账号映射与历史匹配记忆矛盾，请核实本地账号");
                continue;
            }
            if !explicit(r, original_account, rule) {
                continue;
            }
            if ctx.blocked(t, rule) {
                issue = Some("匹配账户开户或销户日期不符，或不在本月已核定范围内，请核实");
                continue;
            }
            if is_stmt && opening(ctx.previous.as_ref(), r, rule) == Some(false) {
                issue = Some("本月期初与历史账户的上月已核期末不一致，请核实");
                continue;
            }
            // An identity with no original number is never generalized to
            // other unnumbered statements. Aliases need the original format.
            if !direct && is_stmt && format(d, r) != rule.format {
                issue = Some("历史账号写法相同但原件版式已变化，请核实");
                continue;
            }
            candidates.entry(rule.identity()).or_insert(evidence);
        }
        if candidates.len() > 1 {
            issue = Some("同一原账号对应多条匹配记忆，请核实");
        }
        if let Some(&evidence) = candidates.values().next() {
            let rule = evidence.rule;
            // The separate, explicit account mapping can already have converted
            // an alias. Never overwrite a different local number based on which
            // document happened to finish OCR first.
            if norm(&r.account) != norm(&rule.account) {
                issue = Some("原件账号与历史本地账号不同，请先核实对应关系");
            } else if issue.is_none() && (rule.bank != r.bank || rule.account != r.account) {
                changes.push((i, Some(evidence), ""));
            }
        }
        if let Some(warning) = issue {
            changes.push((i, None, warning));
        }
    }
    for (i, choice, warning) in changes {
        let r = &mut t.rows[i];
        if store.read_draft(&t.id, &r.id)?.is_some() {
            continue;
        }
        if let Some(Evidence { rule, month }) = choice {
            let original = (&r.bank, &r.account);
            store.log(
                &t.id,
                "应用匹配记忆",
                (&rule.id, month, &r.id, original, &rule.bank, &rule.account),
            )?;
            r.memory_note = format!(
                "采用 {month} 匹配记忆 · 原银行 {} · 原账号 {}",
                r.bank, r.raw_account
            );
            r.bank = rule.bank.clone();
            r.account = rule.account.clone();
        } else {
            r.state = "pending".into();
            if !r.issues.iter().any(|v| v == warning) {
                r.issues.insert(0, warning.into());
            }
        }
    }
    t.conflicts();
    Ok(())
}
