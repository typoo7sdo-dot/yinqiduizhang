import { useEffect, useState } from "react";
import { App, Button } from "antd";
import {
  ArrowLeft,
  ChevronLeft,
  ChevronRight,
  ArrowUpRight,
  ArrowRight,
  Undo2,
  ScanSearch,
  Landmark,
  FileSpreadsheet,
  Info,
} from "lucide-react";
import { Task, Row, api, file, message, money, revision } from "./data";
import { Tag } from "./panels";
import "./pairing.css";

export type Candidate = {
  bank_id: string;
  form_id: string;
  bank_name: string;
  form_name: string;
  bank_account: string;
  form_account: string;
  local_account: string;
  verified_bank: string;
  remembered: boolean;
  state: "pending" | "confirmed" | "rejected";
};
type Props = {
  task: Task;
  pairs: Candidate[];
  setTask: (t: Task) => void;
  back: () => void;
  setEditing: (value: boolean) => void;
  open: (row: Row) => void;
};
const labels = {
  pending: "待核实是否同一账户",
  confirmed: "已确认同户",
  rejected: "已确认不同户",
};
const key = (p: Candidate) => JSON.stringify([p.bank_id, p.form_id]);
// Remember only the row IDs while viewing a source, never balances or pending edits.
let cursor: { task: string; selected: string; history: boolean } | undefined;
const compact = (s: string) => s.replace(/[\s/.\-‐‑–－]/g, "").toUpperCase();
function Highlight({ value, other }: { value: string; other: string }) {
  const full = compact(value),
    part = compact(other);
  if (part.includes(full)) return <mark>{value}</mark>;
  const from = full.indexOf(part);
  if (from < 0) return <>{value}</>;
  const digits = Array.from(value.matchAll(/[a-zA-Z0-9]/g), (m) => m.index);
  const first = digits[from],
    last = digits[from + part.length - 1] + 1;
  return (
    <>
      {value.slice(0, first)}
      <mark>{value.slice(first, last)}</mark>
      {value.slice(last)}
    </>
  );
}

function Source({
  task,
  row,
  pair,
  open,
}: {
  task: Task;
  row: Row;
  pair: Candidate;
  open: () => void;
}) {
  const doc = task.docs[row.source],
    bank = doc.kind === "bank";
  const Icon = bank ? Landmark : FileSpreadsheet;
  const page =
    doc.sheets[row.page - 1] ||
    "第 " +
      row.page +
      (row.end_page !== row.page ? "–" + row.end_page : "") +
      " 页";
  return (
    <div className="pairSource">
      <div className="pairLine">
        <Icon size={17} />
        <strong>{bank ? "银行对账单" : "银行余额调节表"}</strong>
        <button onClick={open}>
          查看原件 <ArrowUpRight size={14} />
        </button>
      </div>
      <div className="pairSheet">
        <div>
          {(bank ? pair.bank_name : pair.form_name) || "银行名称待核实"}
        </div>
        <div className="pairNumber">
          <Highlight
            value={bank ? pair.bank_account : pair.form_account}
            other={bank ? pair.form_account : pair.bank_account}
          />
        </div>
        <div className="pairLine">
          <span>{bank ? "期末余额" : "调节前银行余额"}</span>
          <strong>{money(row.amounts[bank ? 0 : 1])}</strong>
        </div>
      </div>
      <div className="pairLine pairLocation">
        <span title={file(doc)}>{file(doc)}</span>
        <small>{page}</small>
        <Tag row={row} />
      </div>
      {!!row.evidence.length && (
        <details>
          <summary>查看原文摘录</summary>
          {row.evidence.map((s, i) => (
            <p key={i}>{s}</p>
          ))}
        </details>
      )}
    </div>
  );
}

export function PairingPanel(props: Props) {
  const { task, pairs, back } = props;
  const prior = cursor?.task === task.id ? cursor : undefined;
  const [selected, select] = useState(prior?.selected || "");
  const [history, setHistory] = useState(prior?.history ?? false);
  const pending = pairs.filter((p) => p.state === "pending");
  const past = pairs.filter((p) => p.state !== "pending");
  const list = history ? past : pending;
  const index = Math.max(
    0,
    list.findIndex((p) => key(p) === selected),
  );
  const pair = list[index];
  const [editing, setGuard] = useState(false);
  const { modal } = App.useApp();
  function guard(action: () => void) {
    if (!editing) return action();
    modal.confirm({
      title: "放弃本次未提交的选择？",
      okText: "放弃并继续",
      cancelText: "留在当前记录",
      onOk: action,
    });
  }
  function move(p: Candidate) {
    if (p === pair) return;
    guard(() => select(key(p)));
  }
  function switchList(toHistory: boolean) {
    if (history === toHistory) return;
    guard(() => {
      setHistory(toHistory);
      select("");
    });
  }
  return (
    <section className="pairView">
      <div className="pairHead pairLine">
        <Button
          type="text"
          aria-label="返回"
          icon={<ArrowLeft size={18} />}
          onClick={() =>
            guard(() => {
              cursor = undefined;
              back();
            })
          }
        />
        <h1>核对长短账号</h1>
        <div className="grow" />
        {!!pair && (
          <>
            <Button
              icon={<ChevronLeft size={15} />}
              disabled={index === 0 || editing}
              onClick={() => move(list[index - 1])}
            >
              上一对
            </Button>
            <span>
              {index + 1} / {list.length}
            </span>
            <Button
              icon={<ChevronRight size={15} />}
              iconPosition="end"
              disabled={index === list.length - 1 || editing}
              onClick={() => move(list[index + 1])}
            >
              下一对
            </Button>
          </>
        )}
      </div>
      <div className="pairLayout">
        <div className="pairRail">
          <div className="pairTabs">
            <button aria-pressed={!history} onClick={() => switchList(false)}>
              待确认 {pending.length}
            </button>
            <button aria-pressed={history} onClick={() => switchList(true)}>
              已处理 {past.length}
            </button>
          </div>
          {list.map((p) => {
            const r = task.rows.find((x) => x.id === p.bank_id)!;
            return (
              <button
                className="pairCase"
                key={key(p)}
                aria-current={p === pair}
                onClick={() => move(p)}
              >
                <strong>
                  {task.docs[r.source].company} · {r.currency}
                </strong>
                <small>
                  {p.state === "pending" ? "长短账号" : labels[p.state]}　···
                  {p.bank_account.slice(-4)}
                </small>
              </button>
            );
          })}
        </div>
        {pair ? (
          <Decision
            {...props}
            key={key(pair) + pair.state}
            pair={pair}
            setGuard={setGuard}
            inspect={(row) =>
              guard(() => {
                cursor = { task: task.id, selected: key(pair), history };
                props.open(row);
              })
            }
            defer={() =>
              list.length > 1
                ? move(list[(index + 1) % list.length])
                : guard(back)
            }
            reset={() => {
              cursor = undefined;
              select("");
            }}
          />
        ) : (
          <div className="pairEmpty">
            <ScanSearch size={32} />
            <h2>{history ? "暂无已处理记录" : "暂无需要确认的长短账号"}</h2>
            <Button onClick={back}>返回</Button>
          </div>
        )}
      </div>
    </section>
  );
}

type DecisionProps = Props & {
  pair: Candidate;
  inspect: (row: Row) => void;
  defer: () => void;
  reset: () => void;
  setGuard: (value: boolean) => void;
};
function Decision({
  pair: p,
  task,
  setTask,
  setEditing,
  setGuard,
  inspect,
  defer,
  reset,
}: DecisionProps) {
  const { message: toast, modal } = App.useApp();
  const [account, pick] = useState("");
  const [choice, choose] = useState("");
  const [other, name] = useState("");
  const [remember, rememberRule] = useState(false);
  const [busy, wait] = useState(false);
  const dirty = !!(account || choice || remember || busy);
  useEffect(() => {
    setGuard(dirty);
    setEditing(dirty);
    return () => {
      setGuard(false);
      setEditing(false);
    };
  }, [dirty, setGuard, setEditing]);
  const bank = task.rows.find((x) => x.id === p.bank_id)!;
  const form = task.rows.find((x) => x.id === p.form_id)!;
  const names = [
    ...new Set([p.bank_name, p.form_name].map((n) => n.trim()).filter(Boolean)),
  ];
  const verifiedBank = (choice === "other" ? other : choice).trim();
  const canRemember = [bank, form].every(
    (r) => r.bank.trim() && r.raw_account && r.raw_account === r.account,
  );
  const pending = p.state === "pending";
  async function commit(action: "confirm" | "reject" | "undo") {
    if (busy) return;
    wait(true);
    try {
      const updated = await api<Task>("monthly_action", {
        ...revision(task),
        area: "pairing",
        payload: {
          action,
          bank_id: p.bank_id,
          form_id: p.form_id,
          ...(action === "confirm"
            ? {
                local_account: account,
                verified_bank: verifiedBank,
                bank_verified: !!verifiedBank,
                remember,
              }
            : {}),
        },
      });
      reset();
      setTask(updated);
      toast.success(
        action === "undo"
          ? "已撤销本次判断"
          : action === "reject"
            ? "已保留为两个独立账户"
            : "同户关系已确认，系统将重新核对来源和余额",
      );
    } catch (e) {
      toast.error(message(e));
    } finally {
      wait(false);
    }
  }
  return (
    <div className="pairDetail">
      <div className="pairLine pairTitle">
        <h2>{task.docs[bank.source].company}</h2>
        <span className={"tag " + (pending ? "pending" : "confirmed")}>
          {labels[p.state]}
        </span>
        <small>
          {bank.date}　/　{bank.currency}
        </small>
      </div>
      <div className="pairColumns">
        {[bank, form].map((r) => (
          <Source
            pair={p}
            key={r.id}
            row={r}
            task={task}
            open={() => inspect(r)}
          />
        ))}
      </div>
      {pending ? (
        <div className="pairDecision">
          <div className="pairNotice">
            <Info size={16} />
            短号完整出现在长号中，两份材料的银行余额相同。请核实开户行及本地收付款账号。
          </div>
          <div className="pairColumns">
            <label>
              本地收付款账号
              <select
                value={account}
                onChange={(e) => pick(e.target.value)}
                disabled={busy}
              >
                <option value="">请选择实际收付款账号</option>
                {[p.bank_account, p.form_account].map((a) => (
                  <option key={a} value={a.trim()}>
                    {a}
                  </option>
                ))}
              </select>
            </label>
            <label>
              核实后的开户行
              <select
                value={choice}
                onChange={(e) => choose(e.target.value)}
                disabled={busy}
              >
                <option value="">核实同一家银行后选择</option>
                {names.map((n) => (
                  <option key={n}>{n}</option>
                ))}
                <option value="other">手工填写已核实的银行名称</option>
              </select>
              {choice === "other" && (
                <input
                  aria-label="银行名称"
                  value={other}
                  onChange={(e) => name(e.target.value)}
                  disabled={busy}
                />
              )}
            </label>
          </div>
          {canRemember && (
            <label className="pairRemember">
              <input
                type="checkbox"
                checked={remember}
                onChange={(e) => rememberRule(e.target.checked)}
                disabled={busy}
              />
              记住该公司、银行和币种下的原账号对应关系
            </label>
          )}
          {dirty && (
            <button
              className="pairReset"
              disabled={busy}
              onClick={() => {
                pick("");
                choose("");
                name("");
                rememberRule(false);
              }}
            >
              清空选择
            </button>
          )}
          {(bank.journal || form.adjustments_confirmed) && (
            <p className="warn">
              更改账号或银行后，相关补录或调节项目需重新核实。
            </p>
          )}
        </div>
      ) : (
        <p className="pairResolved">
          {p.state === "confirmed"
            ? [
                p.verified_bank,
                p.local_account,
                p.remembered ? "已记录账号映射" : "仅限本次任务",
              ].join("　·　")
            : "两份材料保留为独立记录。"}
        </p>
      )}
      <div className="pairActions pairLine">
        {pending ? (
          <>
            <Button type="text" disabled={busy} onClick={defer}>
              暂不判断
            </Button>
            <div className="grow" />
            <Button
              disabled={busy}
              onClick={() =>
                modal.confirm({
                  title: "确认是不同账户？",
                  content: "两份材料将继续独立核对，允许撤销。",
                  okText: "确认不同户",
                  onOk: () => commit("reject"),
                })
              }
            >
              确认是不同账户
            </Button>
            <Button
              type="primary"
              disabled={!account || !verifiedBank || busy}
              icon={<ArrowRight size={15} />}
              iconPosition="end"
              onClick={() => commit("confirm")}
            >
              确认同户并重新对账
            </Button>
          </>
        ) : (
          <>
            <div className="grow" />
            <Button
              icon={<Undo2 size={15} />}
              disabled={busy}
              onClick={() =>
                modal.confirm({
                  title: "撤销本次判断？",
                  content:
                    p.state === "confirmed"
                      ? "将恢复原账号和银行名称，重新对账。本次新增的记忆映射也将移除。"
                      : "恢复为待核实的候选关系。",
                  okText: "撤销判断",
                  onOk: () => commit("undo"),
                })
              }
            >
              撤销判断
            </Button>
          </>
        )}
      </div>
    </div>
  );
}
