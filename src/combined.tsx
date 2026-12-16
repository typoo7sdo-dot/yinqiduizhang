import { useEffect, useRef, useState } from "react";
import { App, Button, Checkbox, Input } from "antd";
import { ArrowLeft, FileSearch, Undo2 } from "lucide-react";
import {
  api,
  compareAmounts,
  file,
  message,
  money,
  revision,
  sourceStatus,
  type Row,
  type Task,
} from "./data";
import { Source } from "./review/source";
import { companyKey } from "./workspace";
import "./combined.css";

type Member = {
  id: string;
  account: string;
  bank: string;
  company: string;
  currency: string;
  date: string;
  amount: string;
  opening: boolean;
  report_date?: string;
};
type Group = {
  form_id: string;
  bank_ids: string[];
  note: string;
  confirmed: boolean;
  warning: string;
};
export type CombinedData = {
  banks: Member[];
  forms: Member[];
  groups: Group[];
};
type Props = {
  task: Task;
  data: CombinedData;
  initial: string;
  close: () => void;
  setEditing: (v: boolean) => void;
  saved: (task: Task, form: string) => void;
};
type Tab = "suggested" | "manual" | "confirmed";

function eligible(bank: Member, form: Member) {
  return (
    companyKey(bank.company) === companyKey(form.company) &&
    bank.bank === form.bank &&
    bank.currency === form.currency &&
    bank.date === form.date
  );
}

export function Combined(props: Props) {
  const { modal } = App.useApp();
  const { task, data, initial, close, setEditing } = props;
  const linked = data.groups.filter((g) => g.confirmed);
  const proposed = data.groups.filter((g) => !g.confirmed);
  const match = data.groups.find(
    (g) => g.form_id === initial || g.bank_ids.includes(initial),
  );
  const first: Tab = match?.confirmed
    ? "confirmed"
    : match
      ? "suggested"
      : initial
        ? "manual"
        : proposed.length
          ? "suggested"
          : linked.length
            ? "confirmed"
            : "manual";
  const [tab, switchTab] = useState<Tab>(first);
  const [formId, choose] = useState(match?.form_id ?? initial);
  const [busy, wait] = useState(false);
  const [dirty, mark] = useState(false);
  const tabs: [Tab, string][] = [
    ["suggested", "备注建议 · " + proposed.length],
    ["manual", "手工合并"],
    ["confirmed", "已合并 · " + linked.length],
  ];
  const groups =
    tab === "suggested" ? proposed : tab === "confirmed" ? linked : [];
  const used = new Set(linked.flatMap((g) => [g.form_id, ...g.bank_ids]));
  // New conflicts can disqualify a previously linked source. Keep that
  // original visible for undo, never as an option for a new group.
  function linkedMember(id: string): Member | undefined {
    if (tab !== "confirmed") return;
    const r = task.rows.find((x) => x.id === id);
    if (!r) return;
    const doc = task.docs[r.source];
    return {
      id,
      bank: r.bank,
      company: doc.company,
      account: r.account,
      date: r.date,
      currency: r.currency,
      opening: false,
      amount: r.amounts[doc.kind === "bank" ? 0 : 1] ?? "",
    };
  }
  const forms =
    tab === "manual"
      ? data.forms.filter((f) => !used.has(f.id))
      : groups
          .map(
            (g) =>
              data.forms.find((f) => f.id === g.form_id) ??
              linkedMember(g.form_id),
          )
          .filter((f): f is Member => !!f);
  const form = forms.find((f) => f.id === formId) ?? forms[0];
  const group = groups.find((g) => g.form_id === form?.id);
  const banks = group
    ? group.bank_ids
        .map((id) => data.banks.find((b) => b.id === id) ?? linkedMember(id))
        .filter((b): b is Member => !!b)
    : form
      ? data.banks.filter(
          (b) =>
            !used.has(b.id) &&
            eligible(b, form) &&
            !data.forms.some(
              (f) =>
                f.id !== form.id &&
                eligible(b, f) &&
                companyKey(b.account) === companyKey(f.account),
            ),
        )
      : [];

  useEffect(() => {
    setEditing(busy || dirty);
    return () => setEditing(false);
  }, [setEditing, busy, dirty]);

  function leave(action: () => void) {
    if (busy) return;
    if (!dirty) return action();
    modal.confirm({
      title: "放弃本次合并核实？",
      content: "未提交的勾选和核实依据将被清除。",
      okText: "放弃并继续",
      cancelText: "返回核实",
      onOk: () => {
        mark(false);
        action();
      },
    });
  }
  return (
    <section className="combineView" aria-label="合并对账">
      <div className="cbHead">
        <Button
          type="text"
          icon={<ArrowLeft size={16} />}
          disabled={busy}
          onClick={() => leave(close)}
        >
          返回核对
        </Button>
        <h1>合并对账</h1>
        <small>{task.month} · 仅对本月生效</small>
        <div className="grow" />
        <div className="cbTabs">
          {tabs.map(([value, label]) => (
            <button
              key={value}
              aria-pressed={tab === value}
              disabled={busy}
              onClick={() => {
                if (value !== tab)
                  leave(() => {
                    switchTab(value);
                    choose(form?.id ?? "");
                  });
              }}
            >
              {label}
            </button>
          ))}
        </div>
      </div>
      {form ? (
        <CombineGroup
          key={tab + "-" + form.id + "-" + task.updated}
          {...props}
          banks={banks}
          form={form}
          group={group}
          busy={busy}
          wait={wait}
          mark={mark}
          picker={
            <select
              value={form.id}
              aria-label="选择合并调节表"
              disabled={busy}
              onChange={(e) => {
                const next = e.target.value;
                leave(() => choose(next));
              }}
            >
              {forms.map((f) => (
                <option key={f.id} value={f.id}>
                  {[f.company, f.bank, f.account, f.currency, f.date].join(
                    " · ",
                  )}
                </option>
              ))}
            </select>
          }
        />
      ) : (
        <div className="panel cbEmpty">
          <h2>
            {tab === "confirmed"
              ? "本月尚未合并账户"
              : tab === "manual"
                ? "没有可选的余额调节表"
                : "暂无可用的备注建议"}
          </h2>
          <p>
            {tab === "manual"
              ? "请先导入并复核调节表。已合并的记录可在「已合并」查看。"
              : "同一家公司的多笔银行余额若列在同一张调节表，可手工选择合并。"}
          </p>
          {tab !== "manual" && (
            <Button onClick={() => switchTab("manual")}>手工合并</Button>
          )}
        </div>
      )}
    </section>
  );
}

function Reader({ task, row }: { task: Task; row: Row }) {
  const [page, setPage] = useState(row.page);
  return (
    <div className="review cbReader">
      <Source
        task={task}
        row={row}
        term={row.account}
        page={page}
        setPage={setPage}
      />
    </div>
  );
}

function CombineGroup({
  task,
  form,
  banks,
  group,
  mark,
  busy,
  wait,
  picker,
  saved,
}: Props & {
  banks: Member[];
  form: Member;
  group?: Group;
  mark: (value: boolean) => void;
  busy: boolean;
  wait: (value: boolean) => void;
  picker: React.ReactNode;
}) {
  const { message: toast, modal } = App.useApp();
  const lock = useRef(false);
  const linked = !!group?.confirmed;
  const closed = !!task.closing?.closed;
  const readOnly = closed || busy || linked;
  const [source, show] = useState(form.id);
  const rows = new Map(task.rows.map((r) => [r.id, r]));
  const current = rows.get(source);
  const primary = (b: Member) =>
    companyKey(b.account) === companyKey(form.account);
  const [selection, select] = useState(
    () => group?.bank_ids ?? banks.filter(primary).map((b) => b.id),
  );
  const [note, setNote] = useState(group?.note ?? "");
  const [verified, verify] = useState(false);
  const [opening, verifyOpening] = useState(false);
  const selected = banks.filter((b) => selection.includes(b.id));
  const count = selected.length;
  const hasOpening = selected.some((b) => b.opening);
  const totals = compareAmounts(
    selected.map((b) => b.amount),
    form.amount,
  );
  const different = !!totals && totals.difference !== "0";
  const invalid = [form, ...selected].some((m) => {
    const r = rows.get(m.id);
    if (!r) return true;
    const d = task.docs[r.source];
    return (
      !!r.conflict.length ||
      !d?.selected ||
      d.pending_replace ||
      !!d.error ||
      !!sourceStatus(task, r.source)
    );
  });
  const issue = closed
    ? "本月已月结，请先重开本月。"
    : linked
      ? invalid || count !== selection.length
        ? "本组原件异常或存在冲突。可先解除合并，再逐户复核。"
        : ""
      : group?.warning ||
        (invalid
          ? "所选原件有异常或待换新，请先在文件清单核实。"
          : count !== selection.length ||
              selected.some((b) => !eligible(b, form))
            ? "资料已变化，请核实公司、银行、币种和截止日。"
            : !banks.some(primary)
              ? "没有找到调节表主账号的有效对账单，请先核实原件。"
              : !selected.some(primary)
                ? "请选择调节表主账号对应的对账单。"
                : count < 2
                  ? "请至少选择两个不同的银行账户，包含调节表主账号。"
                  : new Set(selected.map((b) => companyKey(b.account))).size !==
                      count
                    ? "同一账号只能选择一份对账单。"
                    : !totals
                      ? "余额不完整，请先核实原件。"
                      : "");
  const ready =
    !readOnly &&
    !issue &&
    !!note.trim() &&
    note.length <= 1000 &&
    verified &&
    (!hasOpening || opening);
  function resetChecks() {
    mark(true);
    verify(false);
    verifyOpening(false);
  }
  async function apply() {
    if (lock.current || closed || (!linked && !ready)) return;
    lock.current = true;
    wait(true);
    try {
      const next = await api<Task>("monthly_action", {
        ...revision(task),
        area: "combined",
        payload: linked
          ? { action: "undo", form_id: form.id }
          : {
              action: "link",
              form_id: form.id,
              bank_ids: selection,
              note: note.trim(),
              verified,
              opening_verified: hasOpening && opening,
            },
      });
      mark(false);
      saved(next, form.id);
      toast.success(
        linked
          ? "已解除合并并重新核对"
          : "本月已合并 " + count + " 户，已重新核对余额",
      );
    } catch (e) {
      toast.error(message(e));
    } finally {
      lock.current = false;
      wait(false);
    }
  }
  function undo() {
    modal.confirm({
      title: "解除本月合并对账？",
      content: "所选账户将恢复独立核对。其他月份的匹配不受影响。",
      okText: "确认解除",
      cancelText: "取消",
      onOk: apply,
    });
  }
  function original(m: Member) {
    const r = rows.get(m.id);
    if (!r) return <small>原件缺失</small>;
    const d = task.docs[r.source];
    const label =
      d.sheets[r.page - 1] ||
      "第 " + r.page + (r.page === r.end_page ? "" : "–" + r.end_page) + " 页";
    return (
      <button
        className="cbSource"
        title={file(d) + " · " + label}
        aria-label={
          "查看" + m.account + (m.id === form.id ? "调节表" : "对账单")
        }
        aria-pressed={m.id === source}
        onClick={() => show(m.id)}
      >
        <FileSearch size={14} />
        {label}
      </button>
    );
  }
  return (
    <div className="cbBoard">
      {current ? (
        <Reader key={current.id} task={task} row={current} />
      ) : (
        <div className="panel cbEmpty">暂时无法显示原件</div>
      )}
      <div className="panel cbPanel">
        <div className="cbBody">
          <div className="cbLine">
            <h2>余额调节表</h2>
            {original(form)}
          </div>
          {picker}
          <div className="cbLine">
            <h2>银行对账单</h2>
            <small>
              {linked
                ? "本月已合并"
                : group
                  ? "按调节表备注列出"
                  : "仅列同公司、银行、币种与截止日的可用账户"}
            </small>
          </div>
          <div className="cbScroll">
            <table aria-label="合并账户明细">
              <thead>
                <tr>
                  <th>账号</th>
                  <th>余额（{form.currency}）</th>
                  <th>原件</th>
                </tr>
              </thead>
              <tbody>
                {banks.map((b) => {
                  const checked = selection.includes(b.id);
                  return (
                    <tr key={b.id} className={checked ? "cbSelected" : ""}>
                      <td>
                        {!group && (
                          <input
                            type="checkbox"
                            aria-label={"选择账号 " + b.account}
                            checked={checked}
                            disabled={readOnly}
                            onChange={(e) => {
                              select(
                                e.target.checked
                                  ? [...selection, b.id]
                                  : selection.filter((id) => id !== b.id),
                              );
                              resetChecks();
                            }}
                          />
                        )}
                        {b.account}
                        {primary(b) && <small>主账号</small>}
                        {b.opening && (
                          <small className="warn">
                            期初余额候选
                            {b.report_date ? " · " + b.report_date : ""}
                          </small>
                        )}
                      </td>
                      <td>{money(b.amount)}</td>
                      <td>{original(b)}</td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
            {!banks.length && (
              <div className="muted">请先核实同一期的银行对账单</div>
            )}
          </div>
          <div className="cbAmounts">
            <div>
              选中 {count} 户合计<strong>{money(totals?.total ?? "")}</strong>
            </div>
            <div>
              表内银行余额<strong>{money(form.amount)}</strong>
            </div>
            <div>
              合计减表内余额
              <strong className={different ? "warn" : ""}>
                {money(totals?.difference ?? "")}
              </strong>
            </div>
          </div>
          {different && !linked && (
            <p className="warn">合计与调节表不符。确认合并后仍需核查差额。</p>
          )}
          {group && !linked && (
            <div className="cbNote">
              <b>调节表备注</b>
              <p>{group.note}</p>
            </div>
          )}
          <div className="cbLine">
            <h2>合并依据</h2>
          </div>
          {linked ? (
            <p className="cbText">{note}</p>
          ) : (
            <Input.TextArea
              rows={2}
              aria-label="合并依据"
              value={note}
              maxLength={1000}
              disabled={readOnly}
              placeholder="填写这几个账号列入同一张调节表的依据"
              onChange={(e) => {
                setNote(e.target.value);
                resetChecks();
              }}
            />
          )}
          {issue && (
            <p className="warn" role="alert">
              {issue}
              {group?.warning &&
                !closed &&
                !linked &&
                " 请先核实原件，或在「手工合并」中选择账户并另填判断依据。"}
            </p>
          )}
        </div>
        <div className="cbFooter">
          {!linked && (
            <>
              {hasOpening && (
                <Checkbox
                  disabled={readOnly || !!issue}
                  checked={opening}
                  onChange={(e) => {
                    mark(true);
                    verifyOpening(e.target.checked);
                  }}
                >
                  已核实标注的期初余额可作为 {form.date} 的期末账面余额
                </Checkbox>
              )}
              <Checkbox
                disabled={readOnly || !!issue}
                checked={verified}
                onChange={(e) => {
                  mark(true);
                  verify(e.target.checked);
                }}
              >
                已核实所选账户属于同一张调节表，账期和余额口径一致
              </Checkbox>
            </>
          )}
          <div className="cbLine">
            <small>
              {linked ? "合并只在本月有效" : "各账户原始记录分别保留"}
            </small>
            {linked ? (
              <Button
                icon={<Undo2 size={15} />}
                loading={busy}
                disabled={closed}
                onClick={undo}
              >
                解除合并
              </Button>
            ) : (
              <Button
                type="primary"
                loading={busy}
                disabled={!ready}
                onClick={apply}
              >
                确认合并
              </Button>
            )}
          </div>
        </div>
      </div>
    </div>
  );
}
