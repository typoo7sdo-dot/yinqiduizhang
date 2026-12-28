//! Financial headings only. All matching keys are folded once. Names and numbers
//! remain the issuer's original values (apart from translating local digits).
use super::Field::{self, *};
use std::sync::LazyLock;

pub(super) struct Language {
    pub code: &'static str,
    pub name: &'static str,
    pub labels: Vec<(String, Field)>,
}

pub(super) fn digit(c: char) -> char {
    for base in ['٠', '۰', '๐', '０'] {
        if let Some(i) = (c as u32).checked_sub(base as u32).filter(|i| *i < 10) {
            return (b'0' + i as u8) as char;
        }
    }
    match c {
        '٫' | '．' => '.',
        '٬' | '，' => ',',
        '−' | '﹣' | '－' => '-',
        '：' => ':',
        _ => c,
    }
}

pub(super) fn visible(c: char) -> bool {
    !matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{feff}')
}

pub(super) fn fold(text: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for c in text
        .chars()
        .filter(|c| visible(*c))
        .flat_map(char::to_lowercase)
    {
        let c = match c {
            '\u{0300}'..='\u{036f}' | '\u{064b}'..='\u{065f}' | 'ـ' => continue,
            'á' | 'à' | 'â' | 'ã' | 'ä' | 'ą' | 'ă' | 'ạ' | 'ả' | 'ấ' | 'ầ' | 'ẩ' | 'ẫ' | 'ậ'
            | 'ắ' | 'ằ' | 'ẳ' | 'ẵ' | 'ặ' => 'a',
            'ç' | 'ć' | 'č' => 'c',
            'đ' => 'd',
            'é' | 'è' | 'ê' | 'ë' | 'ę' | 'ẹ' | 'ẻ' | 'ẽ' | 'ế' | 'ề' | 'ể' | 'ễ' | 'ệ' => {
                'e'
            }
            'ğ' => 'g',
            'í' | 'ì' | 'ï' | 'î' | 'ı' | 'ỉ' | 'ĩ' | 'ị' => 'i',
            'ł' => 'l',
            'ń' | 'ñ' => 'n',
            'ó' | 'ò' | 'ô' | 'õ' | 'ö' | 'ơ' | 'ọ' | 'ỏ' | 'ố' | 'ồ' | 'ổ' | 'ỗ' | 'ộ' | 'ớ'
            | 'ờ' | 'ở' | 'ỡ' | 'ợ' => 'o',
            'ś' | 'ş' | 'š' => 's',
            'ú' | 'ù' | 'ũ' | 'ư' | 'ü' | 'ủ' | 'ụ' | 'ứ' | 'ừ' | 'ử' | 'ữ' | 'ự' => {
                'u'
            }
            'ỳ' | 'ý' | 'ỷ' | 'ỹ' | 'ỵ' => 'y',
            'ź' | 'ż' | 'ž' => 'z',
            'ё' => 'е',
            'أ' | 'إ' | 'آ' | 'ٱ' => 'ا',
            'ی' => 'ي',
            'ک' => 'ك',
            _ => digit(c),
        };
        if c.is_whitespace() {
            if !out.is_empty() && !out.ends_with(' ') {
                out.push(' ')
            }
        } else {
            out.push(c)
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn language(code: &'static str, name: &'static str, dictionary: &[(Field, &str)]) -> Language {
    let mut labels = vec![];
    for &(k, s) in dictionary {
        for part in s.split('|') {
            labels.push((fold(part), k));
        }
    }
    labels.sort_by_cached_key(|(l, _)| std::cmp::Reverse(l.len()));
    Language { code, name, labels }
}

// The first six dictionaries are new statement routes. The rest provide
// detection for established bank profiles and equivalents on bilingual forms.
pub(super) static LANGS: LazyLock<Vec<Language>> = LazyLock::new(|| {
    vec![
 language("pt","葡萄牙语",&[
    (Title,"extrato bancário|extrato de conta|extrato da conta|extrato de movimentos|extrato mensal|extrato integrado|extrato consolidado|extrato conta corrente|extrato de conta corrente"),
    (Bank,"banco|nome do banco|banco emissor|instituição bancária|instituição financeira"),
    (Company,"titular|titular da conta|nome do titular|correntista|nome do cliente"),
    (Account,"número da conta|nº da conta|n.º da conta|n° da conta|nº conta|conta nº|conta n.º|conta corrente|conta corrente nº|conta-corrente|conta à ordem|conta"),
    (Currency,"moeda|moeda da conta|divisa da conta"),
    (Period,"período|período do extrato|período de referência|período da conta"),
    (End,"data de encerramento|data final|data de fecho|data de referência|data fim|data do saldo final"),
    (Open,"saldo inicial|saldo anterior|saldo de abertura|saldo contabilístico inicial"),
    (Close,"saldo final|saldo de encerramento|saldo de fecho|saldo contábil final|saldo contabilístico final|saldo final contabilístico"),
    (Credit,"total de créditos|total dos créditos|total créditos|total de entradas|créditos|total a crédito|total creditado"),
    (Debit,"total de débitos|total dos débitos|total débitos|total de saídas|débitos|total a débito|total debitado"),
 ]),
 language("pl","波兰语",&[
    (Title,"wyciąg bankowy|wyciąg z rachunku|wyciąg z konta|wyciąg za okres|wyciąg nr|wyciąg miesięczny"),
    (Bank,"nazwa banku|bank prowadzący rachunek"),
    (Company,"posiadacz rachunku|właściciel rachunku|nazwa posiadacza|właściciel konta|nazwa klienta"),
    (Account,"numer rachunku bankowego|numer rachunku|nr rachunku|nr konta|numer konta|rachunek nr|rachunek"),
    (Currency,"waluta rachunku|waluta konta|waluta"),
    (Period,"okres rozliczeniowy|okres wyciągu|okres od|za okres|okres"),
    (End,"data końcowa|data zamknięcia|koniec okresu|stan na dzień|saldo na dzień|do dnia"),
    (Open,"saldo początkowe|saldo otwarcia|saldo poprzednie"),
    (Close,"saldo końcowe|saldo zamknięcia|saldo końcowe rachunku|saldo na koniec okresu"),
    (Credit,"suma uznań|uznania|obroty ma|wpływy|razem uznania|wpłaty"),
    (Debit,"suma obciążeń|obciążenia|obroty wn|wypłaty|razem obciążenia"),
 ]),
 language("ru","俄语",&[
    (Title,"банковская выписка|выписка по счету|выписка из лицевого счета|выписка по лицевому счету|выписка по расчётному счёту|выписка из счета|выписка по банковскому счету"),
    (Bank,"банк|наименование банка|банк клиента|банк-эмитент|обслуживающий банк"),
    (Company,"владелец счёта|держатель счета|наименование клиента|клиент|наименование организации"),
    (Account,"номер счета|номер лицевого счета|расчетный счет|лицевой счет|счет №|счет|№ счета|р/с"),
    (Currency,"валюта счета|валюта|код валюты"),
    (Period,"за период с|за период|период с|период|выписка за период|период выписки"),
    (End,"конец периода|дата окончания периода|дата окончания|по состоянию на|по дату|дата конечного остатка"),
    (Open,"входящий остаток|начальный остаток|остаток на начало периода|остаток на начало дня|сальдо начальное|входящее сальдо"),
    (Close,"исходящий остаток|конечный остаток|остаток на конец периода|остаток на конец дня|сальдо конечное|исходящее сальдо|остаток на конец"),
    (Credit,"оборот по кредиту|кредитовый оборот за период|обороты по кредиту|итого по кредиту|кредитовый оборот|всего поступлений|поступления|итого кредит"),
    (Debit,"оборот по дебету|дебетовый оборот за период|обороты по дебету|итого по дебету|дебетовый оборот|всего списаний|списания|итого дебет"),
 ]),
 language("ar","阿拉伯语",&[
    (Title,"كشف حساب|كشف حساب جاري|كشف الحساب|بيان الحساب|كشف حساب بنكي|كشف حساب مصرفي|بيان حساب"),
    (Bank,"اسم البنك|البنك|اسم المصرف|المصرف"),
    (Company,"اسم صاحب الحساب|صاحب الحساب|اسم العميل|اسم الحساب|اسم الشركة"),
    (Account,"رقم الحساب|رقم حساب|رقم الحساب المصرفي|حساب رقم"),
    (Currency,"العملة|عملة الحساب|العمله|رمز العملة"),
    (Period,"فترة الكشف|الفترة من|الفترة|فترة كشف الحساب|مدة الكشف|من تاريخ"),
    (End,"تاريخ نهاية الفترة|تاريخ انتهاء الفترة|تاريخ الرصيد الختامي|نهاية الفترة|حتى تاريخ|إلى تاريخ"),
    (Open,"الرصيد الافتتاحي|رصيد الافتتاح|رصيد افتتاحي|رصيد أول المدة|الرصيد السابق|رصيد بداية الفترة|الرصيد في بداية الفترة"),
    (Close,"الرصيد الختامي|رصيد ختامي|الرصيد النهائي|الرصيد الختامى|رصيد آخر المدة|الرصيد في نهاية الفترة|رصيد نهاية الفترة|رصيد الإقفال"),
    (Credit,"إجمالي الإيداعات|إجمالي الدائنة|إجمالي الإيداع|مجموع المبالغ الدائنة|إجمالي المبالغ الدائنة|إجمالي الدائن|مجموع الدائن|مجموع الإيداعات|إجمالي الحركات الدائنة"),
    (Debit,"إجمالي السحوبات|إجمالي المدينة|إجمالي السحب|مجموع المبالغ المدينة|إجمالي المبالغ المدينة|إجمالي المدين|مجموع المدين|مجموع السحوبات|إجمالي الحركات المدينة"),
 ]),
 language("th","泰语",&[
    (Title,"รายการเดินบัญชี|ใบแจ้งยอดบัญชี|ใบแจ้งรายการบัญชี|รายการเคลื่อนไหวบัญชี|ใบแจ้งยอดเงินฝาก|รายการเดินบัญชีเงินฝาก"),
    (Bank,"ชื่อธนาคาร|ธนาคาร"), (Company,"ชื่อเจ้าของบัญชี|ชื่อบัญชี|ชื่อลูกค้า"),
    (Account,"เลขที่บัญชี|หมายเลขบัญชี|เลขบัญชี"),(Currency,"สกุลเงิน|สกุลเงินบัญชี"),
    (Period,"ระยะเวลา|รอบบัญชี|รอบระยะเวลา|ช่วงวันที่|ตั้งแต่วันที่"),
    (End,"วันที่สิ้นสุด|ถึงวันที่|วันสิ้นงวด|วันสิ้นสุด"),
    (Open,"ยอดยกมา|ยอดคงเหลือยกมา|ยอดเงินคงเหลือยกมา|ยอดต้นงวด|ยอดเงินต้นงวด"),
    (Close,"ยอดยกไป|ยอดคงเหลือปลายงวด|ยอดคงเหลือยกไป|ยอดเงินคงเหลือยกไป|ยอดเงินคงเหลือสิ้นงวด|ยอดคงเหลือสิ้นงวด|ยอดสิ้นงวด|ยอดเงินคงเหลือปลายงวด"),
    (Credit,"รวมเงินฝาก|ยอดรวมเงินฝาก|รวมฝาก|ยอดฝากรวม|รวมยอดฝาก|รวมเงินเข้า"),
    (Debit,"รวมเงินถอน|ยอดรวมเงินถอน|รวมถอน|ยอดถอนรวม|รวมยอดถอน|รวมเงินออก"),
 ]),
 language("vi","越南语",&[
    (Title,"sao kê tài khoản|bảng sao kê|sổ phụ tài khoản|sổ phụ ngân hàng|sao kê giao dịch|bảng kê giao dịch"),
    (Bank,"tên ngân hàng|ngân hàng|ngân hàng phát hành"),
    (Company,"tên tài khoản|chủ tài khoản|tên chủ tài khoản|tên khách hàng"),
    (Account,"số tài khoản|số tk|tài khoản số|tài khoản"),(Currency,"loại tiền|loại tiền tệ|đơn vị tiền tệ|tiền tệ"),
    (Period,"kỳ sao kê|từ ngày|thời gian|khoảng thời gian"),
    (End,"đến ngày|ngày kết thúc|ngày cuối kỳ"),
    (Open,"số dư đầu kỳ|so du dau k|số dư đầu ngày|số dư đầu|số dư mang sang"),
    (Close,"số dư cuối kỳ|so du cuoi k|số dư cuối ngày|số dư cuối|số dư chuyển sang kỳ sau"),
    (Credit,"tổng phát sinh có|tổng số tiền ghi có|tổng ghi có|tổng tiền vào|phát sinh có"),
    (Debit,"tổng phát sinh nợ|tổng số tiền ghi nợ|tổng ghi nợ|tổng tiền ra|phát sinh nợ"),
 ]),
 language("en","英语",&[
    (Title,"account statement|statement of account|bank statement|your statement|statement from date"),
    (Bank,"bank name|issuing bank|financial institution"), (Company,"account holder|account name|customer name"),
    (Account,"account number|account no.|account no|account #|a/c no.|a/c number"),(Currency,"account currency|currency"),
    (End,"period end|ending date|statement end date|closing date|as of|as at"),(Period,"statement period|period"),
    (Open,"opening balance|beginning balance|balance brought forward"),
    (Close,"closing balance|closing ledger balance|ending balance"),
    (Credit,"total credits|total deposits|total credit|payments in"),(Debit,"total debits|total withdrawals|total debit|payments out"),
 ]),
 language("fr","法语",&[
    (Title,"relevé de compte|extrait de compte|relevé bancaire"),(Account,"numéro de compte|n° de compte|compte n°"),
    (Open,"solde d'ouverture|solde initial"),(Close,"nouveau solde au|solde de clôture|solde au"),
    (Debit,"débit"),(Credit,"crédit"),(Currency,"devise du compte|devise"),
 ]),
 language("de","德语",&[
    (Title,"Kontoauszug|Kontoauszüge|Tagesauszug|Kontostandsmitteilung|Elektronischer Kontoauszug"),
    (Account,"Kontonummer|Konto-Nr."),(Currency,"Währung"),(Open,"Anfangssaldo|Startsaldo"),
    (Close,"Aktueller Saldo|Schlusssaldo|Endsaldo|Abschluss-Saldo|Kontostand per|Schlussbestand"),
 ]),
 language("it","意大利语",&[
    (Title,"estratto conto|estratto del conto"),(Account,"conto corrente|numero di conto"),
    (Open,"saldo iniziale"),(Close,"saldo finale|saldo di chiusura"),(Currency,"valuta del conto"),
 ]),
 language("es","西班牙语",&[
    (Title,"extracto de cuenta|movimientos de cuenta|consulta de movimientos|extracto bancario|movimientos desde"),
    (Account,"número de cuenta|cuenta:"),(Currency,"divisa|moneda"),(Open,"saldo inicial"),(Close,"saldo final|saldo de cierre"),
 ]),
 language("tr","土耳其语",&[
    (Title,"hesap hareketleri|hesap özeti|hesap sahibi"),(Account,"hesap no|hesap numarası"),
    (Currency,"döviz cinsi"),(Open,"açılış bakiyesi"),(Close,"dönem sonu bakiyesi|bakiye"),
 ]),
 language("sr","塞尔维亚语",&[
    (Title,"izvod tekućeg računa|izvod deviznog računa|broj izvoda"),(Account,"račun:"),
    (End,"datum izvoda"),(Open,"staro stanje"),(Close,"novo stanje"),
 ]),
 language("zh","中文",&[
    (Title,"账户对账单|银行对账单|账户结单|账户明细|本期余额|对账单"),
    (Bank,"开户行"),(Account,"银行账号|账户号码|清算账号|账号"),(Currency,"币种"),
    (Open,"期初余额|上期余额"),(Close,"期末余额|本期余额"),
 ]),
]
});

/// A "conta" in an English "contact" address is not an account title.
/// Chinese and Thai do not require spaces between words.
pub(super) fn present(text: &str, label: &str, lang: &str) -> bool {
    if matches!(lang, "zh" | "th") {
        return text.contains(label);
    }
    text.match_indices(label).any(|(i, _)| {
        !text[..i].ends_with(char::is_alphabetic)
            && (!label.ends_with(char::is_alphabetic)
                || !text[i + label.len()..].starts_with(char::is_alphabetic))
    })
}

impl Language {
    fn score(&self, text: &str) -> u32 {
        let mut bits = 0u32;
        for (label, k) in &self.labels {
            let bit = 1 << (*k as u32);
            if bits & bit == 0 && present(text, label, self.code) {
                bits |= bit;
            }
        }
        if bits == 0 {
            return 0;
        }
        let bonus = match self.code {
            "ar" => text
                .chars()
                .filter(|&c| matches!(c, '\u{0600}'..='\u{06ff}'))
                .take(6)
                .count(),
            "ru" => text
                .chars()
                .filter(|&c| matches!(c, '\u{0400}'..='\u{04ff}'))
                .take(6)
                .count(),
            "th" => text
                .chars()
                .filter(|&c| matches!(c, '\u{0e00}'..='\u{0e7f}'))
                .take(6)
                .count(),
            "zh" => text
                .chars()
                .filter(|&c| matches!(c, '\u{4e00}'..='\u{9fff}'))
                .take(6)
                .count(),
            _ => 0,
        };
        bits.count_ones() * 2 + u32::from(bits & (1 << (Title as u32)) != 0) * 6 + bonus as u32
    }
}

pub(super) fn choose(text: &str) -> Option<&'static Language> {
    let head = fold(&text.chars().take(12_000).collect::<String>());
    let mut high = 3;
    let mut best = None;
    for lang in LANGS.iter() {
        let s = lang.score(&head);
        if s > high {
            high = s;
            best = Some(lang)
        } else if s == high {
            best = None
        }
    }
    best
}
