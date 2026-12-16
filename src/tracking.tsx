import { useState } from "react";
import { App, Button, Drawer } from "antd";
import { ArrowLeft, ChevronRight, Search, ListChecks } from "lucide-react";
import { api, message, money, revision, Task } from "./data";
import type { Check } from "./workspace";
import "./tracking.css";

type Source = {
  key: string;
  month: string;
  form: string;
  location: string;
  company: string;
  bank: string;
  account: string;
  currency: string;
  direction: number;
  total: string;
};
type Suggestion = { source: Source; remaining: string; candidates: string[] };
type Entry = {
  id: string;
  source: Source;
  amount: string;
  left: string;
  first: string;
  detail: string;
  owner: string;
  plan: string;
  voided: string;
  links: { source: Source; amount: string; evidence: string }[];
  payments: { date: string; month: string; amount: string; evidence: string }[];
};
export type TrackingData = { prior: string; items: Entry[] };
export type TrackingSummary = {
  open: number;
  overdue: number;
  unassigned: number;
  carried: number;
  late: string[];
  repeated: string[];
  absent: string[];
  changed?: string[];
  suggestions: Suggestion[];
};
type Props = {
  task: Task;
  summary: TrackingSummary;
  checks: Check[];
  back: () => void;
  setTask: (t: Task) => void;
  setEditing: (v: boolean) => void;
};
type Line = {
  source: Source;
  entry?: Entry;
  suggestion?: Suggestion;
  key: string;
};
const names = [
  "银行已收，企业未收",
  "银行已付，企业未付",
  "企业已收，银行未收",
  "企业已付，银行未付",
];
const finished = (i?: Entry) => !!i && (!!i.voided || i.left === "0");
const pendingName = (d: number) => (d < 2 ? "待企业入账" : "待银行入账");
function status(row: Line, summary: TrackingSummary) {
  const i = row.entry;
  if (!i) return ["pending", "待登记"];
  if (i.voided) return ["", "已撤销"];
  if (finished(i)) return ["auto", "已核销"];
  if (summary.changed?.includes(i.id)) return ["pending", "来源已变化"];
  if (summary.late.includes(i.id)) return ["conflict", "已逾期"];
  if (!i.owner || !i.plan) return ["pending", "待分派"];
  return [
    "confirmed",
    i.payments.length ? "部分核销" : pendingName(i.source.direction),
  ];
}
export function TrackingPanel({
  task,
  summary,
  checks,
  back,
  setTask,
  setEditing,
}: Props) {
  const { message: toast, modal } = App.useApp();
  const [filter, setFilter] = useState("open");
  const [q, setQ] = useState("");
  const [key, pick] = useState("");
  const [dirty, edit] = useState(false);
  const [busy, wait] = useState(false);
  const items = task.tracking?.items ?? [];
  const rows: Line[] = [
    ...summary.suggestions.map((suggestion) => ({
      source: suggestion.source,
      suggestion,
      key: suggestion.source.key,
    })),
    ...items.map((entry) => ({ source: entry.source, entry, key: entry.id })),
  ];
  const tabs: [string, string, number][] = [
    ["open", "待跟进", summary.open],
    ["late", "已逾期", summary.overdue],
    ["repeated", "连续出现", summary.repeated.length],
    ["absent", "本月未见", summary.absent.length],
    ["finished", "已结束", items.filter(finished).length],
  ];
  const active = rows.find((r) => r.key === key);
  const filtered = rows.filter(({ entry, source, key }) => {
    const match =
      filter === "open"
        ? !finished(entry)
        : filter === "finished"
          ? finished(entry)
          : filter === "late"
            ? summary.late.includes(key)
            : filter === "repeated"
              ? summary.repeated.includes(key)
              : summary.absent.includes(key);
    return (
      match &&
      [
        source.company,
        source.bank,
        source.currency,
        source.account,
        entry?.owner,
        entry?.detail,
        names[source.direction],
      ]
        .join(" ")
        .toUpperCase()
        .includes(q.trim().toUpperCase())
    );
  });
  function change(state: boolean) {
    edit(state);
    setEditing(state);
  }
  function close() {
    pick("");
    change(false);
  }
  function cancel() {
    if (busy) return;
    if (!dirty) {
      close();
      return;
    }
    modal.confirm({
      title: "放弃未保存的修改？",
      okText: "放弃修改",
      cancelText: "继续填写",
      onOk: close,
    });
  }
  async function save(payload: Record<string, string>) {
    if (busy) return;
    wait(true);
    try {
      const next = await api<Task>("monthly_action", {
        ...revision(task),
        area: "tracking",
        payload,
      });
      close();
      setTask(next);
      toast.success(
        payload.action === "clear"
          ? "已保存核销凭证与剩余金额"
          : "跟进记录已更新",
      );
    } catch (e) {
      toast.error(message(e));
    } finally {
      wait(false);
    }
  }
  return (
    <section className="tr-page">
      <div className="heading">
        <div>
          <h1>未达跟踪</h1>
          <p>
            {summary.unassigned
              ? summary.unassigned + " 项待登记或分派，需落实负责人和跟进日。"
              : "核销需要后续凭证，余额相符后仍可跟进。"}
            {summary.carried > 0 &&
              "上月带入 " + summary.carried + " 项仍未核销。"}
          </p>
        </div>
        <Button onClick={back} icon={<ArrowLeft size={15} />}>
          返回工作台
        </Button>
      </div>
      <div className="panel">
        <div className="tr-bar">
          <div>
            {tabs.map(([id, text, n]) => (
              <button
                key={id}
                aria-pressed={filter === id}
                onClick={() => setFilter(id)}
              >
                {text} <span>{n}</span>
              </button>
            ))}
          </div>
          <label className="search">
            <Search size={16} />
            <input
              type="search"
              aria-label="搜索未达事项"
              placeholder="账号、公司、负责人"
              value={q}
              onChange={(e) => setQ(e.target.value)}
            />
          </label>
        </div>
        <div className="scroll">
          <table className="records">
            <thead>
              <tr>
                <th>公司 / 账号</th>
                <th>未达事项</th>
                <th className="num">
                  {filter === "finished" ? "登记金额" : "待跟进金额"}
                </th>
                <th>负责人 / 跟进日</th>
                <th>状态</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              {filtered.map((row) => {
                const { source: s, entry: i, suggestion } = row;
                const [kind, label] = status(row, summary);
                return (
                  <tr key={row.key} onClick={() => pick(row.key)}>
                    <td>
                      {s.company}
                      <small>
                        {s.bank} · {s.account}
                      </small>
                    </td>
                    <td>
                      {names[s.direction]}
                      <small>
                        {i?.first || s.month} ·{" "}
                        {i?.detail
                          ? "明细"
                          : i
                            ? "汇总 · 缺逐笔证据"
                            : "调节表小计"}
                        {suggestion?.candidates.length ? " · 有上月候选" : ""}
                      </small>
                    </td>
                    <td className="num">
                      {money(
                        i
                          ? finished(i)
                            ? i.amount
                            : i.left
                          : suggestion!.remaining,
                      )}{" "}
                      {s.currency}
                    </td>
                    <td>
                      {i?.owner || "待分派"}
                      {i && <small>{i.plan}</small>}
                    </td>
                    <td>
                      <span className={"tag " + kind}>{label}</span>
                    </td>
                    <td>
                      <button
                        className="tr-open"
                        aria-label={(i ? "查看跟进 " : "登记跟进 ") + s.account}
                      >
                        {!i
                          ? "登记跟进"
                          : finished(i)
                            ? "查看记录"
                            : "跟进 / 核销"}{" "}
                        <ChevronRight size={14} />
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          {!filtered.length && (
            <div className="tr-empty">
              <ListChecks size={28} />
              <h2>{!rows.length ? "暂无未达事项" : "当前条件下没有记录"}</h2>
              {!rows.length && (
                <p>余额相符后，调节表中的非零项目会出现在这里。</p>
              )}
            </div>
          )}
        </div>
        <div className="tr-footer">
          上月未结事项只用于跟踪，不计入本月调节金额。连续出现仅提示同账户、同方向的项目，需核对凭证。
        </div>
      </div>
      <Drawer
        title={active?.suggestion ? "登记跟进" : "跟进记录"}
        width={530}
        open={!!active}
        onClose={cancel}
        destroyOnHidden
      >
        {active && (
          <Editor
            key={key}
            task={task}
            checks={checks}
            row={active}
            items={items}
            busy={busy}
            changed={!!summary.changed?.includes(key)}
            save={save}
            change={() => change(true)}
          />
        )}
      </Drawer>
    </section>
  );
}

type Mode = "register" | "detail" | "link" | "assign" | "clear" | "void";
const buttons: Record<Mode, string> = {
  register: "登记汇总事项",
  detail: "登记这笔明细",
  link: "确认关联上月事项",
  assign: "保存跟进安排",
  clear: "保存核销凭证",
  void: "撤销本次登记",
};
type EditorProps = Pick<Props, "task" | "checks"> & {
  row: Line;
  items: Entry[];
  busy: boolean;
  changed: boolean;
  save: (p: Record<string, string>) => Promise<void>;
  change: () => void;
};
function Editor({
  task,
  checks,
  row,
  items,
  busy,
  changed,
  save,
  change,
}: EditorProps) {
  const { source: s, entry: i, suggestion: proposal } = row;
  const candidates = items.filter((entry) =>
    proposal?.candidates.includes(entry.id),
  );
  const [mode, setMode] = useState<Mode>(
    i ? "clear" : candidates.length ? "link" : "register",
  );
  const [owner, setOwner] = useState(i?.owner || "");
  const [plan, setPlan] = useState(i?.plan || "");
  const [first, setFirst] = useState("");
  const [detail, setDetail] = useState("");
  const [amount, setAmount] = useState("");
  const [date, setDate] = useState("");
  const [ref, setRef] = useState("");
  const [proof, setProof] = useState<Record<string, string>>({});
  const current = checks.find(
    (c) =>
      c.forms.includes(s.form) &&
      s.month === task.month &&
      c.company === s.company &&
      c.currency === s.currency &&
      c.account === s.account,
  );
  const evidence = proof[mode] || "";
  const submit = () =>
    save({
      action: mode === "detail" ? "register" : mode,
      id: mode === "link" ? ref : i?.id || "",
      key: s.key,
      owner,
      plan,
      amount: mode === "register" ? proposal!.remaining : amount,
      first: mode === "detail" ? first : "",
      detail: mode === "detail" ? detail : "",
      date,
      evidence,
    });
  const options: [Mode, string][] = i
    ? [
        ["clear", "凭证核销"],
        ["assign", "调整跟进"],
      ]
    : [
        ["register", "汇总跟踪"],
        ["detail", "按明细登记"],
      ];
  if (i && i.source.month === task.month && !i.payments.length)
    options.push(["void", "撤销登记"]);
  if (candidates.length) options.push(["link", "关联上月"]);
  return (
    <div className="tr-detail">
      <div className="tr-source">
        <div>
          {s.company} · {s.bank} · {s.account}
        </div>
        <h2>{names[s.direction]}</h2>
        <strong>
          {money(i ? (finished(i) ? i.amount : i.left) : proposal!.remaining)}{" "}
          {s.currency}
        </strong>
        <div>
          {i
            ? i.voided
              ? "已撤销"
              : finished(i)
                ? "已核销"
                : "剩余未核销"
            : "尚未登记"}
          　·　
          {current ? "本月" + current.status : "首次跟踪于 " + s.month}
        </div>
      </div>
      <div className="tr-origin">
        {changed && (
          <p className="warn">
            当前单据已无法核实原登记小计。请先核对来源，若曾重复登记可撤销无核销记录的本月事项。
          </p>
        )}
        <strong>
          {s.month} 调节表小计　{money(s.total)} {s.currency}
        </strong>
        <p>{s.location}</p>
        {i && (
          <>
            <p>
              {i.first || s.month}　{i.detail || "汇总事项，缺逐笔证据"}
              　·　登记 {money(i.amount)} {s.currency}
            </p>
            <p>
              跟进人　{i.owner}　·　计划 {i.plan}
            </p>
            {i.links.map((a) => (
              <p key={a.source.key}>
                {a.source.month} 关联 {money(a.amount)} {s.currency}　
                {a.evidence}
                <br />
                {a.source.location}
              </p>
            ))}
            {i.payments.map((a, j) => (
              <p key={j}>
                {a.date} 核销 {money(a.amount)} {s.currency}　{a.evidence}
              </p>
            ))}
            {i.voided && <p>撤销原因　{i.voided}</p>}
          </>
        )}
      </div>
      {!finished(i) && (
        <form
          onChange={change}
          onSubmit={(e) => {
            e.preventDefault();
            void submit();
          }}
        >
          <div className="tr-tabs">
            {options.map(([value, name]) => (
              <button
                key={value}
                type="button"
                aria-pressed={mode === value}
                onClick={() => setMode(value)}
              >
                {name}
              </button>
            ))}
          </div>
          {mode === "register" && (
            <p>
              {candidates.length
                ? "有同方向的上月事项。若凭证一致，请先关联上月，避免重复登记。"
                : "只有小计时按汇总跟进，保留缺逐笔证据标记。"}
            </p>
          )}
          {mode === "detail" && (
            <>
              <label>
                首次出现日
                <input
                  type="date"
                  required
                  value={first}
                  onChange={(e) => setFirst(e.target.value)}
                />
              </label>
              <label>
                摘要或凭证号
                <input
                  required
                  value={detail}
                  onChange={(e) => setDetail(e.target.value)}
                  placeholder="按原件填写，余款继续保留待登记"
                />
              </label>
            </>
          )}
          {mode === "link" && (
            <>
              <p>
                只有确认属于同一事项时才关联。关联不会核销，也不调整任何账面金额。
              </p>
              <label>
                上月带入的事项
                <select
                  required
                  value={ref}
                  onChange={(e) => setRef(e.target.value)}
                >
                  <option value="">请选择核实过的事项</option>
                  {candidates.map((v) => (
                    <option key={v.id} value={v.id}>
                      {v.first || v.source.month} · {v.detail || "汇总"} · 余{" "}
                      {money(v.left)} {s.currency} · {v.owner}
                    </option>
                  ))}
                </select>
                {ref && (
                  <small>
                    来源　
                    {candidates.find((c) => c.id === ref)?.source.location}
                  </small>
                )}
              </label>
            </>
          )}
          {mode === "clear" && (
            <>
              <p>
                核销只更新当前任务。若已带入下月，请在最新任务登记，避免重复核销。
              </p>
              <label>
                后续凭证日期
                <input
                  required
                  type="date"
                  value={date}
                  onChange={(e) => setDate(e.target.value)}
                />
              </label>
            </>
          )}
          {["detail", "link", "clear"].includes(mode) && (
            <label>
              {mode === "link"
                ? "本期关联金额"
                : mode === "clear"
                  ? "本次核销金额"
                  : "明细金额"}
              （{s.currency}）
              <input
                required
                inputMode="decimal"
                placeholder={
                  mode === "clear"
                    ? "支持部分核销，余款继续跟进"
                    : "按原件填写，不超过待登记金额"
                }
                value={amount}
                onChange={(e) => setAmount(e.target.value)}
              />
            </label>
          )}
          {["register", "detail", "assign"].includes(mode) && (
            <div className="tr-pair">
              <label>
                负责人
                <input
                  value={owner}
                  required
                  placeholder="姓名"
                  onChange={(e) => setOwner(e.target.value)}
                />
              </label>
              <label>
                计划跟进日
                <input
                  value={plan}
                  type="date"
                  required
                  onChange={(e) => setPlan(e.target.value)}
                />
              </label>
            </div>
          )}
          {["link", "clear", "void"].includes(mode) && (
            <label>
              {mode === "void"
                ? "撤销原因"
                : mode === "link"
                  ? "确认同一事项的依据"
                  : "核销证据"}
              <textarea
                required
                rows={3}
                placeholder={
                  mode === "void"
                    ? "原登记会保留，原项目重新进入待登记清单"
                    : "银行入账原文、企业凭证号或核实说明"
                }
                value={evidence}
                onChange={(e) => setProof({ ...proof, [mode]: e.target.value })}
              />
            </label>
          )}
          <Button
            loading={busy}
            danger={mode === "void"}
            type="primary"
            htmlType="submit"
          >
            {buttons[mode]}
          </Button>
        </form>
      )}
    </div>
  );
}
