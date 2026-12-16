import { useState } from "react";
import { App, Button, Input } from "antd";
import {
  ArrowLeft,
  ArrowUpRight,
  CheckCircle2,
  AlertCircle,
  Copy,
  FolderPlus,
} from "lucide-react";
import {
  api,
  revision,
  message,
  money,
  Task,
  View,
  hasSourceIssues,
  pendingFiles,
} from "./data";
import { Check, SearchState, Snapshot, groupRows, passed } from "./workspace";
import "./month-end.css";
type Version = {
  at: string;
  operator: string;
  open: number;
  checks: Check[];
  register?: import("./scope").ScopeData;
};
type Reminder = { status: string; note: string; time: string };
export type Closing = {
  closed: boolean;
  versions: Version[];
  reopened: string;
  reminders: Record<string, Reminder>;
};
export type Gate = {
  prior?: { message: string; can_refresh: boolean; token: string } | null;
  issues: string[];
  changed: string[];
  continuity: {
    key: string;
    row: string;
    opening: string;
    previous: string;
    note: string;
  }[];
};
type Props = {
  task: Task;
  snapshot: Snapshot;
  setTask: (t: Task) => void;
  back: () => void;
  go: (v: View) => void;
};
const temporary = (s: string) => s.substring(0, 16);

function useMonthly({ task, setTask }: Props) {
  const { message: toast, modal } = App.useApp();
  function ask(
    area: string,
    title: string,
    prompt: string,
    payload: Record<string, string> = {},
    optional = false,
  ) {
    let text = "";
    modal.confirm({
      title,
      okText: "确认保存",
      cancelText: "取消",
      icon: null,
      content: (
        <div className="decision">
          <p>{prompt}</p>
          <Input
            maxLength={300}
            aria-label={prompt}
            onChange={(e) => (text = e.target.value)}
            placeholder={
              optional
                ? "备注（选填）"
                : area === "close"
                  ? "填写经办人"
                  : "填写核实依据或说明"
            }
          />
        </div>
      ),
      onOk: async () => {
        if (!optional && !text.trim()) {
          toast.warning("请填写完整信息");
          return Promise.reject();
        }
        try {
          const result = await api<Task>("monthly_action", {
            ...revision(task),
            area,
            payload: {
              ...payload,
              [area === "close" ? "operator" : "note"]: text.trim(),
            },
          });
          setTask(result);
          toast.success("已记录本次操作");
        } catch (e) {
          toast.error(message(e));
          throw e;
        }
      },
    });
  }
  return ask;
}
type Inspect = (query: Partial<SearchState>) => void;
export function MonthEnd(props: Props & { inspect: Inspect }) {
  const { snapshot: s, task: t, back, go, inspect } = props;
  const { gate, scope, tracking } = s;
  const closing = t.closing;
  const checkFiles = hasSourceIssues(t) || !!pendingFiles(t).length;
  const changedItems = tracking.changed?.length ?? 0;
  const blocked = checkFiles || !!gate.issues.length || !!changedItems;
  const ask = useMonthly(props);
  const sections: [string, string, View][] = [
    [
      "应核范围",
      scope.confirmed ? scope.total + " 个应核账户" : "未核定",
      "scope",
    ],
    [
      "余额核对",
      scope.confirmed
        ? scope.matched + " / " + scope.total + " 相符"
        : "按已收资料初核",
      "checks",
    ],
    [
      "未达事项",
      changedItems
        ? changedItems + " 项来源待核实"
        : tracking.unassigned
          ? tracking.unassigned + " 项待落实"
          : tracking.open + " 项跟踪中",
      "tracking",
    ],
  ];
  return (
    <section className="monthly">
      <div className="heading">
        <div>
          <h1>月结与版本</h1>
          <p>
            保留本月核对结果。后续凭证可继续登记，补件和更正会重新打开本期。
          </p>
        </div>
        <Button onClick={back} icon={<ArrowLeft size={16} />}>
          工作台
        </Button>
      </div>
      <div className="panel">
        <div className="bar">
          <h2>
            {gate.prior
              ? "上月结转待核实"
              : closing?.closed
                ? tracking.open || changedItems
                  ? "已核对，仍有跟踪项"
                  : "本月核对完成"
                : blocked
                  ? "完成前还需处理"
                  : "本月已可完成核对"}
          </h2>
          <span className="grow" />
          {closing?.closed ? (
            <Button
              onClick={() =>
                ask(
                  "reopen",
                  "重开本月核对",
                  "原核对版本将保留。请记录重开原因。",
                )
              }
            >
              重开本月
            </Button>
          ) : (
            <Button
              type="primary"
              disabled={blocked}
              onClick={() =>
                ask(
                  "close",
                  "确认完成本月核对",
                  "请填写经办人。未达事项仍需跟踪，此操作只标记本期核对进度。",
                )
              }
            >
              完成本月核对
            </Button>
          )}
        </div>
        {closing?.reopened && (
          <div className="notice">本月已重开　{closing.reopened}</div>
        )}
        {checkFiles && (
          <button className="monthLink" onClick={() => go("files")}>
            文件清单<strong className="warn">请核实原件或完成换新</strong>
            <ArrowUpRight size={16} />
          </button>
        )}
        {sections.map(([label, desc, view]) => (
          <button className="monthLink" key={view} onClick={() => go(view)}>
            {label}
            <strong>{desc}</strong>
            <ArrowUpRight size={16} />
          </button>
        ))}
        {!!gate.issues.length && (
          <div className="gateReasons">
            {gate.issues.map((x) => (
              <span key={x}>
                <AlertCircle size={15} />
                {x}
              </span>
            ))}
            {gate.prior?.can_refresh && !closing?.closed && (
              <Button
                onClick={() =>
                  ask(
                    "refresh_prior",
                    "更新上月结转",
                    "请先核对上月版本和核销凭证。更新后会重新比较期初，保留本期已编辑的事项。请逐项核实这些事项有无重复核销，并确认应核范围。",
                    { token: gate.prior!.token },
                  )
                }
              >
                更新上月结转
              </Button>
            )}
          </div>
        )}
      </div>
      {gate.continuity.length > 0 && (
        <div className="panel">
          <div className="bar">
            <h2>期初与上月期末不一致</h2>
          </div>
          {gate.continuity.map((d) => {
            const c = s.checks.find((c) => c.banks.includes(d.row));
            return (
              <div className="bar" key={d.key}>
                <button
                  className="inlineLink"
                  onClick={() => inspect({ focus: [d.row] })}
                >
                  {c?.company}　
                  {c?.combined_accounts?.[c.banks.indexOf(d.row)] ?? c?.account}
                </button>
                <span>
                  {money(d.previous)} → {money(d.opening)} {c?.currency}
                </span>
                <small>{d.note}</small>
                <div className="grow" />
                <Button
                  onClick={() =>
                    ask(
                      "continuity",
                      "记录核实结果",
                      "请核实两期原件，记录差异原因与凭证。此操作不改动任何金额。",
                      { key: d.key },
                    )
                  }
                >
                  {d.note ? "更新意见" : "核实差异"}
                </Button>
              </div>
            );
          })}
        </div>
      )}
      <div className="panel">
        <div className="bar">
          <h2>历史版本</h2>
          <small>完成核对时保存</small>
        </div>
        {!!gate.changed.length && (
          <details>
            <summary>与上一版本相比，{gate.changed.length} 组有变化</summary>
            {gate.changed.map((line) => (
              <p key={line}>{line}</p>
            ))}
          </details>
        )}
        {!closing?.versions.length && (
          <p className="muted">暂无已完成的核对版本</p>
        )}
        {closing?.versions
          .map((v, i) => (
            <details key={v.at}>
              <summary>
                第 {i + 1} 版　{temporary(v.at)}　{v.operator}　·　
                {v.checks.length} 组，{v.open} 项跟踪中
              </summary>
              {v.register ? (
                <details>
                  <summary>
                    月结时的账户清单 · {v.register.accounts.length} 项
                  </summary>
                  <div className="scroll">
                    <table>
                      <thead>
                        <tr>
                          {[
                            "子公司 / 银行",
                            "本地账号",
                            "币种",
                            "启用日期",
                            "销户日期",
                            "来源",
                            "本月豁免理由",
                          ].map((k) => (
                            <th key={k}>{k}</th>
                          ))}
                        </tr>
                      </thead>
                      <tbody>
                        {v.register.accounts.map((a) => (
                          <tr key={a.id}>
                            <td>
                              {a.company} / {a.bank}
                            </td>
                            <td>{a.account}</td>
                            <td>{a.currency}</td>
                            <td>{a.opened || "—"}</td>
                            <td>{a.closed || "—"}</td>
                            <td>{a.source || "—"}</td>
                            <td>{a.waiver || "—"}</td>
                          </tr>
                        ))}
                      </tbody>
                    </table>
                  </div>
                </details>
              ) : (
                <p className="muted">该历史版本未单独保存账户清单。</p>
              )}
              <div className="scroll">
                <table>
                  <thead>
                    <tr>
                      {[
                        "公司 / 银行",
                        "账号",
                        "币种",
                        "企业余额",
                        "银行余额",
                        "结论",
                        "原因",
                      ].map((x) => (
                        <th key={x}>{x}</th>
                      ))}
                    </tr>
                  </thead>
                  <tbody>
                    {v.checks.map((c, j) => (
                      <tr key={j}>
                        <td>
                          {c.company} / {c.bank}
                        </td>
                        <td>
                          {c.combined_accounts?.length
                            ? c.combined_accounts.join(" + ")
                            : c.account}
                        </td>
                        <td>{c.currency}</td>
                        <td>{money(c.journal)}</td>
                        <td>{money(c.statement)}</td>
                        <td>{c.status}</td>
                        <td>{c.reason}</td>
                      </tr>
                    ))}
                  </tbody>
                </table>
              </div>
            </details>
          ))
          .reverse()}
      </div>
      <p>
        期初检查仅适用于首次创建任务时已有上月已核版本，且本期原件明确覆盖整月并含期初余额的同一账户。
      </p>
    </section>
  );
}

const reminderKey = (c: Check) =>
  JSON.stringify([
    c.company,
    c.bank,
    c.account,
    c.currency,
    c.date,
    c.next_action,
  ]);
const masked = (v: string) =>
  v.length > 4 ? "•••• " + v.slice(-4) : "账号待核";
function needed(c: Check) {
  return !c.forms.length && !c.banks.length
    ? "银行对账单及余额调节表"
    : !c.banks.length
      ? "银行原始对账单"
      : "余额调节表";
}
export function Requests(props: Props & { append: () => void }) {
  const { task, back, snapshot: s, go, append } = props;
  const ask = useMonthly(props);
  const { message: toast } = App.useApp();
  const [company, select] = useState("");
  const pairs = new Set(
    s.pairs
      .filter((p) => p.state === "pending")
      .flatMap((p) => [p.bank_id, p.form_id]),
  );
  const { rows, held } = requestQueue(task, s, pairs);
  const firms = Array.from(new Set(rows.map((c) => c.company)));
  const active = firms.includes(company) ? company : firms[0];
  const shown = rows.filter((c) => c.company === active);
  const record = (c: Check) => task.closing?.reminders[reminderKey(c)];
  const text = shown
    .filter((c) => record(c)?.status !== "已补件")
    .map((c) =>
      [c.bank, masked(c.account), c.currency, c.date, needed(c)].join("　"),
    )
    .join("\n");
  async function copy() {
    const note =
      active +
      "，请协助核实并补充 " +
      task.month +
      " 的下列资料，已提交的请告知对应文件及页码。\n" +
      text;
    try {
      await navigator.clipboard.writeText(note);
      toast.success("已复制脱敏摘要，未发送任何消息");
    } catch {
      const field = document.createElement("textarea");
      field.value = note;
      document.body.append(field);
      field.select();
      const ok = document.execCommand("copy");
      field.remove();
      if (ok) toast.success("已复制");
      else toast.warning("请在摘要中手工复制");
    }
  }
  return (
    <section className="monthly">
      <div className="heading">
        <div>
          <h1>补件清单</h1>
          <p>已排除本月豁免和身份待核的账户。补件进度不会替代余额核对。</p>
        </div>
        <div className="actions">
          <Button onClick={back}>返回工作台</Button>
          <Button
            type="primary"
            icon={<FolderPlus size={16} />}
            onClick={append}
          >
            补充单据
          </Button>
        </div>
      </div>
      {!!pairs.size && (
        <div className="notice">
          还有 {pairs.size / 2} 对账号关系待确认。　
          <button className="inlineLink" onClick={() => go("pairing")}>
            先核对账号
          </button>
        </div>
      )}
      {!!held.length && (
        <div className="notice">
          <details>
            <summary>{held.length} 组可能已有对应材料，暂缓催收</summary>
            {held.map((c) => (
              <p key={reminderKey(c)}>
                {c.company}　{c.bank}　{masked(c.account)}　{c.currency}
              </p>
            ))}
            <button className="inlineLink" onClick={() => go("checks")}>
              先核实账户与原件
            </button>
          </details>
        </div>
      )}
      <div className="panel">
        {firms.length ? (
          <>
            <div className="bar">
              <select
                aria-label="补件子公司"
                value={active}
                onChange={(e) => select(e.target.value)}
              >
                {firms.map((f) => (
                  <option key={f}>{f}</option>
                ))}
              </select>
              <small>{shown.length} 组</small>
              <div className="grow" />
              <Button onClick={copy} disabled={!text} icon={<Copy size={15} />}>
                复制脱敏摘要
              </Button>
            </div>
            <div className="scroll">
              <table>
                <thead>
                  <tr>
                    {[
                      "银行",
                      "账号",
                      "币种",
                      "截止日",
                      "所缺资料",
                      "补件进度",
                      "",
                    ].map((x) => (
                      <th key={x}>{x}</th>
                    ))}
                  </tr>
                </thead>
                <tbody>
                  {shown.map((c) => {
                    const key = reminderKey(c),
                      r = record(c);
                    return (
                      <tr key={key}>
                        <td>{c.bank}</td>
                        <td>{masked(c.account)}</td>
                        <td>{c.currency}</td>
                        <td>{c.date}</td>
                        <td>{needed(c)}</td>
                        <td>
                          {r?.status || "未提醒"}
                          <small title={r?.note}>
                            {r
                              ? temporary(r.time) + " " + r.note.slice(0, 25)
                              : ""}
                          </small>
                        </td>
                        <td>
                          <select
                            aria-label={"更新补件状态" + c.account}
                            value=""
                            onChange={(e) => {
                              if (e.target.value)
                                ask(
                                  "reminder",
                                  "更新补件进度",
                                  e.target.value +
                                    " · 已补件仍需加入原件重新核对。",
                                  { key, status: e.target.value },
                                  true,
                                );
                            }}
                          >
                            <option value="">更新进度</option>
                            {[
                              "未提醒",
                              "已提醒",
                              "等待回复",
                              "已补件",
                              "需退回",
                            ].map((x) => (
                              <option key={x}>{x}</option>
                            ))}
                          </select>
                        </td>
                      </tr>
                    );
                  })}
                </tbody>
              </table>
            </div>
            <details>
              <summary>预览待补件摘要</summary>
              <p style={{ whiteSpace: "pre-wrap" }}>
                {text || "本公司无待提醒记录"}
              </p>
            </details>
          </>
        ) : (
          <p className="muted">
            <CheckCircle2 size={16} /> 暂无明确需要补收的单据
          </p>
        )}
      </div>
    </section>
  );
}

// A register-only placeholder has no source IDs. A date or bank discrepancy
// can leave the actual document in another group. Hold the reminder only,
// without matching that record, filling its date or changing the closing gate.
function requestQueue(task: Task, s: Snapshot, pending: Set<string>) {
  const norm = (v: string) => v.replace(/\s/g, "").toUpperCase();
  const compact = (v: string) => norm(v).replace(/[./\-‐‑–－]/g, "");
  const related = (a: string, b: string) =>
    !!a &&
    !!b &&
    (a === b ||
      (Math.min(a.length, b.length) >= 5 && (a.includes(b) || b.includes(a))));
  const positions = new Map(s.scope.positions.map((p) => [p.id, p]));
  const registered = s.scope.confirmed
    ? (task.scope?.accounts ?? []).filter((a) => positions.get(a.id)?.active)
    : [];
  const unresolved = new Set(
    s.checks
      .filter((c) => ["review", "conflict"].includes(c.next_action))
      .flatMap(groupRows),
  );
  const sources = task.rows
    .filter(
      (r) =>
        r.state !== "excluded" && (pending.has(r.id) || unresolved.has(r.id)),
    )
    .map((r) => ({
      id: r.id,
      kind: task.docs[r.source].kind,
      company: norm(task.docs[r.source].company),
      currency: norm(r.currency),
      numbers: [r.account, r.raw_account, ...r.aliases]
        .filter(Boolean)
        .map(compact),
    }));
  const rows: Check[] = [],
    held: Check[] = [];
  for (const c of s.checks) {
    if (passed(c) || !["statement", "form"].includes(c.next_action)) continue;
    const ids = groupRows(c);
    if (ids.some((id) => pending.has(id))) continue;
    const company = norm(c.company),
      currency = norm(c.currency);
    const account = compact(c.account);
    const matches = registered.filter(
      (a) =>
        norm(a.company) === company &&
        norm(a.currency) === currency &&
        norm(a.account) === norm(c.account) &&
        positions.get(a.id)?.cutoff === c.date,
    );
    const sameBank = matches.find((a) => norm(a.bank) === norm(c.bank));
    if (sameBank?.waiver) continue;
    if (!sameBank && matches.some((a) => a.waiver)) {
      // A bank alias can be resolved by Rust even when the printed names differ.
      const outside = s.scope.outside_accounts.some(
        (a) =>
          a.company === c.company &&
          a.bank === c.bank &&
          a.account === c.account &&
          a.currency === c.currency &&
          a.source === c.date,
      );
      if (matches.length > 1 || outside) held.push(c);
      continue;
    }
    const possible =
      s.combined?.groups.some(
        (group) =>
          !group.confirmed &&
          (ids.includes(group.form_id) ||
            group.bank_ids.some((id) => ids.includes(id))),
      ) ||
      sources.some(
        (r) =>
          r.company === company &&
          (!r.currency || r.currency === currency) &&
          !(r.kind === "bank" ? c.banks : c.forms).length &&
          r.numbers.some((v) => related(account, v)) &&
          !s.pairs.some(
            (p) =>
              p.state === "rejected" &&
              ((p.bank_id === r.id && ids.includes(p.form_id)) ||
                (p.form_id === r.id && ids.includes(p.bank_id))),
          ),
      );
    (possible ? held : rows).push(c);
  }
  return { rows, held };
}
