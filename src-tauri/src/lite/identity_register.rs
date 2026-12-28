//! Ledger identity is decided separately from closing balances and periods.
//! Suggestions read a frozen set of accounts. Any new identities are published
//! only after all source rows in this batch have passed the same checks.
use super::*;

#[cfg(test)]
mod tests;

const OWNER_CONFLICT: &str = "原件开户单位与台账不符，请核对后明确选择账户";
const CLOSED: &str = "该账户已销户，请确认归属或恢复台账账户";
const AMBIGUOUS: &str = "同一账号对应多个开户行、币种或开户单位，请核实归属";

impl Account {
    pub(super) fn accepts(&self, account: &str, bank: &str, currency: &str) -> bool {
        norm(&self.account) == norm(account)
            && (self.bank.is_empty() || self.matches_bank(bank))
            && (self.currency.is_empty() || self.currency == norm(currency))
    }
}

fn unsafe_identity(issue: &str) -> bool {
    (issue.contains("账号") && !issue.contains("余额"))
        || [
            "开户行",
            "开户单位",
            "币种",
            "账户归属",
            "扫描件",
            "未识别页",
        ]
        .iter()
        .any(|s| issue.contains(s))
}

impl Row {
    fn reject_identity(&mut self, reason: &str, reviewed: bool) {
        self.account_issue = reason.to_owned();
        if !self.matched.is_empty() {
            self.suggested.push(std::mem::take(&mut self.matched));
            if !reviewed {
                self.account.clone_from(&self.raw_account);
                self.bank.clone_from(&self.raw_bank);
            }
        }
        if !self.issues.contains(&self.account_issue) {
            self.issues.push(self.account_issue.clone());
        }
    }

    fn proposal(&self, reviewed: bool) -> Res<Account> {
        if self.account.trim().is_empty() {
            return Err("请补充完整账号".into());
        }
        if self.bank.trim().is_empty() {
            return Err("缺少开户行，请补充或选择台账账户".into());
        }
        if self.currency.trim().is_empty() {
            return Err("缺少币种，请补充或选择台账账户".into());
        }
        let mut a = Action {
            account: self.account.clone(),
            bank: self.bank.clone(),
            currency: self.currency.clone(),
            company: self.company.clone(),
            ..Default::default()
        }
        .info()?;
        a.origin_bank.clone_from(&self.raw_bank);
        if !reviewed {
            a.source = "自动识别".into();
        }
        Ok(a)
    }
}

impl Book {
    pub(super) fn identify(&self, e: &Entry) -> Row {
        self.resolve_identity(e).0
    }

    fn resolve_identity(&self, e: &Entry) -> (Row, Option<Account>) {
        let reviewed = e.review.is_some();
        let mut r = e.review.as_ref().unwrap_or(&e.raw).clone();
        let explicit = reviewed && !r.matched.is_empty();
        r.raw_bank.clone_from(if e.raw.raw_bank.is_empty() {
            &e.raw.bank
        } else {
            &e.raw.raw_bank
        });
        r.account_issue.clear();
        r.source_company.clone_from(&e.raw.company);
        if !reviewed {
            self.learned_values(&mut r);
        }
        r.learnable = !r.anchors.is_empty();
        r.anchors.clear();
        r.template_ids.clear();
        if !reviewed {
            infer::suggest(&mut r, &self.accounts, &self.rules);
            if let Some(reason) = r.issues.iter().find(|msg| unsafe_identity(msg)).cloned() {
                r.reject_identity(&reason, false);
                return (r, None);
            }
        } else if !explicit {
            // A confirmed number is never reinterpreted via an unrelated
            // source's learned long/short number mapping.
            let same: Vec<_> = self
                .accounts
                .iter()
                .filter(|a| norm(&a.account) == norm(&r.account))
                .collect();
            let candidates: Vec<_> = same
                .iter()
                .filter(|a| {
                    (a.currency.is_empty() || r.currency.is_empty() || a.currency == r.currency)
                        && (a.bank.is_empty() || r.bank.is_empty() || a.matches_bank(&r.bank))
                })
                .collect();
            if let [account] = candidates.as_slice() {
                r.matched.clone_from(&account.id);
            } else if !same.is_empty() {
                r.suggested = same.iter().map(|a| a.id.clone()).collect();
                r.account_issue = "台账有同号账户，请明确选择或先维护台账".into();
                return (r, None);
            }
        }
        if let Some(a) = self.accounts.iter().find(|a| a.id == r.matched) {
            if norm(&a.account) != norm(&r.account)
                || (!r.currency.is_empty() && !a.currency.is_empty() && r.currency != a.currency)
            {
                // Keep the reviewed statement values, detach the stale identity.
                r.matched.clear();
                r.account_issue = "关联账户信息已变更，请重新选择台账账户".into();
            } else if a.closed && !explicit && self.closed_links.get(&r.id) != Some(&a.id) {
                r.reject_identity(CLOSED, reviewed);
            } else if !reviewed && a.company.is_empty() && e.raw.account_issue == AMBIGUOUS {
                r.reject_identity(AMBIGUOUS, false);
            } else if !explicit
                && !r.company.is_empty()
                && !a.company.is_empty()
                && norm(&r.company) != norm(&a.company)
            {
                r.reject_identity(OWNER_CONFLICT, reviewed);
            } else {
                if !a.company.is_empty() || explicit {
                    r.company.clone_from(&a.company);
                }
                if r.currency.is_empty() {
                    r.currency.clone_from(&a.currency);
                }
                if a.bank.is_empty() || a.currency.is_empty() {
                    r.account_issue = "台账缺少开户行或币种，请完善账户".into();
                }
            }
            return (r, None);
        }
        if explicit {
            r.matched.clear();
            r.account_issue = "原关联账户已不存在，请重新选择台账账户".into();
            return (r, None);
        }
        if !reviewed && !e.raw.account_issue.is_empty() {
            r.reject_identity(&e.raw.account_issue, reviewed);
            return (r, None);
        }
        if !reviewed && !r.hint.is_empty() {
            r.reject_identity("原件账号有遮挡或多种写法，请核实本地账号", false);
            return (r, None);
        }
        match r.proposal(reviewed) {
            Ok(account) => {
                r.account_issue = "尚未收入台账，请确认归属".into();
                (r, Some(account))
            }
            Err(issue) => {
                r.account_issue = issue;
                (r, None)
            }
        }
    }

    pub(super) fn collect_accounts(&mut self, row_ids: &HashSet<String>) {
        let mut proposals = Vec::<(Account, Vec<usize>, bool)>::new();
        let mut by_number = HashMap::<String, usize>::new();
        let mut owners = HashMap::<String, Vec<usize>>::new();
        for (index, e) in self.entries.iter().enumerate() {
            if e.excluded || !row_ids.contains(&e.raw.id) {
                continue;
            }
            let (row, candidate) = self.resolve_identity(e);
            let Some(candidate) = candidate else {
                // A later statement may complete an untouched automatic account.
                // Require a direct original number, bank and currency. Never
                // propagate names through user-selected or inferred aliases.
                if e.review.is_none()
                    && row.account_issue.is_empty()
                    && !e.raw.company.is_empty()
                    && e.raw.hint.is_empty()
                    && self.auto_created.contains_key(&row.matched)
                    && self.accounts.iter().any(|a| {
                        a.id == row.matched
                            && !a.closed
                            && a.company.is_empty()
                            && norm(&a.account) == norm(&e.raw.raw_account)
                            && a.matches_bank(&row.raw_bank)
                            && a.currency == norm(&e.raw.currency)
                    })
                {
                    owners.entry(row.matched).or_default().push(index);
                }
                continue;
            };
            let key = norm(&candidate.account);
            if let Some(&i) = by_number.get(&key) {
                let (prior, contributors, conflict) = &mut proposals[i];
                *conflict |= !prior.matches_bank(&candidate.bank)
                    || prior.currency != candidate.currency
                    || (!prior.company.is_empty()
                        && !candidate.company.is_empty()
                        && norm(&prior.company) != norm(&candidate.company));
                if prior.company.is_empty() {
                    prior.company = candidate.company;
                }
                contributors.push(index);
            } else {
                by_number.insert(key, proposals.len());
                proposals.push((candidate, vec![index], false));
            }
        }
        for a in &mut self.accounts {
            if let Some(rows) = owners.get(&a.id) {
                let name = &self.entries[rows[0]].raw.company;
                if rows
                    .iter()
                    .all(|&i| norm(&self.entries[i].raw.company) == norm(name))
                {
                    a.company.clone_from(name);
                } else {
                    for &i in rows {
                        self.entries[i].raw.account_issue = AMBIGUOUS.into();
                    }
                }
            }
        }
        for (mut a, rows, conflict) in proposals {
            if conflict {
                for i in rows {
                    self.entries[i].raw.account_issue = AMBIGUOUS.into();
                }
                continue;
            }
            a.id = self.next();
            a.first_month.clone_from(&self.month);
            if a.source == "自动识别" && rows.len() == 1 {
                self.auto_created
                    .insert(a.id.clone(), self.entries[rows[0]].raw.id.clone());
            }
            for i in rows {
                if let Some(r) = &mut self.entries[i].review {
                    r.matched.clone_from(&a.id);
                }
            }
            self.accounts.push(a);
        }
    }

    pub(super) fn provisional(&self, raw: &Row) -> Option<usize> {
        let index = self.accounts.iter().position(|a| {
            self.auto_created.get(&a.id) == Some(&raw.id)
                && !a.closed
                && norm(&a.account) == norm(&raw.raw_account)
        })?;
        let id = &self.accounts[index].id;
        if self.used_elsewhere.contains(id)
            || self.rules.iter().any(|r| &r.account_id == id)
            || self
                .scopes
                .iter()
                .any(|(month, ids)| month != &self.month && ids.contains(id))
            || self.entries.iter().any(|e| {
                e.raw.id != raw.id
                    && (norm(&e.raw.raw_account) == norm(&raw.raw_account)
                        || e.review.as_ref().is_some_and(|r| &r.matched == id)
                        || self.identify(e).matched == *id)
            })
        {
            return None;
        }
        Some(index)
    }

    pub(super) fn assign_company(&mut self, op: &Action) -> Res<()> {
        let company = field(&op.company, "开户单位", 200)?;
        let short = field(&op.short_name, "单位简称", 80)?;
        if company.is_empty() {
            return Err("请填写开户单位正式名称".into());
        }
        let ids: HashSet<_> = op.ids.iter().collect();
        if ids.is_empty()
            || self.accounts.iter().filter(|a| ids.contains(&a.id)).count() != ids.len()
        {
            return Err("请重新选择要维护的账户".into());
        }
        for a in self.accounts.iter_mut().filter(|a| ids.contains(&a.id)) {
            self.auto_created.remove(&a.id);
            a.company.clone_from(&company);
            a.short_name.clone_from(&short);
        }
        Ok(())
    }
}
