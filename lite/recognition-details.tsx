import { ChevronDown, FileSearch } from "lucide-react";
import { StateLabel } from "./ledger";
import { balanceText, labelPage, recognition, type Entry } from "./model";

// Never compute from a draft, parse an evidence string or infer a rule from
// the bank name. Older records may have only a page and an excerpt.
export function RecognitionDetails({
  row,
  valuesChanged,
}: {
  row: Entry;
  valuesChanged: boolean;
}) {
  const { proof } = row;
  const reviewed = proof?.reviewed || row.status === "confirmed";
  const method = recognition([row]);
  const amounts = [
    ["期初余额", proof?.opening || row.opening],
    ["收入合计", proof?.credit],
    ["支出合计", proof?.debit],
    ["识别期末", proof?.closing],
    ["复算余额", proof?.computed],
    ["已存余额", row.balance],
  ] as const;
  const candidates = [...new Set(row.candidates.filter(Boolean))];
  const excerpts = row.evidence.filter((line) => line.trim());
  return (
    <details className="recognition-details">
      <summary className="line">
        <FileSearch size={16} aria-hidden />
        <strong>识别依据</strong>
        <StateLabel row={row} />
        <ChevronDown size={16} aria-hidden />
      </summary>
      <div className="proof-body break">
        {valuesChanged && (
          <div className="proof-note">下方依据不含本次尚未保存的修改。</div>
        )}
        {reviewed && (
          <div className="proof-note">
            已人工确认。
            {proof?.computed
              ? "复算使用原件识别值，请与已存余额核对。"
              : "已存余额以人工确认结果为准。"}
          </div>
        )}
        <dl className="proof-source">
          <dt>原件位置</dt>
          <dd>{labelPage(row)}</dd>
          <dt>识别方式</dt>
          <dd>{method || "未记录语种和识别方式"}</dd>
          <dt>原件银行</dt>
          <dd dir="auto">{row.raw_bank || "未识别"}</dd>
          <dt>原件账号</dt>
          <dd>{row.raw_account || "未识别"}</dd>
          <dt>识别日期</dt>
          <dd>{proof?.source_date || "未识别"}</dd>
          <dt>原件币种</dt>
          <dd>{proof?.source_currency || "未识别"}</dd>
          <dt>账号关联</dt>
          <dd>
            {proof?.identity ||
              (row.matched ? "已关联台账，未记录匹配方式" : "未关联台账")}
          </dd>
          <dt>识别版式</dt>
          <dd>{row.format_name || "未记录"}</dd>
          <dt>规则路径</dt>
          <dd>{proof?.route || "未记录"}</dd>
          <dt>余额来源</dt>
          <dd>{proof?.balance_basis || "未记录"}</dd>
          <dt>候选余额</dt>
          <dd>
            {candidates.length
              ? candidates.map(balanceText).join("、")
              : "未提供"}
          </dd>
        </dl>
        <dl className="proof-amounts">
          {amounts.map(([label, value]) => (
            <div key={label}>
              <dt>{label}</dt>
              <dd>{value ? balanceText(value) : <span>未提供</span>}</dd>
            </div>
          ))}
        </dl>
        <div className="proof-check">
          <strong>复算结论</strong>
          <span>{proof?.verification || "未提供，请对照原件核实。"}</span>
        </div>
        {reviewed && !!proof?.source_issues?.length && (
          <div className="proof-note">
            确认前的提示　{proof.source_issues.join(" · ")}
          </div>
        )}
        <strong>原文片段与核对记录</strong>
        {excerpts.length ? (
          excerpts.map((line, i) => (
            <div className="proof-line" dir="auto" key={i}>
              {line}
            </div>
          ))
        ) : (
          <div className="proof-line">未保存原文片段，请查看原件。</div>
        )}
      </div>
    </details>
  );
}
