//! A template describes field labels, never balances, dates or page positions.
//! Its owner is resolved separately, because banks reuse layouts across accounts.
use super::*;
use crate::lite::bank_id;
use crate::{matching::bank_key, norm};

pub(super) const NO_ACCOUNT: &str = "未读到完整账号，请选择或补录";
const ALIASES: &str = "存在多种账号写法，请确认本地收付款账号";
const MANY: &str = "多个账户符合当前原件，请核实账号归属";
const SCOPE: &str = "账号与维护的银行或币种不符，请核实归属";

fn hash(text: &str) -> String {
    blake3::hash(text.as_bytes()).to_hex()[..24].to_string()
}

fn mask_key(prefix: &str, suffix: &str) -> String {
    format!(
        "mask:{}:{}:{}",
        prefix.len(),
        suffix.len(),
        hash(&format!("{prefix}/{suffix}"))
    )
}

fn fits_mask(key: &str, account: &str) -> bool {
    let mut parts = key.split(':');
    if parts.next() != Some("mask") {
        return false;
    }
    let Some((a, b)) = parts
        .next()
        .and_then(|v| v.parse::<usize>().ok())
        .zip(parts.next().and_then(|v| v.parse::<usize>().ok()))
    else {
        return false;
    };
    let n = norm(account);
    a <= 46
        && b <= 46
        && a + b < n.len()
        && b >= 4
        && n.bytes().all(|x| x.is_ascii_digit())
        && mask_key(&n[..a], &n[n.len() - b..]) == key
}

pub(super) fn describe(row: &mut Row, lines: &[&str], aliases: &[String], excel: bool) {
    row.raw_bank.clone_from(&row.bank);
    let mut anchors = vec![];
    let mut kind = "对账单";
    let mut hints = BTreeSet::new();
    for line in lines {
        // Layout keys deliberately exclude changing lines from the transaction
        // body, and repeated page headers do not create a different format.
        if rx!(r"^(?:\d{1,5} )?(?:\d{1,4}[-/年.]\d{1,2}[-/月.]|\d\d?[A-Z]{3}\d)").is_match(line) {
            continue;
        }
        if line.contains("ACCOUNT BALANCES REPORT") {
            kind = "期初报告"
        } else if line.contains("INTRA DAY ACCOUNT SUMMARY REPORT") {
            kind = "日间汇总"
        } else if line.contains("BTR ACCOUNT ACTIVITY") {
            kind = "BTR 流水"
        } else if line.contains("EXTRAIT DE COMPTE") || line.contains("EXTRAITDECOMPTE") {
            kind = "账户摘录"
        } else if kind == "对账单" && line.contains("STATEMENT FROM DATE") {
            kind = "账户月结单"
        } else if kind == "对账单" && (line.contains("交易日期") || line.contains("发生日期"))
        {
            kind = "账户流水"
        }
        for hit in rx!(r"ACCOUNT (?:NO\.?|NUMBER|TYPE|NAME|STATEMENT|SUMMARY)|A/C NO\.?|ACCT NO\.?|ACCOUNT *:|COMPTE|IBAN|CURRENCY|DEVISE|PERIOD|STATEMENT (?:FROM DATE|TO DATE|DATE)|POSTING DATE|VALUE DATE|RUNNING BALANCE|OPENING (?:BALANCE|LEDGER|AVAILABLE)|CURRENT AVAILABLE|ENDING BALANCE|CLOSING BALANCE|SOLDE AU|TOTAL CREDIT|TOTAL DEBIT|DEBIT|CREDIT|账号|卡号|户名|币种|对账日期|截止日期|对账期间|日期|借方|贷方|余额").find_iter(line) {
            add(&mut anchors,hit.as_str());
        }
        if let Some(caps)=rx!(r"^(?:ACCOUNT(?: NUMBER| NO\.?)?|A/C|ACCT|(?:银行)?账号|卡号) *[:#]? *([0-9]{0,20})[*X•＊]{2,}([0-9]{4,20})(?: |$)").captures(line) {
            hints.insert(mask_key(&caps[1],&caps[2]));
        }
    }
    if !hints.is_empty() {
        row.raw_account.clear();
        row.account.clear();
        if hints.len() == 1 {
            row.hint = hints.into_iter().next().unwrap();
        } else {
            add(&mut row.issues, MANY)
        }
    } else if !aliases.is_empty() {
        let mut names = aliases.to_vec();
        names.sort();
        row.hint = format!("aliases:{}", hash(&names.join("|")));
    }
    let provider = if row.bank.is_empty() {
        "未标银行"
    } else {
        &row.bank
    };
    let source = if excel { "Excel" } else { "PDF" };
    row.format_name = format!("{provider} · {source} {kind}");
    row.format = format!(
        "lite1:{}",
        hash(&format!(
            "{}|{}|{}|{}",
            bank_key(&row.bank),
            source,
            kind,
            anchors.join("/")
        ))
    );
}

fn same_currency(r: &Row, a: &Account) -> bool {
    r.currency.is_empty() || a.currency.is_empty() || norm(&r.currency) == norm(&a.currency)
}

fn compatible(r: &Row, a: &Account) -> bool {
    (r.bank.is_empty() || a.origin().is_empty() || a.matches_bank(&r.bank)) && same_currency(r, a)
}

pub(super) fn suggest(row: &mut Row, accounts: &[Account], rules: &[Rule]) {
    row.matched.clear();
    row.proof.identity.clear();
    row.suggested.clear();
    row.account.clone_from(&row.raw_account);
    row.bank.clone_from(&row.raw_bank);
    row.issues
        .retain(|s| !matches!(s.as_str(), MANY | SCOPE | NO_ACCOUNT));
    let raw = norm(&row.raw_account);
    let masked = row.hint.starts_with("mask:");
    let mut direct = BTreeSet::new();
    let mut learned = BTreeSet::new();
    let mut weak = BTreeSet::new();
    let mut incompatible = false;
    for account in accounts {
        let other = |id: &str| account.aliases.iter().any(|v| norm(v) == norm(id));
        let alias = (!raw.is_empty() && other(&raw))
            || row
                .identifiers
                .iter()
                .filter(|id| !id.trim().is_empty())
                .any(|id| norm(&account.account) == norm(id) || other(id));
        if (!raw.is_empty() && norm(&account.account) == raw) || alias {
            if compatible(row, account) {
                direct.insert(account.id.clone());
            } else {
                incompatible = true;
            }
        }
        if masked && compatible(row, account) && fits_mask(&row.hint, &account.account) {
            weak.insert(account.id.clone());
        }
    }
    for rule in rules.iter().filter(|x| {
        !row.format.is_empty()
            && x.format == row.format
            && (row.bank.is_empty() || bank_id(&x.bank) == bank_id(&row.bank))
            && norm(&x.currency) == norm(&row.currency)
            && x.hint == row.hint
            && norm(&x.raw_account) == raw
    }) {
        let Some(account) = accounts.iter().find(|a| a.id == rule.account_id) else {
            continue;
        };
        // This source name, number and layout were explicitly mapped to an
        // account. Its display label can differ, including on 0.1.0 rules.
        if !same_currency(row, account) {
            incompatible = true;
        } else if !raw.is_empty()
            || (masked
                && !row.bank.is_empty()
                && !row.currency.is_empty()
                && weak.len() == 1
                && weak.contains(&account.id))
        {
            learned.insert(account.id.clone());
        } else if !masked {
            // A shared layout without a number is a suggestion only, even if
            // it has a single known account so far.
            weak.insert(account.id.clone());
        }
    }
    direct.extend(learned.iter().cloned());
    if direct.len() == 1 {
        let id = direct.first().unwrap();
        let account = accounts.iter().find(|a| &a.id == id).unwrap();
        row.proof.identity = if !raw.is_empty() && norm(&account.account) == raw {
            "原件账号与台账账号一致"
        } else if learned.contains(id) {
            "已确认的版式与账号对应关系"
        } else {
            "原件其他标识或台账别名唯一匹配"
        }
        .into();
        row.matched.clone_from(id);
        row.account.clone_from(&account.account);
        if !account.bank.is_empty() {
            row.bank.clone_from(&account.bank);
        }
        if learned.contains(id) || account.aliases.iter().any(|v| norm(v) == raw) {
            row.issues.retain(|msg| msg != ALIASES)
        }
    } else {
        weak.extend(direct);
        row.suggested = weak.into_iter().collect();
        if row.suggested.len() > 1 {
            add(&mut row.issues, MANY)
        }
        if incompatible && row.suggested.is_empty() {
            add(&mut row.issues, SCOPE)
        }
    }
    if row.account.is_empty() {
        add(&mut row.issues, NO_ACCOUNT)
    }
    // The prefix in a Guinea RIB is a code, not a bank name. Keep it in
    // raw_bank and format memory, but require an actual name for export.
    if rx!(r"^GN\d{3}$").is_match(&row.bank) {
        row.bank.clear();
    }
    row.status = if row.issues.is_empty()
        && row.conflict.is_empty()
        && !row.account.is_empty()
        && !row.account.contains(['*', '＊', '•', '…'])
        && !row.account.contains("XXX")
        && crate::matching::amount(&row.balance).is_some()
        && NaiveDate::parse_from_str(&row.date, "%Y-%m-%d")
            .is_ok_and(|d| d.year() >= 1900 && d.to_string() == row.date)
    {
        "auto"
    } else {
        "pending"
    }
    .into();
}
