import { useEffect, useRef, useState } from "react";
import { App, Button, Select } from "antd";
import {
  ArrowLeft,
  ArrowRightLeft,
  AlertTriangle,
  ChevronLeft,
  ChevronRight,
  Landmark,
  FileSpreadsheet,
  BookmarkCheck,
  Link2,
  ScanSearch,
  Undo2,
} from "lucide-react";
import {
  Task,
  Row,
  Kind,
  api,
  file,
  message,
  money,
  monthEnd,
  revision,
  state,
  labels,
  titles,
} from "./data";
import { companyKey } from "./workspace";
import { Source } from "./review/source";
import "./review.css";
import "./manual-match.css";

type Pair = { bank_id: string; form_id: string };
type Hint = Pair & {
  account: string;
  bank: string;
  month: string;
  reason: string;
  state: "suggest" | "multiple" | "warning" | "exact";
};
type Identity = {
  account: string;
  bank: string;
  currency: string;
  date: string;
  note: string;
};
type Link = Pair &
  Identity & {
    at: string;
    state: "linked" | "deferred" | "stale";
    original_bank: Row;
    original_form: Row;
  };
export type ManualData = {
  banks: string[];
  forms: string[];
  recommendations: (Pair & { reason: string })[];
  links: Link[];
  hints?: Hint[];
  remembered?: Pair[];
};
type Props = {
  task: Task;
  data: ManualData;
  initial: string;
  close: () => void;
  setTask: (task: Task) => void;
  setEditing: (v: boolean) => void;
};
type Action = Pair &
  (
    | { action: "defer" | "undo" | "remember" }
    | (Identity & {
        action: "link";
        remember: boolean;
        identity_verified: boolean;
        period_verified: boolean;
      })
  );
type Tab = "pending" | "linked" | "deferred";
const same = (a: Pair, b: Pair) =>
  a.bank_id === b.bank_id && a.form_id === b.form_id;
const pairKey = (p: Pair) => JSON.stringify([p.bank_id, p.form_id]);
const getCompany = (t: Task, r: Row) => t.docs[r.source]?.company?.trim() || "";
const norm = (s?: string) => companyKey(s || "");
const outsideMonth = (task: Task, row: Row) =>
  !!row.date &&
  row.date !== task.month &&
  !row.date.startsWith(task.month + "-");
function compatible(t: Task, b: Row, f: Row) {
  const company = norm(getCompany(t, b));
  return (
    !!company &&
    company === norm(getCompany(t, f)) &&
    (!norm(b.currency) ||
      !norm(f.currency) ||
      norm(b.currency) === norm(f.currency))
  );
}

// Keep the source precision, including amounts too large for Number.
function difference(a: string, b: string) {
  const read = (raw: string) =>
    /^([+-]?(?:\d+|\d{1,3}(?:,\d{3})+))(?:\.(\d+))?$/.exec(raw.trim());
  const l = read(a),
    r = read(b);
  if (!l || !r) return;
  const precision = Math.max(l[2]?.length || 0, r[2]?.length || 0);
  const scaled = (v: RegExpExecArray) =>
    BigInt(v[1].replaceAll(",", "") + (v[2] || "").padEnd(precision, "0"));
  const delta = scaled(l) - scaled(r);
  if (!delta) return "0";
  const digits = (delta < 0n ? -delta : delta)
    .toString()
    .padStart(precision + 1, "0");
  return (
    (delta < 0n ? "-" : "") +
    (precision
      ? digits.slice(0, -precision) + "." + digits.slice(-precision)
      : digits)
  );
}

function Reader({
  task,
  row,
  comparison,
}: {
  task: Task;
  row: Row;
  comparison: boolean;
}) {
  const d = task.docs[row.source];
  const [page, setPage] = useState(row.page || 1);
  if (!d) return <div className="mmEmpty">原件不可用</div>;
  return (
    <div className="review mmReader">
      <Source
        task={task}
        row={row}
        comparison={comparison}
        page={page}
        setPage={setPage}
        term={row.account || row.amounts?.[comparison ? 1 : 0] || ""}
      />
    </div>
  );
}

function displayBalance(row: Row, bank: boolean) {
  const value = row.amounts?.[bank ? 0 : 1];
  if (!value && bank && row.candidates?.length === 1)
    return "候选 " + money(row.candidates[0]);
  return money(value || "");
}

function Choice({
  task,
  kind,
  rows,
  current,
  disabled,
  onPick,
  history,
}: {
  task: Task;
  kind: Kind;
  rows: Row[];
  current?: Row;
  disabled: boolean;
  onPick: (id: string) => void;
  history: boolean;
}) {
  const bank = kind === "bank";
  const Icon = bank ? Landmark : FileSpreadsheet;
  const title = titles[kind],
    r = current;
  const options = rows.map((x) => {
    const d = task.docs[x.source];
    const where = d.sheets?.[x.page - 1] || "第 " + x.page + " 页";
    const label = [x.account || "账号待核实", x.currency, x.bank, d.company]
      .filter(Boolean)
      .join(" · ");
    const detail = [file(d), where, x.date, displayBalance(x, bank)]
      .filter(Boolean)
      .join("　");
    return {
      value: x.id,
      label,
      detail,
      keywords: norm(
        [label, detail, x.raw_account, ...(x.aliases ?? [])].join(" "),
      ),
    };
  });
  return (
    <div className="mmSide">
      <div className="mmPicker">
        <div className="mmLine">
          <Icon size={16} />
          <h2>{title}</h2>
          <span className="grow" />
          {r && (
            <span className={"mmState " + state(r)}>
              {labels[state(r)] || "待核实"}
            </span>
          )}
        </div>
        {!history && (
          <Select
            showSearch
            allowClear
            aria-label={"选择" + title}
            placeholder={"搜索账号、银行或文件名"}
            value={r?.id}
            options={options}
            disabled={disabled}
            notFoundContent="没有符合条件的原件"
            filterOption={(text, item) => !!item?.keywords.includes(norm(text))}
            optionRender={({ data }) => (
              <div className="mmOption">
                {data.label}
                <small>{data.detail}</small>
              </div>
            )}
            onChange={(id) => onPick(id || "")}
          />
        )}
        {r && (
          <div className="mmMeta">
            <div title={[getCompany(task, r), r.bank, r.account].join(" · ")}>
              {history && <span>{r.bank} · </span>}
              <strong>{r.account || "账号待核实"}</strong>
            </div>
            <span>{r.date || "日期待核实"}</span>
            <b title={bank ? "对账单期末余额" : "调节前银行余额"}>
              {r.currency} {displayBalance(r, bank)}
            </b>
          </div>
        )}
      </div>
      {r ? (
        <Reader task={task} row={r} comparison={!bank} key={r.id} />
      ) : (
        <div className="mmEmpty">
          <ScanSearch size={29} />
          {rows.length ? "请选择" + title : "暂无可匹配的" + title}
        </div>
      )}
    </div>
  );
}

function cutoff(task: Task, company: string, identity: Identity) {
  const closed =
    task.scope?.confirmed &&
    task.scope.accounts?.find(
      (a) =>
        norm(a.company) === norm(company) &&
        norm(a.currency) === norm(identity.currency) &&
        norm(a.account) === norm(identity.account) &&
        norm(a.bank) === norm(identity.bank) &&
        a.closed?.startsWith(task.month + "-"),
    )?.closed;
  return closed || monthEnd(task.month);
}

// Keep the current source authoritative, even after selecting a different form.
const sourceAccount = (row: Row) => norm(row.account) || norm(row.raw_account);
function matchesSource(h: Hint, b: Row, f?: Row) {
  return [b, f].every(
    (r) => !r || !sourceAccount(r) || sourceAccount(r) === norm(h.account),
  );
}
const ambiguous = (hints: Hint[]) =>
  hints.some((h) => h.state === "multiple") ||
  new Set(hints.map((h) => JSON.stringify([norm(h.bank), norm(h.account)])))
    .size > 1;
const canUse = (h: Hint, b: Row, f: Row) =>
  (h.state === "suggest" || h.state === "multiple") &&
  !!norm(h.account) &&
  !!norm(h.bank) &&
  matchesSource(h, b, f);

function MemoryHints({
  hints,
  b,
  f,
  availableForms,
  selected,
  disabled,
  onUse,
}: {
  hints: Hint[];
  b: Row;
  f?: Row;
  availableForms?: Map<string, Row>;
  selected?: string;
  disabled: boolean;
  onUse?: (h: Hint) => void;
}) {
  if (!hints.length) return null;
  const multiple = ambiguous(hints);
  const warn =
    hints.some((h) => h.state === "warning") ||
    !hints.some((h) => matchesSource(h, b, f));
  return (
    <div
      className={"mmHints" + (warn ? " caution" : "")}
      aria-label="匹配记忆建议"
      role="note"
    >
      <strong>
        {warn ? <AlertTriangle size={14} /> : <BookmarkCheck size={14} />}
        {warn
          ? "匹配记忆与本月资料需核实"
          : multiple
            ? "匹配记忆 · 请选择账户"
            : "匹配记忆"}
      </strong>
      {hints.map((h, i) => {
        const target = f ?? availableForms?.get(h.form_id);
        const use = !!onUse && !!target && canUse(h, b, target);
        const chosen = !!selected && norm(selected) === norm(h.account);
        return (
          <div key={i} className="mmClue">
            <div>
              {h.month}　{h.bank}
            </div>
            <div className="mmLine">
              <b>{h.account}</b>
              {use && (multiple || !chosen) && (
                <button
                  type="button"
                  disabled={disabled || chosen}
                  aria-label={"选用账号 " + h.account}
                  onClick={() => onUse(h)}
                >
                  {chosen ? "已选用" : "选用"}
                </button>
              )}
            </div>
            {h.reason && <small>{h.reason}</small>}
          </div>
        );
      })}
    </div>
  );
}

function Verify({
  task,
  b,
  f,
  hints,
  picked,
  disabled,
  dirty,
  save,
  defer,
}: {
  task: Task;
  b: Row;
  f: Row;
  hints: Hint[];
  picked?: Hint;
  disabled: boolean;
  dirty: () => void;
  save: (payload: Action) => void;
  defer: () => void;
}) {
  const company = getCompany(task, b);
  const choices = (key: "account" | "bank" | "currency") => [
    ...new Set([b[key]?.trim(), f[key]?.trim()].filter(Boolean)),
  ];
  const currencies = choices("currency");
  const initial = (key: "account" | "bank") =>
    choices(key).length === 1 ? choices(key)[0] : "";
  const multiple = ambiguous(hints);
  const warning =
    hints.some((h) => h.state === "warning") ||
    (hints.length > 0 && !hints.some((h) => matchesSource(h, b, f)));
  const applyTo = (h: Hint, previous: Identity) => {
    // Preserve explicit spellings when neither side supports the remembered name.
    const bank = [b.bank, f.bank].some((name) => norm(name) === norm(h.bank))
      ? h.bank
      : previous.bank;
    const next = { ...previous, account: h.account, bank };
    next.date = cutoff(task, company, next);
    return next;
  };
  const [v, change] = useState<Identity>(() => {
    const identity = {
      account:
        (multiple || warning) && !sourceAccount(b) ? "" : initial("account"),
      bank: initial("bank"),
      currency: norm(currencies[0]),
      note: "",
      date: "",
    };
    const suggested =
      picked ??
      (hints.length === 1 && hints[0].state === "suggest"
        ? hints[0]
        : undefined);
    if (suggested && canUse(suggested, b, f))
      return applyTo(suggested, identity);
    identity.date = cutoff(task, company, identity);
    return identity;
  });
  const [owner, verifyOwner] = useState(false),
    [period, verifyPeriod] = useState(false),
    [remember, setRemember] = useState(true);
  const selectMemory = (h: Hint) => {
    if (!canUse(h, b, f) || disabled) return;
    dirty();
    verifyOwner(false);
    verifyPeriod(false);
    change(applyTo(h, v));
  };
  const expected = cutoff(task, company, v);
  const end = monthEnd(task.month);
  const update = (key: keyof Identity, value: string) => {
    const next = { ...v, [key]: value };
    if (key !== "note") {
      if (key !== "date") next.date = cutoff(task, company, next);
      verifyOwner(false);
      verifyPeriod(false);
    }
    dirty();
    change(next);
  };
  const fields = {
    account: "账号",
    bank: "银行",
    currency: "币种",
    date: "日期",
  };
  const issues = (Object.keys(fields) as (keyof typeof fields)[]).flatMap(
    (k) => {
      const x = b[k]?.trim(),
        y = f[k]?.trim();
      if (!x || !y) return [fields[k] + "缺失"];
      if (x !== y) return [fields[k] + "不一致"];
      if (x !== v[k].trim()) return [fields[k] + "已更正"];
      return [];
    },
  );
  if (warning && !issues.length) issues.push("历史信息需复核");
  const left = b.amounts?.[0] || "",
    right = f.amounts?.[1] || "";
  const delta = difference(left, right);
  const validDate = v.date === expected || v.date === end;
  const validCurrency =
    /^[A-Z]{3}$/.test(v.currency) && !["XXX", "UNK"].includes(v.currency);
  const validAccount =
    /[a-zA-Z0-9]/.test(v.account) && !/[*＊•…]|XXX/.test(norm(v.account));
  const block =
    outsideMonth(task, b) || outsideMonth(task, f)
      ? "原件不在本月，请先到原件复核中更正截止日期。"
      : currencies.length && !validCurrency
        ? "请先到原件复核中更正币种。"
        : "";
  const complete = !!(
    !block &&
    validAccount &&
    v.bank.trim() &&
    validCurrency &&
    validDate
  );
  const valid =
    complete &&
    (!issues.length || !!v.note.trim()) &&
    owner &&
    period &&
    compatible(task, b, f);
  const submit = () => {
    if (!valid || disabled) return;
    save({
      action: "link",
      remember,
      bank_id: b.id,
      form_id: f.id,
      account: v.account.trim(),
      bank: v.bank.trim(),
      currency: v.currency,
      date: v.date,
      note: v.note.trim(),
      identity_verified: owner,
      period_verified: period,
    });
  };
  return (
    <div className="mmInspector">
      <div className="mmFields">
        <h2 title={company}>{company}</h2>
        <div className={"mmDelta" + (delta === "0" ? " equal" : "")}>
          <span title="对账单期末余额减去调节前银行余额">银行余额差额</span>
          <strong>{delta === undefined ? "余额待核实" : money(delta)}</strong>
        </div>
        <MemoryHints
          hints={hints}
          b={b}
          f={f}
          selected={v.account}
          disabled={disabled || !!block}
          onUse={selectMemory}
        />
        {(block || issues.length > 0) && (
          <div className="mmWarning">
            <AlertTriangle size={15} />
            <span>{block || issues.join("、") + "，请说明依据。"}</span>
          </div>
        )}
        {!!issues.length && (b.journal || f.adjustments_confirmed) && (
          <small className="warn">
            更正账户或账期后，相关补录和调节项目须重新核实。
          </small>
        )}
        <fieldset disabled={disabled || !!block}>
          {(["account", "bank"] as const).map((k) => {
            const name = k === "account" ? "本地收付款账号" : "银行名称";
            return (
              <label key={k}>
                {name}
                <input
                  aria-label={name}
                  maxLength={255}
                  value={v[k]}
                  list={"mm" + k}
                  autoComplete="off"
                  placeholder={
                    choices(k).length > 1
                      ? "请选取或填写核实结果"
                      : "请填写" + name
                  }
                  onChange={(e) => update(k, e.target.value)}
                />
                <datalist id={"mm" + k}>
                  {choices(k).map((s) => (
                    <option key={s} value={s} />
                  ))}
                </datalist>
                {k === "account" && !!v.account && !validAccount && (
                  <small className="warn">请填写未遮挡的完整账号。</small>
                )}
              </label>
            );
          })}
          <div className="mmDates">
            <label>
              币种
              <input
                aria-label="币种"
                maxLength={3}
                placeholder="USD"
                value={v.currency}
                readOnly={!!currencies.length}
                onChange={(e) => update("currency", norm(e.target.value))}
              />
            </label>
            <label>
              截止日期
              {expected !== end && v.date === expected ? " · 销户日" : ""}
              <input
                type="date"
                aria-label="截止日期"
                min={expected}
                max={end}
                value={v.date}
                onChange={(e) => update("date", e.target.value)}
              />
            </label>
          </div>
          {!validDate && (
            <small className="warn">
              截止日期应为 {expected}
              {end !== expected ? " 或 " + end : ""}
            </small>
          )}
          <label>
            核实说明{issues.length ? " · 必填" : " · 选填"}
            <input
              aria-label="核实说明"
              maxLength={1000}
              value={v.note}
              placeholder="原件页码、账号对应依据等"
              onChange={(e) => update("note", e.target.value)}
            />
          </label>
          <label className="mmCheck">
            <input
              type="checkbox"
              checked={owner}
              onChange={(e) => {
                dirty();
                verifyOwner(e.target.checked);
              }}
            />
            已核实两份原件属于同一账户
          </label>
          <label className="mmCheck">
            <input
              type="checkbox"
              checked={period}
              onChange={(e) => {
                dirty();
                verifyPeriod(e.target.checked);
              }}
            />
            已核实账期和截止日期
          </label>
        </fieldset>
      </div>
      <div className="mmSubmit">
        <div className="mmRemember">
          <label className="mmCheck">
            <input
              type="checkbox"
              checked={remember}
              disabled={disabled || !!block}
              onChange={(e) => {
                dirty();
                setRemember(e.target.checked);
              }}
            />
            记住本次匹配
          </label>
          <small>
            {remember
              ? "仅在本项目后续月份推荐，余额和日期每月重核。"
              : "本次仅匹配当月原件，待复核余额不会自动通过。"}
          </small>
        </div>
        <div className="mmLine">
          <Button onClick={defer} disabled={disabled}>
            暂不处理
          </Button>
          <Button
            type="primary"
            icon={<Link2 size={15} />}
            onClick={submit}
            disabled={disabled || !valid}
          >
            确认匹配
          </Button>
        </div>
      </div>
    </div>
  );
}

export function ManualMatch(props: Props) {
  return (
    <MatchBoard
      key={JSON.stringify([props.task.id, props.task.updated, props.initial])}
      {...props}
    />
  );
}

function MatchBoard({
  task,
  data,
  initial,
  setEditing,
  setTask,
  close,
}: Props) {
  const { message: toast, modal } = App.useApp();
  const rows = new Map(task.rows.map((r) => [r.id, r]));
  const collect = (ids: string[] | undefined, kind: Kind) =>
    (ids ?? [])
      .map((id) => rows.get(id))
      .filter((r): r is Row => !!r && task.docs[r.source]?.kind === kind);
  const banks = collect(data?.banks, "bank"),
    forms = collect(data?.forms, "form");
  const availableBanks = new Map(banks.map((r) => [r.id, r])),
    availableForms = new Map(forms.map((r) => [r.id, r]));
  const links = data?.links ?? [];
  const linked = links.filter((l) => l.state !== "deferred"),
    deferred = links.filter((l) => l.state === "deferred");
  const existing = new Set(links.map(pairKey));
  const remembered = new Set((data?.remembered ?? []).map(pairKey));
  const memory = (data?.hints ?? []).filter((h) => {
    const bank = availableBanks.get(h.bank_id);
    const form = availableForms.get(h.form_id);
    return (
      bank &&
      h.month < task.month &&
      (!h.form_id ||
        (form && compatible(task, bank, form) && !existing.has(pairKey(h))))
    );
  });
  const hintsFor = (p: Pair) =>
    memory.filter(
      (h) =>
        h.bank_id === p.bank_id &&
        (!p.form_id || !h.form_id || h.form_id === p.form_id),
    );
  const recs = (data?.recommendations ?? []).filter((p) => {
    const bank = availableBanks.get(p.bank_id),
      form = availableForms.get(p.form_id);
    return (
      bank && form && compatible(task, bank, form) && !existing.has(pairKey(p))
    );
  });
  const contains = (p: Pair) =>
    !!initial && (initial === p.bank_id || initial === p.form_id);
  const previous =
    linked.find((p) => p.state === "linked" && contains(p)) ??
    deferred.find(contains) ??
    linked.find(contains);
  const [tab, switchTab] = useState<Tab>(
    previous
      ? previous.state === "deferred"
        ? "deferred"
        : "linked"
      : "pending",
  );
  const [viewLink, showLink] = useState(previous ? pairKey(previous) : "");
  const [pair, pick] = useState<Pair & { picked?: Hint }>(() => {
    const first = (p: Pair): Pair => {
      const bankOnly = { bank_id: p.bank_id, form_id: "" };
      if (!ambiguous(hintsFor(bankOnly))) return p;
      return initial === p.form_id
        ? { bank_id: "", form_id: p.form_id }
        : bankOnly;
    };
    const best = recs.find(contains);
    if (best) return first(best);
    if (availableBanks.has(initial)) return { bank_id: initial, form_id: "" };
    if (availableForms.has(initial)) return { bank_id: "", form_id: initial };
    return recs[0]
      ? first(recs[0])
      : {
          bank_id: memory[0]?.bank_id || banks[0]?.id || "",
          form_id: banks.length ? "" : forms[0]?.id || "",
        };
  });
  const [dirty, mark] = useState(false),
    [busy, wait] = useState(false);
  const active = useRef(true),
    lock = useRef(false);
  useEffect(() => {
    active.current = true;
    return () => {
      active.current = false;
    };
  }, []);
  useEffect(() => {
    setEditing(busy || dirty);
    return () => setEditing(false);
  }, [busy, dirty, setEditing]);
  const history = tab !== "pending",
    past = tab === "linked" ? linked : deferred;
  const selected = history
    ? (past.find((l) => pairKey(l) === viewLink) ?? past[0])
    : undefined;
  const b = history
    ? (selected?.original_bank ?? rows.get(selected?.bank_id || ""))
    : availableBanks.get(pair.bank_id);
  const f = history
    ? (selected?.original_form ?? rows.get(selected?.form_id || ""))
    : availableForms.get(pair.form_id);
  const blocked = !history && links.find((p) => same(p, pair));
  const disabled = busy || !!task.closing?.closed;
  const eligibleBanks = f ? banks.filter((r) => compatible(task, r, f)) : banks;
  const eligibleForms = b ? forms.filter((r) => compatible(task, b, r)) : forms;
  const rank = recs.findIndex((p) => same(p, pair));
  const reason = recs[rank]?.reason;
  const hints = hintsFor(pair);

  function guard(fn: () => void) {
    if (busy || lock.current) return;
    const proceed = () => {
      if (!active.current) return;
      mark(false);
      fn();
    };
    if (!dirty) {
      proceed();
      return;
    }
    modal.confirm({
      title: "放弃本次核实内容？",
      content: "尚未提交的修改和勾选将被清除。",
      okText: "放弃并继续",
      cancelText: "继续核实",
      onOk: proceed,
    });
  }
  function choose(p: Pair, picked?: Hint) {
    if (!same(pair, p))
      guard(() => {
        pick({ ...p, picked });
        if (picked) mark(true);
      });
  }
  function openTab(next: Tab, target?: Pair) {
    if (next === tab) return;
    guard(() => {
      switchTab(next);
      showLink(target ? pairKey(target) : "");
    });
  }
  async function submit(payload: Action) {
    if (lock.current || disabled || !active.current) return;
    lock.current = true;
    wait(true);
    try {
      const updated = await api<Task>("monthly_action", {
        ...revision(task),
        area: "manual",
        payload,
      });
      if (!active.current) return;
      mark(false);
      setEditing(false);
      setTask(updated);
      toast.success(
        payload.action === "defer"
          ? "已暂缓，可在已暂缓列表恢复"
          : payload.action === "link"
            ? payload.remember
              ? "已匹配并记住账户，系统将重新对账"
              : "已匹配，系统将重新对账"
            : payload.action === "remember"
              ? "已保存到本项目的匹配记忆"
              : tab === "deferred"
                ? "已恢复处理"
                : "已解除匹配，系统将重新对账",
      );
      close();
    } catch (e) {
      if (active.current) toast.error(message(e));
    } finally {
      lock.current = false;
      if (active.current) wait(false);
    }
  }
  function undo(l: Link) {
    const action = () =>
      submit({ action: "undo", bank_id: l.bank_id, form_id: l.form_id });
    if (l.state === "deferred") return action();
    modal.confirm({
      title: "解除这组原件的匹配？",
      content:
        "系统将按原账号重新对账，保留匹配后更正的余额。" +
        (remembered.has(pairKey(l))
          ? "本次匹配的记忆依据将一并撤回，仍有其他月份依据的规则会保留。"
          : "请对照原件核实结果。"),
      okText: "确认解除",
      cancelText: "取消",
      onOk: action,
    });
  }
  const tabs: [Tab, string][] = [
    ["pending", "待匹配"],
    ["linked", "已匹配 " + linked.length],
    ["deferred", "已暂缓 " + deferred.length],
  ];
  return (
    <section className="manualMatch" aria-label="手工匹配">
      <div className="mmHead mmLine">
        <Button
          aria-label="返回账户核对"
          type="text"
          icon={<ArrowLeft size={18} />}
          disabled={busy}
          onClick={() => guard(close)}
        />
        <h1>手工匹配</h1>
        <small>{task.month}</small>
        {task.closing?.closed && <span className="warn">已月结，仅可查看</span>}
        <span className="grow" />
        <div className="mmTabs">
          {tabs.map(([t, label]) => (
            <button
              key={t}
              aria-pressed={tab === t}
              disabled={busy}
              onClick={() => openTab(t)}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
      <div className="mmBoard">
        <div className="mmCompare">
          <div className="mmGuide mmLine">
            <ArrowRightLeft size={15} />
            {history ? (
              <span>{selected ? "匹配前的原件信息" : "原件对照"}</span>
            ) : (
              <>
                {recs.length > 0 && (
                  <b>
                    推荐{" "}
                    {rank < 0
                      ? recs.length + " 组"
                      : rank + 1 + " / " + recs.length}
                  </b>
                )}
                <span title={reason}>
                  {reason || "仅匹配同公司、同币种的原件，缺失的币种可补填。"}
                </span>
                <div className="grow" />
                {b && f && (
                  <Button
                    size="small"
                    type="text"
                    disabled={busy}
                    onClick={() => choose({ bank_id: "", form_id: "" })}
                  >
                    清空选择
                  </Button>
                )}
                {recs.length > 0 && (
                  <>
                    <Button
                      type="text"
                      aria-label="上一组推荐"
                      size="small"
                      disabled={busy || rank <= 0}
                      icon={<ChevronLeft size={15} />}
                      onClick={() => choose(recs[rank - 1])}
                    />
                    <Button
                      type="text"
                      aria-label={rank < 0 ? "查看推荐" : "下一组推荐"}
                      size="small"
                      disabled={busy || rank >= recs.length - 1}
                      icon={<ChevronRight size={15} />}
                      onClick={() => choose(recs[rank + 1])}
                    />
                  </>
                )}
              </>
            )}
          </div>
          <Choice
            task={task}
            kind="bank"
            current={b}
            rows={eligibleBanks}
            onPick={(id) => choose({ bank_id: id, form_id: pair.form_id })}
            disabled={busy}
            history={history}
          />
          <Choice
            task={task}
            kind="form"
            current={f}
            rows={eligibleForms}
            onPick={(id) => choose({ form_id: id, bank_id: pair.bank_id })}
            disabled={busy}
            history={history}
          />
        </div>
        {history ? (
          <div className="mmInspector">
            <div className="mmHistory">
              {past.map((l) => {
                const r = l.original_bank ?? rows.get(l.bank_id);
                const who = r ? getCompany(task, r) : "";
                return (
                  <button
                    key={pairKey(l)}
                    aria-current={selected === l}
                    onClick={() => showLink(pairKey(l))}
                    disabled={busy}
                  >
                    <strong>
                      {who} · {l.currency || r?.currency}
                    </strong>
                    <span>
                      {l.account || r?.account || "账号待核实"}　
                      {l.bank || r?.bank}
                    </span>
                    <small>
                      {l.state === "stale"
                        ? "原件已变化 · 需解除"
                        : l.state === "deferred"
                          ? "已暂缓"
                          : "已匹配"}
                      　{l.at?.slice(0, 16)}
                    </small>
                  </button>
                );
              })}
              {!past.length && (
                <div className="mmEmpty">
                  {tab === "linked" ? "暂无匹配记录" : "暂无暂缓记录"}
                </div>
              )}
            </div>
            {selected && (
              <div className="mmSubmit">
                {selected.state === "stale" && (
                  <div className="mmWarning">
                    匹配已失效，请解除后重新核实。
                  </div>
                )}
                {selected.date && <small>核实截止日　{selected.date}</small>}
                {selected.note && <p>{selected.note}</p>}
                {selected.state === "linked" &&
                  (remembered.has(pairKey(selected)) ? (
                    <div className="mmSaved">
                      <BookmarkCheck size={16} /> <strong>已记住</strong>
                      <small>在「管理 → 匹配记忆」查看状态</small>
                    </div>
                  ) : task.closing?.closed ? (
                    <small>可到「管理 → 匹配记忆」转存已月结的匹配。</small>
                  ) : (
                    <Button
                      disabled={disabled}
                      type="primary"
                      icon={<BookmarkCheck size={15} />}
                      onClick={() =>
                        submit({
                          action: "remember",
                          bank_id: selected.bank_id,
                          form_id: selected.form_id,
                        })
                      }
                    >
                      保存为记忆
                    </Button>
                  ))}
                <Button
                  disabled={disabled}
                  icon={<Undo2 size={15} />}
                  onClick={() => undo(selected)}
                >
                  {tab === "deferred" ? "恢复处理" : "解除匹配"}
                </Button>
              </div>
            )}
          </div>
        ) : blocked ? (
          <div className="mmInspector mmEmpty">
            {blocked.state === "deferred" ? "该组合已暂缓" : "请先解除原匹配"}
            <Button
              onClick={() =>
                openTab(
                  blocked.state === "deferred" ? "deferred" : "linked",
                  blocked,
                )
              }
            >
              查看记录
            </Button>
          </div>
        ) : b && f ? (
          <Verify
            key={pairKey(pair)}
            task={task}
            b={b}
            f={f}
            hints={hints}
            picked={pair.picked}
            disabled={disabled}
            dirty={() => mark(true)}
            save={submit}
            defer={() => {
              const pause = () =>
                submit({ action: "defer", bank_id: b.id, form_id: f.id });
              if (dirty) guard(pause);
              else void pause();
            }}
          />
        ) : (
          <div className="mmInspector mmEmpty mmSingle">
            <Link2 size={24} />
            <h2>核实账户与账期</h2>
            {b && (
              <MemoryHints
                hints={hints}
                b={b}
                availableForms={availableForms}
                disabled={disabled}
                onUse={(h) => {
                  const form = availableForms.get(h.form_id);
                  if (form && canUse(h, b, form))
                    choose({ bank_id: h.bank_id, form_id: h.form_id }, h);
                }}
              />
            )}
            <p>
              {b && !forms.length && hints.length
                ? "收到本月余额调节表后，再对照原件确认账号和截止日。"
                : !banks.length || !forms.length
                  ? "当前缺少可配对的单边原件。"
                  : !eligibleBanks.length || !eligibleForms.length
                    ? "没有同公司、同币种的另一侧原件。币种有误时请先在原件复核中更正。"
                    : "选定左右两份原件后，核实账号、银行及截止日期。"}
            </p>
            {(b || f) && (
              <Button onClick={() => choose({ bank_id: "", form_id: "" })}>
                清空选择
              </Button>
            )}
          </div>
        )}
      </div>
    </section>
  );
}
