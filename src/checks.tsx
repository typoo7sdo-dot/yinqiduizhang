import { useLayoutEffect, useRef, useState } from "react";
import { Button } from "antd";
import {
  ArrowLeft,
  Search,
  ChevronRight,
  RotateCcw,
  Files,
  Link2,
  Combine,
} from "lucide-react";
import { Task, Row, money } from "./data";
import {
  Check,
  SearchState,
  keyOf,
  passed,
  initialSearch,
  companyKey,
  groupRows,
  operations,
  statuses,
  todoActions,
  countByStatus,
  outstanding,
} from "./workspace";
import { Badge, CheckDetail } from "./check-detail";
import { ManualMatch, type ManualData } from "./manual-match";
import { Combined, type CombinedData } from "./combined";
import "./checks.css";
export function sourceKind(c: Check) {
  return c.banks.length
    ? c.forms.length
      ? "两边都有"
      : "仅对账单"
    : c.forms.length
      ? "仅调节表"
      : "两边都缺";
}

type Props = {
  editing: boolean;
  setEditing: (v: boolean) => void;
  task: Task;
  items: Check[];
  manual: ManualData;
  combined?: CombinedData;
  search: SearchState;
  change: (v: SearchState) => void;
  setTask: (value: Task) => void;
  open: (row: Row) => void;
  append: () => void;
};

export function Checks({
  editing,
  setEditing,
  task,
  items,
  manual,
  combined,
  search,
  change,
  setTask,
  open,
  append,
}: Props) {
  const { company, status, action, text, focus, source } = search;
  const table = useRef<HTMLDivElement>(null);
  const [manualInitial, startManual] = useState<string>();
  const [combining, combine] = useState<string>();
  const proposed = combined?.groups.filter((g) => !g.confirmed) ?? [];
  const suggestedIds = new Set(
    proposed.flatMap((g) => [g.form_id, ...g.bank_ids]),
  );

  const chosen = focus
    .map((id) => items.find((c) => groupRows(c).includes(id)))
    .find(Boolean);
  const update = (v: Partial<SearchState>) =>
    change({ ...search, scroll: 0, ...v });
  const pick = (ids: string[]) =>
    update({ focus: ids, scroll: table.current?.scrollTop ?? search.scroll });
  const companies = new Map(
    items.map((c) => [companyKey(c.company), c.company]),
  );
  const scoped = items.filter(
    (c) =>
      (!company || companyKey(c.company) === company) &&
      (!source || source === sourceKind(c)) &&
      [
        c.bank,
        c.account,
        ...(c.combined_accounts ?? []),
        c.currency,
        c.reason,
        c.company,
      ]
        .join(" ")
        .toUpperCase()
        .includes(text.trim().toUpperCase()),
  );
  const counts = countByStatus(scoped);
  const filtered = scoped
    .filter(
      (c) =>
        (!status || status === c.status || (status === "异常" && !passed(c))) &&
        (!action || action === c.next_action),
    )
    .sort(
      (a, b) =>
        Number(passed(a)) - Number(passed(b)) ||
        (a.next_action === "done" ? 99 : todoActions.indexOf(a.next_action)) -
          (b.next_action === "done"
            ? 99
            : todoActions.indexOf(b.next_action)) ||
        a.company.localeCompare(b.company, "zh"),
    );
  const narrowed = !!(text || action || status || company || source);

  const selected = chosen ? keyOf(chosen) : "";
  const applied = new Set(
    task.rows.filter((r) => r.memory_note).map((r) => r.id),
  );
  const suggested = new Set((manual.hints ?? []).map((h) => h.bank_id));
  const warnings = new Set(
    (manual.hints ?? [])
      .filter((h) => h.state === "warning")
      .map((h) => h.bank_id),
  );
  const matched = new Set(
    manual.links.filter((l) => l.state === "linked").map((l) => l.bank_id),
  );
  const current = useRef<HTMLButtonElement>(null);
  useLayoutEffect(() => {
    if (table.current) table.current.scrollTop = search.scroll;
    current.current?.scrollIntoView({ block: "nearest" });
  }, [selected, search.scroll, manualInitial, combining]);
  if (combined && combining !== undefined)
    return (
      <Combined
        task={task}
        data={combined}
        initial={combining}
        close={() => combine(undefined)}
        setEditing={setEditing}
        saved={(next, form) => {
          combine(undefined);
          change({ ...initialSearch, focus: [form] });
          setTask(next);
        }}
      />
    );
  if (manualInitial !== undefined)
    return (
      <ManualMatch
        task={task}
        data={manual}
        initial={manualInitial}
        close={() => startManual(undefined)}
        setTask={(t) => {
          change({ ...initialSearch, focus });
          setTask(t);
        }}
        setEditing={setEditing}
      />
    );
  if (chosen) {
    const combinedId =
      groupRows(chosen).find((id) =>
        combined?.groups.some(
          (g) => g.form_id === id || g.bank_ids.includes(id),
        ),
      ) ?? chosen.forms.find((id) => combined?.forms.some((f) => f.id === id));
    const matchId = groupRows(chosen).find(
      (id) =>
        manual.banks.includes(id) ||
        manual.forms.includes(id) ||
        manual.links.some((l) => l.bank_id === id || l.form_id === id),
    );
    const outside = !filtered.includes(chosen);
    const queue = outside ? [chosen, ...filtered] : filtered;
    return (
      <section className="splitView">
        <div className="caseQueue">
          <button
            className="queueBack"
            onClick={() => pick([])}
            disabled={editing}
          >
            <ArrowLeft size={16} />
            全部明细<span>{filtered.length} 组</span>
          </button>
          <div className="queueLabel">
            {action
              ? operations[action as keyof typeof operations]
              : source || status || "当前对账清单"}
            {company ? " · " + companies.get(company) : ""}
          </div>
          <div className="queueScroll">
            {queue.map((c) => (
              <button
                key={keyOf(c)}
                ref={chosen === c ? current : undefined}
                className="caseRow"
                aria-current={c === chosen ? "true" : undefined}
                disabled={editing && c !== chosen}
                onClick={() => {
                  if (c !== chosen) pick(groupRows(c));
                }}
              >
                <span>
                  <strong>{c.company}</strong>
                  <small>{c.currency || "—"}</small>
                </span>
                <small>
                  {c.bank || "银行待核实"}　
                  {c.combined_accounts?.length
                    ? c.combined_accounts.join(" + ")
                    : c.account || "账号待核实"}
                </small>
                <span>
                  <i className={"dot dot" + statuses.indexOf(c.status)} />
                  {passed(c) ? c.status : operations[c.next_action]}
                  {outside && c === chosen && <small>筛选外</small>}
                </span>
              </button>
            ))}
          </div>
        </div>
        <CheckDetail
          key={selected + task.updated}
          c={chosen}
          combinedAction={combinedId ? () => combine(combinedId) : undefined}
          proposed={groupRows(chosen).some((id) => suggestedIds.has(id))}
          manualAction={matchId ? () => startManual(matchId) : undefined}
          task={task}
          setTask={setTask}
          setEditing={setEditing}
          open={open}
          append={append}
          exit={() => pick([])}
        />
      </section>
    );
  }
  return (
    <section className="checks">
      <div className="heading">
        <div>
          <h1>账户核对</h1>
          <p>
            选择一组查看原件和差额，按企业减银行计算。
            {suggested.size > 0
              ? `有 ${suggested.size} 条对账单可在手工匹配中核实历史账号。`
              : manual.recommendations.length > 0 &&
                `有 ${manual.recommendations.length} 对候选可手工核实。`}
          </p>
        </div>
        <div className="actions">
          {source && (
            <Button onClick={() => update({ source: "" })}>{source}　×</Button>
          )}
          <Button icon={<Files size={16} />} onClick={append}>
            补充单据
          </Button>
          {combined && (
            <Button icon={<Combine size={16} />} onClick={() => combine("")}>
              合并对账{proposed.length ? " · " + proposed.length : ""}
            </Button>
          )}
          <Button
            type="primary"
            icon={<Link2 size={16} />}
            onClick={() => startManual("")}
          >
            手工匹配
          </Button>
        </div>
      </div>
      <div className="summaryChecks">
        {statuses.map((s, i) => (
          <button
            key={s}
            aria-pressed={s === status}
            onClick={() =>
              update({ status: s === status ? "" : s, action: "" })
            }
          >
            <i className={"dot dot" + i} />
            {s}
            <b>{counts[i]}</b>
          </button>
        ))}
      </div>
      <div className="panel">
        <div className="bar wrap">
          <label className="search">
            <Search size={16} />
            <input
              aria-label="对账搜索"
              type="search"
              placeholder="账号、币种、银行或原因"
              value={text}
              onChange={(e) => update({ text: e.target.value })}
            />
          </label>
          <select
            aria-label="对账公司"
            value={company}
            onChange={(e) => update({ company: e.target.value })}
          >
            <option value="">全部子公司</option>
            {company && !companies.has(company) && (
              <option value={company}>{company}</option>
            )}
            {Array.from(companies, ([id, name]) => (
              <option key={id} value={id}>
                {name}
              </option>
            ))}
          </select>
          <select
            aria-label="对账结论"
            value={status}
            onChange={(e) => update({ status: e.target.value, action: "" })}
          >
            <option value="">全部结论</option>
            <option value="异常">仅异常（{outstanding(scoped)}）</option>
            {statuses.map((s) => (
              <option key={s}>{s}</option>
            ))}
          </select>
          <select
            aria-label="待处理事项"
            value={action}
            onChange={(e) => update({ action: e.target.value, status: "" })}
          >
            <option value="">全部事项</option>
            {todoActions.map((a) => (
              <option key={a} value={a}>
                {operations[a]}（
                {scoped.filter((c) => c.next_action === a).length}）
              </option>
            ))}
          </select>
          {narrowed && (
            <Button
              size="small"
              type="link"
              icon={<RotateCcw size={13} />}
              onClick={() => change(initialSearch)}
            >
              重置
            </Button>
          )}
          <span className="grow" />
          <small>
            显示 {filtered.length} / {items.length} 组
          </small>
        </div>
        <div className="scroll" ref={table}>
          <table className="records">
            <thead>
              <tr>
                <th>子公司 / 银行</th>
                <th>账号 / 币种</th>
                <th className="num">日记账余额</th>
                <th className="num">对账单余额</th>
                <th className="num">初始差额</th>
                <th>对账结论</th>
                <th>处理事项 / 原因</th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((c) => (
                <tr
                  key={keyOf(c)}
                  tabIndex={0}
                  onKeyDown={(e) => {
                    if (e.key === "Enter") pick(groupRows(c));
                  }}
                  onClick={() => pick(groupRows(c))}
                >
                  <td>
                    {c.company}
                    <small>{c.bank || "银行待核实"}</small>
                  </td>
                  <td>
                    {c.account || "账号待核实"}
                    {!!c.combined_accounts?.length && (
                      <small title={c.combined_accounts.join(" + ")}>
                        合并 {c.banks.length} 户
                      </small>
                    )}
                    {text.trim() &&
                      c.combined_accounts
                        ?.filter(
                          (a) =>
                            a !== c.account &&
                            a.toUpperCase().includes(text.trim().toUpperCase()),
                        )
                        .map((a) => <small key={a}>{a}</small>)}
                    <small>
                      {c.currency || "币种待核实"} · {c.date || "日期待核实"}
                    </small>
                  </td>
                  <td className="num">{money(c.journal)}</td>
                  <td className="num">
                    {c.intraday ? (
                      <>
                        {money(c.intraday.available)}
                        <small className="warn">可用余额候选</small>
                      </>
                    ) : (
                      money(c.statement)
                    )}
                  </td>
                  <td className="num">{money(c.initial_diff)}</td>
                  <td>
                    <Badge item={c} />
                    {groupRows(c).some((id) => suggestedIds.has(id)) && (
                      <small className="warn">有合并建议</small>
                    )}
                    {c.intraday && <small>已按账号配对</small>}
                    {c.banks.some((id) => matched.has(id)) && (
                      <small>已手工匹配</small>
                    )}
                    {c.banks.some((id) => warnings.has(id)) ? (
                      <small className="warn">记忆待核实</small>
                    ) : c.banks.some((id) => suggested.has(id)) ? (
                      <small>有历史账号</small>
                    ) : (
                      groupRows(c).some((id) => applied.has(id)) && (
                        <small>已用匹配记忆</small>
                      )
                    )}
                  </td>
                  <td>
                    <div className="checkReason" title={c.reason}>
                      <div>
                        {!passed(c) && <span>{operations[c.next_action]}</span>}
                        <small>{c.reason}</small>
                      </div>
                      <ChevronRight size={14} />
                    </div>
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {!filtered.length && (
            <div className="muted">
              <p>当前范围内没有对账记录</p>
              {narrowed && (
                <Button type="link" onClick={() => change(initialSearch)}>
                  显示全部对账组
                </Button>
              )}
            </div>
          )}
        </div>
      </div>
      <p className="checkHint">
        未复核金额仅供参考。横线表示缺少数据或未进行该项计算。对账结果导出包含全月所有组。
      </p>
    </section>
  );
}
