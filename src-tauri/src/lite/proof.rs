//! Source facts stay with Entry.raw. Account links and human decisions are view-only.
use super::{Deserialize, Row, Serialize};
use rust_decimal::Decimal;

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
#[serde(default)]
pub struct Proof {
    pub route: String,
    pub balance_basis: String,
    pub identity: String,
    pub opening: String,
    pub credit: String,
    pub debit: String,
    pub closing: String,
    pub computed: String,
    pub verification: String,
    pub reviewed: bool,
    pub source_date: String,
    pub source_currency: String,
    pub source_issues: Vec<String>,
}

impl Proof {
    pub(super) fn totals(
        &mut self,
        opening: Option<Decimal>,
        credit: Option<Decimal>,
        debit: Option<Decimal>,
        closing: Option<Decimal>,
    ) {
        fn show(n: Option<Decimal>) -> String {
            n.map(|x| x.to_string()).unwrap_or_default()
        }
        self.opening = show(opening);
        self.credit = show(credit);
        self.debit = show(debit);
        self.closing = show(closing);
        self.computed.clear();
        self.verification = match (opening, credit, debit, closing) {
            (Some(o), Some(c), Some(d), Some(n)) if c >= Decimal::ZERO && d >= Decimal::ZERO => {
                match o.checked_add(c).and_then(|v| v.checked_sub(d)) {
                    Some(v) => {
                        self.computed = v.to_string();
                        if v == n {
                            "期初加收入减支出，与识别期末一致"
                        } else {
                            "复算与识别期末不一致，请核对原件"
                        }
                    }
                    None => "金额超出复算范围，请核实",
                }
            }
            (Some(_), Some(_), Some(_), Some(_)) => "收支方向需核实，未作复算",
            _ => "期初、收支或期末不完整，无法完整复算",
        }
        .into();
    }
}

pub(super) fn capture(r: &mut Row, excel: bool, html: bool) {
    let p = &mut r.proof;
    if p.route.is_empty() {
        p.route = if html {
            "网页日结单 · 逐日核对"
        } else if r.format.starts_with("lite3:") {
            "多语种字段与表头"
        } else if r.format.starts_with("lite2:xlsx:") {
            "地区专用 · 工作表流水"
        } else if r.format.starts_with("lite2:pdf:") {
            "地区专用 · 流水余额"
        } else if r.format.starts_with("lite2:") {
            "银行专用 · 账单摘要"
        } else if excel {
            "工作表逐表识别"
        } else {
            "通用账单字段与流水"
        }
        .into();
    }
    if p.balance_basis.is_empty() {
        p.balance_basis = if r.balance.is_empty() {
            "未采用唯一余额，需对照原件"
        } else if r.daily {
            "日结单本日结余"
        } else if r.format.starts_with("lite2:pdf:") || r.format.starts_with("lite2:xlsx:") {
            "流水余额列，按账期和交易顺序核对"
        } else if r.format.starts_with("lite3:") {
            "多语种期末字段"
        } else if !p.computed.is_empty() {
            "期末余额及收支合计"
        } else {
            "所列版式的余额字段，见原文与核对记录"
        }
        .into()
    }
    if p.opening.is_empty() {
        p.opening.clone_from(&r.opening);
    }
    if p.closing.is_empty() {
        p.closing.clone_from(&r.balance);
    }
    if p.verification.is_empty() {
        p.verification = "未记录完整收支复算，请参照下方核对记录".into();
    }
}

pub(super) fn describe(r: &mut Row, raw: &Row, reviewed: bool) {
    // Never reconstruct original values from a review or an account template.
    let mut proof = raw.proof.clone();
    if raw.id.starts_with("manual:") {
        proof.route = "人工补录，无自动识别结果".into();
        proof.balance_basis = "人工填写，请对照指定页核实".into();
    } else if proof.route.is_empty() {
        proof.route = "旧记录未保存规则路径".into();
        proof.closing.clone_from(&raw.balance);
        proof.opening.clone_from(&raw.opening);
    }
    proof.reviewed = reviewed;
    proof.source_date.clone_from(&raw.date);
    proof.source_currency.clone_from(&raw.currency);
    if reviewed {
        proof.source_issues.clone_from(&raw.issues);
    }
    proof.identity = if reviewed {
        if r.matched.is_empty() {
            "人工确认，当前未关联台账"
        } else {
            "人工确认，已关联台账"
        }
        .into()
    } else if (raw.raw_account.is_empty() && !r.raw_account.is_empty())
        || (raw.raw_bank.is_empty() && !r.raw_bank.is_empty())
    {
        if r.matched.is_empty() {
            "按已确认版式定位银行或账号，归属待确认"
        } else {
            "按已确认版式定位银行或账号，已匹配台账，需核实"
        }
        .into()
    } else if r.matched.is_empty() {
        if r.suggested.is_empty() {
            "未匹配到台账账户"
        } else {
            "仅有候选，待确认归属"
        }
        .into()
    } else {
        r.proof.identity.clone()
    };
    if !reviewed && raw.balance.is_empty() && !r.balance.is_empty() {
        proof.balance_basis = "依据已确认的版式定位本次原件，仅作候选".into();
    }
    r.proof = proof;
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn manual_and_learned_sources_do_not_claim_direct_reading() {
        let manual = Row {
            id: "manual:demo".into(),
            ..Default::default()
        };
        let mut shown = manual.clone();
        describe(&mut shown, &manual, true);
        assert!(shown.proof.route.contains("人工补录"));
        let raw = Row::default();
        let mut inferred = Row {
            raw_account: "000123456".into(),
            matched: "demo".into(),
            ..Default::default()
        };
        describe(&mut inferred, &raw, false);
        assert!(inferred.proof.identity.contains("版式"));
    }
    #[test]
    fn proof_keeps_original_and_distinguishes_missing_zero_and_mismatch() {
        let mut raw = Row {
            balance: "0".into(),
            ..Default::default()
        };
        let mut reviewed = Row {
            balance: "888".into(),
            ..Default::default()
        };
        describe(&mut reviewed, &raw, true);
        assert_eq!(reviewed.proof.closing, "0");
        assert!(reviewed.proof.reviewed);
        assert!(reviewed.proof.computed.is_empty());
        let v = |n| Some(Decimal::new(n, 2));
        raw.proof.totals(v(-1), v(1), v(0), v(0));
        capture(&mut raw, false, false);
        describe(&mut reviewed, &raw, true);
        assert_eq!(reviewed.proof.computed, "0.00");
        assert_eq!(reviewed.balance, "888");
        raw.proof.totals(v(0), v(1), v(0), v(0));
        assert!(raw.proof.verification.contains("不一致"));
        raw.proof.totals(v(0), None, v(0), v(0));
        assert!(raw.proof.computed.is_empty());
    }
}
