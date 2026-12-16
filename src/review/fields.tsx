import { useState } from "react";
import { Row, Task, fields, monthEnd, money } from "../data";

// A page jump is only a navigation aid. It never changes a source range or a balance.
const pagePattern = /^第\s*(\d+)\s*页/;
export function evidencePage(r: Row, value: string) {
  const digits = value.replace(/\D/g, "");
  if (digits.length < 4) return;
  const pages = new Set<number>();
  for (const line of r.evidence) {
    const head = line.match(pagePattern);
    if (head && line.slice(head[0].length).replace(/\D/g, "").includes(digits))
      pages.add(Number(head[1]));
  }
  if (pages.size === 1) return [...pages][0];
}

type Props = {
  row: Row;
  intraday?: boolean;
  task: Task;
  edit: (change: Partial<Row>) => void;
  focus: (s: string) => void;
  locate: (page: number) => void;
  remember: boolean;
  rememberRule: (remember: boolean) => void;
};

export function Fields({
  row: r,
  intraday,
  task,
  edit,
  focus,
  locate,
  remember,
  rememberRule,
}: Props) {
  const d = task.docs[r.source];
  const form = d.kind === "form";
  const closed = task.scope?.confirmed
    ? task.scope.accounts.find(
        (a) =>
          a.company === d.company &&
          a.bank === r.bank &&
          a.account === r.account &&
          a.currency === r.currency &&
          a.closed?.startsWith(task.month),
      )?.closed
    : undefined;
  const date = closed || monthEnd(task.month);
  const [readEvidence, showEvidence] = useState(
    !form && (!r.account || r.date !== date || r.candidates.length > 1),
  );
  const aliases = [...new Set([r.raw_account, ...r.aliases].filter(Boolean))];
  const canMap = !!r.bank.trim() && !!aliases.length;
  const hasDash = form && r.dash.length > 0;
  const canRememberDash = hasDash && !!r.layout;
  const amount = (index: number, value: string, blank = false) => {
    edit({
      amounts: r.amounts.map((old, i) => (index === i ? value : old)),
      blanks: r.amounts.map((_, i) => (index === i ? blank : !!r.blanks[i])),
    });
  };
  return (
    <>
      <div className="rvGroupTitle">账户与账期</div>
      <div className="rvIdentity">
        <label>
          银行
          <input
            value={r.bank}
            onChange={(e) => edit({ bank: e.target.value })}
          />
        </label>
        <label>
          本地收付款账号
          <input
            value={r.account}
            placeholder="按原文填写，保留前导零"
            onFocus={() => focus(r.account)}
            onChange={(e) => edit({ account: e.target.value })}
          />
        </label>
      </div>
      {(aliases.length > 1 ||
        (aliases.length === 1 && aliases[0] !== r.account)) && (
        <div className="chips">
          {aliases.map((a) => (
            <button
              key={a}
              className={a === r.account ? "selected" : ""}
              onClick={() => {
                edit({ account: a });
                focus(a);
              }}
            >
              {a}
            </button>
          ))}
        </div>
      )}
      <div className="pair">
        <label>
          币种
          <input
            value={r.currency}
            placeholder={intraday ? "三位币种代码" : "USD"}
            maxLength={3}
            onChange={(e) => edit({ currency: e.target.value.toUpperCase() })}
          />
        </label>
        <label>
          截止日期
          <input
            type="date"
            value={r.date}
            onChange={(e) => edit({ date: e.target.value })}
          />
        </label>
      </div>
      {r.date !== date && (
        <button className="link" onClick={() => edit({ date })}>
          {closed ? "确认实际销户日" : "确认账期覆盖至"} {date}
        </button>
      )}
      <div className="rvGroupTitle rvAmounts">
        月末余额 <small>{r.currency || "币种待核实"}</small>
      </div>
      {hasDash && (
        <p className="rvDash">
          请逐项判断原件横杠代表零还是留空。原文明确写出的零会保留。
        </p>
      )}
      <div className={form ? "rvAmountGrid" : "rvSingleAmount"}>
        {fields(r).map((f, i) => {
          const dashed = r.dash.includes(i);
          const zero = dashed && /^[+-]?0+(\.0+)?$/.test(r.amounts[i]);
          return (
            <div key={f}>
              <label>
                {f}
                <input
                  inputMode="decimal"
                  placeholder={
                    r.blanks[i] ? "已确认留空" : "请核对并填写，不含千分位"
                  }
                  value={r.amounts[i]}
                  onFocus={() => focus(r.amounts[i])}
                  onChange={(e) => amount(i, e.target.value)}
                />
              </label>
              {form && (dashed || !r.amounts[i]) && (
                <div className="chips">
                  {dashed && (
                    <button
                      className={zero ? "selected" : ""}
                      aria-pressed={zero}
                      onClick={() => amount(i, "0")}
                    >
                      按零处理
                    </button>
                  )}
                  <button
                    className={r.blanks[i] ? "selected" : ""}
                    aria-pressed={!!r.blanks[i]}
                    onClick={() => amount(i, "", !r.blanks[i])}
                  >
                    {r.blanks[i] ? "✓ 已确认留空" : "确认留空"}
                  </button>
                </div>
              )}
            </div>
          );
        })}
      </div>
      {!form && !!r.candidates.length && (
        <>
          <small>
            {r.layout === "ecobank-intraday" ? "可用余额候选" : "余额候选"}
            {" · 点击带入，核实后再确认"}
          </small>
          <div className="chips">
            {r.candidates.map((v) => (
              <button
                key={v}
                className={v === r.amounts[0] ? "selected" : ""}
                onClick={() => {
                  amount(0, v);
                  focus(v);
                }}
              >
                {money(v)}
              </button>
            ))}
          </div>
        </>
      )}
      <div className="rvGroupTitle">依据与备注</div>
      {!!r.evidence.length && (
        <details
          className="rvEvidence"
          open={readEvidence}
          onToggle={(e) => showEvidence(e.currentTarget.open)}
        >
          <summary>查看原文依据（{r.evidence.length}）</summary>
          {r.evidence.map((s, i) => {
            const page = Number(s.match(pagePattern)?.[1]);
            return (
              <p key={i}>
                {page >= 1 && page <= d.count ? (
                  <button title="定位原文" onClick={() => locate(page)}>
                    {s}
                  </button>
                ) : (
                  s
                )}
              </p>
            );
          })}
        </details>
      )}
      <label>
        复核备注
        <input
          value={r.note}
          onChange={(e) => edit({ note: e.target.value })}
        />
      </label>
      {(canMap || canRememberDash) && (
        <>
          <label className="remember">
            <input
              type="checkbox"
              checked={remember}
              onChange={(e) => rememberRule(e.target.checked)}
            />
            记住
            {[canMap && "账号映射", canRememberDash && "横杠规则"]
              .filter(Boolean)
              .join("及")}
          </label>
          {remember && (
            <small className="rvRule">
              确认后应用于相符的待复核记录和后续任务。
              {canMap && "账号按子公司、银行、币种与原账号匹配。"}
              {canRememberDash && "横杠按子公司、版式与金额栏位记忆。"}
            </small>
          )}
        </>
      )}
    </>
  );
}
