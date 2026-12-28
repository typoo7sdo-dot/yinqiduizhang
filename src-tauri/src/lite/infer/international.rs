//! Conservative fallback for multilingual statements without a dedicated parser.
use super::*;

pub(super) fn likely(s: &str) -> bool {
    let head = s
        .lines()
        .take(75)
        .collect::<Vec<_>>()
        .join(" ")
        .to_uppercase();
    rx!(r"(?i)KONTOAUSZ[ÜU]G|TAGESAUSZUG|HESAP (?:[ÖO]ZET[Iİ]|HAREKETLER[Iİ])|EXTRACTO (?:DE )?(?:CUENTA|MOVIMIENTOS)|ESTRATTO CONTO|CONSULTA DE MOVIMIENTOS|IZVOD (?:BROJ|BR)|RELEV[ÉE] DE COMPTE|MOVIMIENTOS DE CUENTA|KONTOSTANDSMITTEILUNG").is_match(&head)
    || (rx!(r"\b(?:IBAN|KONTONUMMER|CUENTA|KONTO NR|HESAP NO|RAČUN|CONTO CORRENTE)\b").is_match(&head)
        && rx!(r"SALDO|BUCHUNG|KONTOSTAND|HABEN|B[AÁ]K[Iİ]YE|STANJE|MOVIMIENT|GUTHABEN|WÄHRUNG").is_match(&head))
}

pub(super) fn translate(s: &str) -> String {
    // Never use a counterparty bank from a narrative as the issuer.
    let extended = likely(s);
    s.lines().map(|line| {
        let upper=bank::normalize(line);
        if !extended && !upper.contains("/本期余额") && !upper.contains("/账户")
            && !upper.contains("/开户行") && !upper.contains("CLOSINGBALANCE") {return line.to_string()}
        if rx!(r"^(?:\d{1,4}[./-])").is_match(&upper) {return line.to_string()}
        let replacements=&[
            (rx!(r"^(?:ACCOUNT NUMBER/账户号码|KONTONUMMER|N[ÚU]MERO DE CUENTA|CUENTA|CONTO CORRENTE|HESAP NO|BROJ RAČUNA) *[:：]? *"),"ACCOUNT NUMBER: "),
            (rx!(r"^(?:ACCOUNT NAME/账户名称|KONTOINHABER|TITULAR|INTESTATARIO) *[:：]? *"),"ACCOUNT NAME: "),
            (rx!(r"^(?:ACCOUNT OPENING BRANCH/开户行|BANKNAME|NOMBRE DEL BANCO|BANCA) *[:：] *"),"BANK NAME: "),
            (rx!(r"^(?:WÄHRUNG|DIVISA|MONEDA|DÖV[Iİ]Z C[Iİ]NS[Iİ]) *[:：]? *"),"CURRENCY: "),
            (rx!(r"CLOSING BALANCE/本期余额|^CLOSINGBALANCE\b|^(?:SCHLUSSSALDO|ENDSALDO|ABSCHLUSS-SALDO|AKTUELLER KONTOSALDO|SALDO FINAL|SALDO FINALE|NOVO STANJE|DÖNEM SONU BAK[Iİ]YES[Iİ])\b"),"CLOSING BALANCE"),
            (rx!(r"^(?:ANFANGSSALDO|STARTSALDO|SALDO INICIAL|SALDO INIZIALE|PRETHODNO STANJE)\b"),"OPENING BALANCE"),
            (rx!(r"^(?:AUSZUGSDATUM|ENDDATUM|FECHA DE CIERRE|DATA FINE|DATUM IZVODA)\b"),"STATEMENT END DATE"),
        ];
        for (re,to) in replacements {
            if re.is_match(&upper){return re.replace(&upper,*to).into_owned()}
        }
        line.to_string()
    }).collect::<Vec<_>>().join("\n")
}

pub(super) fn guard(row: &mut Row, texts: &[String]) {
    // Even if a running balance was missed, do not substitute a brought-forward balance.
    if row.issues.iter().any(|x| x.contains("末笔"))
        && row
            .evidence
            .iter()
            .any(|l| rx!(r"(?i)BALANCE (?:BROUGHT FORWARD|B/F)|转自上页|承上页").is_match(l))
        && !row.balance.is_empty()
        && row.evidence.iter().any(|l| {
            l.contains("BROUGHT FORWARD")
                && bank::last_money(l) == crate::matching::amount(&row.balance)
        })
    {
        row.balance.clear();
        add(
            &mut row.issues,
            "所取金额可能是承前余额，请定位期末账面余额",
        );
    }
    if row.bank.is_empty() && !row.daily && !row.format.starts_with("lite2:") {
        for l in texts.iter().flat_map(|s| s.lines()).take(15) {
            let n = crate::norm(l);
            let label = if n.starts_with("BANKOFCHINA(UK)") || n.starts_with("中国银行（英国）")
            {
                "中国银行（英国）"
            } else if n.starts_with("VAKIFBANK") {
                "VakıfBank"
            } else if n.starts_with("CAIXABANK") {
                "CaixaBank"
            } else if n.starts_with("BBVA") {
                "BBVA"
            } else if n.starts_with("BKSBANK") {
                "BKS Bank"
            } else if n.starts_with("DEUTSCHEBANK") {
                "Deutsche Bank"
            } else if n.starts_with("BANCOSANTANDER") {
                "Santander"
            } else {
                continue;
            };
            row.bank = label.into();
            row.raw_bank = label.into();
            break;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn document_signals_and_labels() {
        assert!(likely("KONTOAUSZÜGE\nStartsaldo Endsaldo"));
        assert!(!likely("Sales invoice\nIBAN DE0000000000"));
        assert_eq!(
            translate("Closing Balance/本期余额:0.00"),
            "CLOSING BALANCE:0.00"
        );
        assert_eq!(
            translate("Estratto conto\nSaldo finale: 22,15"),
            "Estratto conto\nCLOSING BALANCE: 22,15"
        );
    }
}
