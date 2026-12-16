import { useState } from "react";
import { ChevronRight, Search } from "lucide-react";
import {
  Task,
  Row,
  Kind,
  labels,
  titles,
  file,
  amounts,
  state,
  originLabel,
  money,
} from "./data";
export type Base = {
  task: Task;
  open: (r: Row) => void;
  add: (index: number) => void;
};
export function Tag({ row }: { row: Row }) {
  const status = state(row);
  if (status === "excluded" && row.duplicate_of)
    return (
      <span className="tag excluded" title="已自动排除同页重复记录，可恢复">
        同页去重
      </span>
    );
  return <span className={"tag " + status}>{labels[status]}</span>;
}

export function Records({
  task: t,
  kind,
  open,
  add,
  lookup,
}: Base & { kind: Kind; lookup?: (row: Row) => void }) {
  const [q, setQ] = useState(""),
    [status, setStatus] = useState(""),
    [company, setCompany] = useState(""),
    [sort, setSort] = useState("company"),
    [mask, setMask] = useState(false);
  const rows = t.rows.filter((r) => t.docs[r.source].kind === kind);
  const deduplicated = rows.filter(
    (r) => r.state === "excluded" && r.duplicate_of,
  ).length;
  const docs = t.docs
    .map((d, i) => ({ ...d, i }))
    .filter((d) => d.selected && d.done && d.kind === kind);
  const val = (r: Row) =>
    sort === "company"
      ? t.docs[r.source].company
      : sort === "account"
        ? r.account
        : r.currency;
  const list = rows
    .filter(
      (r) =>
        (!company || t.docs[r.source].company === company) &&
        (!status || state(r) === status) &&
        [r.bank, r.account, r.currency, file(t.docs[r.source])]
          .join(" ")
          .toLowerCase()
          .includes(q.trim().toLowerCase()),
    )
    .sort((a, b) => val(a).localeCompare(val(b), "zh"));
  return (
    <section>
      <div className="heading">
        <div>
          <h1>{titles[kind]}</h1>
          <p>
            共 {rows.length} 条记录。
            {deduplicated
              ? `同页自动去重 ${deduplicated} 条，筛选“已排除”可查看或恢复。`
              : "点击行查看原件和提取依据。"}
          </p>
        </div>
        <select
          value=""
          aria-label="选择原件新增记录"
          title="仅在原件漏识别账户时新增。更正信息请直接点击对应记录。"
          className="add"
          onChange={(e) => e.target.value && add(+e.target.value)}
        >
          <option value="">＋ 选择原件新增记录</option>
          {docs.map((d) => (
            <option key={d.i} value={d.i}>
              {d.company} / {file(d)}
            </option>
          ))}
        </select>
      </div>
      <div className="panel">
        <div className="bar wrap">
          <label className="search">
            <Search size={16} />
            <input
              type="search"
              placeholder="账号、银行、币种或文件"
              value={q}
              onChange={(e) => setQ(e.target.value)}
            />
          </label>
          <select
            aria-label="筛选子公司"
            value={company}
            onChange={(e) => setCompany(e.target.value)}
          >
            <option value="">全部子公司</option>
            {[...new Set(docs.map((d) => d.company))].map((c) => (
              <option key={c}>{c}</option>
            ))}
          </select>
          <select
            aria-label="筛选状态"
            value={status}
            onChange={(e) => setStatus(e.target.value)}
          >
            <option value="">全部状态</option>
            {Object.entries(labels).map(([s, name]) => (
              <option key={s} value={s}>
                {name}
              </option>
            ))}
          </select>
          <select
            aria-label="排序"
            value={sort}
            onChange={(e) => setSort(e.target.value)}
          >
            <option value="company">按公司排序</option>
            <option value="account">按账号排序</option>
            <option value="currency">按币种排序</option>
          </select>
          <label>
            <input
              type="checkbox"
              checked={mask}
              onChange={(e) => setMask(e.target.checked)}
            />{" "}
            隐藏账号
          </label>
        </div>
        <div className="scroll">
          <table className="records">
            <thead>
              <tr>
                <th>子公司 / 银行</th>
                <th>账号</th>
                <th>币种</th>
                <th>截止日期</th>
                {(kind === "bank" ? ["期末余额"] : amounts).map((s) => (
                  <th key={s} className="num">
                    {s}
                  </th>
                ))}
                <th>状态</th>
                {lookup && <th>对账</th>}
              </tr>
            </thead>
            <tbody>
              {list.map((r) => (
                <tr
                  key={r.id}
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") open(r);
                  }}
                  onClick={() => open(r)}
                >
                  <td>
                    {t.docs[r.source].company}
                    <small>{r.bank || "银行待核实"}</small>
                  </td>
                  <td>
                    {mask ? "•••• " + r.account.slice(-4) : r.account || "—"}
                  </td>
                  <td>{r.currency || "—"}</td>
                  <td>{r.date || "—"}</td>
                  {r.amounts.map((v, i) => (
                    <td key={i} className="num">
                      {money(v)}
                    </td>
                  ))}
                  <td>
                    <Tag row={r} />
                    <small>
                      {originLabel(r)} ·{" "}
                      {t.docs[r.source].sheets[r.page - 1] || `第 ${r.page} 页`}
                    </small>
                  </td>
                  {lookup && (
                    <td>
                      {r.state !== "excluded" && (
                        <button
                          className="inlineLink"
                          onKeyDown={(e) => e.stopPropagation()}
                          onClick={(e) => {
                            e.stopPropagation();
                            lookup(r);
                          }}
                        >
                          查结果
                          <ChevronRight size={14} />
                        </button>
                      )}
                    </td>
                  )}
                </tr>
              ))}
            </tbody>
          </table>
          {!list.length && <p className="muted">暂无符合条件的记录</p>}
        </div>
      </div>
    </section>
  );
}
