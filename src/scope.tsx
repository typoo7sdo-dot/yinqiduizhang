import { useEffect, useState } from "react";
import { App, Button, Modal } from "antd";
import {
  ArrowLeft,
  ListChecks,
  FileSpreadsheet,
  Plus,
  Pencil,
  Search,
  Trash2,
  Check,
} from "lucide-react";
import { Task, api, revision, message } from "./data";
import { AccountDraft } from "./account-draft";
import "./scope.css";

export type Account = {
  id: string;
  company: string;
  bank: string;
  account: string;
  currency: string;
  opened: string;
  closed: string;
  source: string;
  waiver: string;
  waived_at: string;
};
const blank: Account = {
  id: "",
  company: "",
  bank: "",
  account: "",
  currency: "",
  opened: "",
  closed: "",
  source: "",
  waiver: "",
  waived_at: "",
};
export type ScopeData = {
  confirmed: boolean;
  confirmed_at: string;
  from_month: string;
  accounts: Account[];
};
type Position = {
  id: string;
  active: boolean;
  cutoff: string;
  bank: string;
  form: string;
  journal: string;
  status: string;
};
export type Suggestion = {
  account: Account;
  statements: number;
  forms: number;
  record: string;
  warning: string;
  deferred: boolean;
};
export type ScopeSummary = {
  suggestions: Suggestion[];
  draft_missing: number;
  confirmed: boolean;
  total: number;
  covered: number;
  matched: number;
  outside: number;
  missing: number;
  waived: number;
  positions: Position[];
  outside_accounts: Account[];
};
type Props = {
  task: Task;
  summary: ScopeSummary;
  reviewRecord: (id: string) => void;
  setTask: (task: Task) => void;
  back: () => void;
  setEditing: (v: boolean) => void;
};
const percent = (v: number, total: number) =>
  total ? Math.round((v * 1000) / total) / 10 + "%" : "不适用";
const fields = [
  ["company", "子公司"],
  ["bank", "银行"],
  ["account", "本地账号"],
  ["currency", "币种"],
  ["opened", "启用日期"],
  ["closed", "销户日期"],
] as const;

export function ScopePanel({
  task,
  summary,
  reviewRecord,
  setTask,
  back,
  setEditing,
}: Props) {
  const { message: toast, modal } = App.useApp();
  const [busy, wait] = useState(false);
  const [edit, setEdit] = useState<Account>();
  const [reason, reopen] = useState<string>();
  const [waive, waiving] = useState(false);
  const [query, search] = useState("");
  const [mode, filter] = useState(
    summary.suggestions.some((x) => !x.deferred) ? "draft" : "all",
  );
  const [imports, preview] = useState<Account[]>();
  const s = task.scope;
  const confirmed = !!s?.confirmed;
  const locked = confirmed || !!task.closing?.closed;
  const accounts = s?.accounts ?? [];
  const positions = new Map((summary?.positions ?? []).map((p) => [p.id, p]));
  const off = summary?.outside_accounts ?? [];
  const drafts = summary.suggestions;
  const reviewing = mode === "draft" && !!drafts.length;
  const eligible = drafts
    .filter((x) => !x.deferred && !x.warning)
    .map((x) => x.account.id);
  const initial =
    !locked &&
    !s?.from_month &&
    !accounts.some((a) => a.source === "Excel 台账" || a.source === "本月原件");
  const include = initial ? eligible : [];
  const matched = (a: Account) =>
    [a.company, a.bank, a.currency, a.account]
      .join(" ")
      .toLowerCase()
      .includes(query.trim().toLowerCase());
  const outside = mode === "outside";
  const shown = (outside ? off : accounts).filter((a) => {
    const p = positions.get(a.id);
    if (mode === "missing" && p?.status !== "两类均缺") return false;
    if (mode === "waived" && (!a.waiver || !p?.active)) return false;
    return matched(a);
  });
  const editing = busy || !!edit || reason !== undefined || !!imports;
  useEffect(() => {
    setEditing(editing);
    return () => setEditing(false);
  }, [editing, setEditing]);
  async function run(fn: () => Promise<void>) {
    if (busy) return;
    wait(true);
    try {
      await fn();
    } catch (e) {
      toast.error({ content: message(e), duration: 6 });
    } finally {
      wait(false);
    }
  }
  async function save(payload: Record<string, unknown>) {
    await run(async () => {
      const t = await api<Task>("monthly_action", {
        ...revision(task),
        area: "scope",
        payload,
      });
      setTask(t);
      preview(undefined);
      setEdit(undefined);
      reopen(undefined);
      const added = (t.scope?.accounts.length ?? 0) - accounts.length;
      if (added > 0 || payload.op === "confirm") {
        filter("all");
        search("");
      }
      toast.success(
        payload.op === "confirm"
          ? "本月范围已核定"
          : payload.op === "defer"
            ? payload.deferred
              ? "已暂缓，保留原件和对账记录"
              : "已恢复到待确认清单"
            : added > 0
              ? "新增 " + added + " 项，请核实后核定范围"
              : "清单已更新",
      );
    });
  }
  function open(a: Account) {
    setEdit({ ...a });
    waiving(!!a.waiver);
  }
  function remove(a: Account) {
    modal.confirm({
      title: "从本月清单移除这个账户？",
      content:
        a.company +
        " · " +
        a.account +
        " · " +
        a.currency +
        "。如为当月销户，请改为填写销户日期。原始单据保留。",
      okText: "移除",
      onOk: () => save({ op: "remove", id: a.id }),
    });
  }
  function adopt() {
    modal.confirm({
      title: "纳入 " + eligible.length + " 个新账户？",
      content:
        "将加入所有可确认的账户，含筛选以外的账户。待复核和已暂缓的账户保留在原列表。",
      okText: "确认纳入",
      onOk: () => save({ op: "adopt", ids: eligible }),
    });
  }
  function confirm() {
    const remaining = drafts.length - include.length;
    modal.confirm({
      title: "核定 " + task.month + " 应核账户清单？",
      content: (
        <>
          <p>
            共 {accounts.length + include.length} 项
            {include.length
              ? "，含从本月原件自动整理的 " + include.length + " 户"
              : ""}
            。核定覆盖整月，请确认已补齐零余额、无交易和当月销户账户。
          </p>
          {remaining > 0 && (
            <p className="warn">
              另有 {remaining}{" "}
              个账户未纳入，原件仍参与核对。清单外的资料需处理后才能月结。
            </p>
          )}
          {summary.draft_missing > 0 && (
            <p>
              有 {summary.draft_missing} 户两类资料均缺，核定后将列入补件清单。
            </p>
          )}
        </>
      ),
      okText: "确认核定",
      onOk: () => save({ op: "confirm", include }),
    });
  }
  function saveAccount() {
    if (locked) {
      setEdit(undefined);
      return;
    }
    if (!edit) return;
    const submit = () =>
      save({
        op: "upsert",
        account: { ...edit, waiver: waive ? edit.waiver : "" },
      });
    const before = accounts.find((a) => a.id === edit.id)?.closed || "";
    if (before === edit.closed) {
      void submit();
      return;
    }
    modal.confirm({
      title: edit.closed
        ? "确认销户日期为 " + edit.closed + "？"
        : "清除销户日期？",
      content:
        edit.company +
        " · " +
        edit.account +
        " " +
        edit.currency +
        "。" +
        (edit.closed
          ? "销户当月按销户日核对，从次月起不再纳入。历史月份的清单保持不变。"
          : "核定后，后续月份会继续沿用该账户。"),
      okText: "确认保存",
      onOk: submit,
    });
  }
  return (
    <section className="scopePage">
      <div className="heading">
        <div>
          <button className="inlineLink" disabled={busy} onClick={back}>
            <ArrowLeft size={14} />
            返回工作台
          </button>
          <h1>
            应核账户清单{" "}
            <span className={"tag " + (confirmed ? "confirmed" : "pending")}>
              {confirmed ? "已核定" : "范围未核定"}
            </span>
          </h1>
          <p>
            {confirmed
              ? "核定于 " +
                s?.confirmed_at?.slice(0, 16) +
                " · 更正范围须说明原因"
              : s?.from_month
                ? "已沿用 " +
                  s.from_month +
                  " 清单，请核实新增、销户和币种变化。"
                : "按子公司、银行、完整账号和币种核对，未核定时可先处理已收到的资料。"}
          </p>
        </div>
        {!task.closing?.closed &&
          (confirmed ? (
            <Button disabled={busy} onClick={() => reopen("")}>
              更正范围
            </Button>
          ) : (
            <Button
              type="primary"
              icon={<Check size={16} />}
              disabled={(!accounts.length && !include.length) || busy}
              onClick={confirm}
            >
              核定本月范围
            </Button>
          ))}
      </div>
      {confirmed && summary && (
        <div className="scopeTally">
          <span>
            本月应核 <b>{summary.total}</b> 户
          </span>
          <span>
            银行原件覆盖 <b>{percent(summary.covered, summary.total)}</b> (
            {summary.covered}/{summary.total})
          </span>
          <span>
            余额相符 <b>{percent(summary.matched, summary.total)}</b> (
            {summary.matched}/{summary.total})
          </span>
          <span>
            本月豁免 <b>{summary.waived}</b> 户
          </span>
        </div>
      )}
      <div className="panel">
        {(drafts.length > 0 || accounts.length > 0 || off.length > 0) && (
          <div className="draftTabs">
            {drafts.length > 0 && (
              <button
                disabled={busy}
                aria-pressed={reviewing}
                onClick={() => filter("draft")}
              >
                <ListChecks size={17} />
                {initial ? "自动整理" : "新发现"} <b>{drafts.length}</b>
              </button>
            )}
            <button
              disabled={busy}
              aria-pressed={!reviewing && mode === "all"}
              onClick={() => filter("all")}
            >
              本月清单 <b>{accounts.length}</b>
            </button>
            {summary.draft_missing > 0 && (
              <button
                disabled={busy}
                aria-pressed={mode === "missing"}
                onClick={() => filter("missing")}
              >
                两类均缺 <b>{summary.draft_missing}</b>
              </button>
            )}
            {confirmed && summary.waived > 0 && (
              <button
                disabled={busy}
                aria-pressed={mode === "waived"}
                onClick={() => filter("waived")}
              >
                本月豁免 <b>{summary.waived}</b>
              </button>
            )}
            {off.length > 0 && (
              <button
                disabled={busy}
                aria-pressed={outside}
                onClick={() => filter("outside")}
              >
                {confirmed ? "清单外资料" : "未关联资料"} <b>{off.length}</b>
              </button>
            )}
          </div>
        )}
        <div className="bar">
          <label className="search">
            <Search size={15} />
            <input
              type="search"
              value={query}
              aria-label="查找应核账户"
              placeholder="公司、银行、账号、币种"
              onChange={(e) => search(e.target.value)}
            />
          </label>
          <span className="grow" />
          {!locked && (
            <>
              <Button
                disabled={busy}
                icon={<FileSpreadsheet size={16} />}
                onClick={() =>
                  run(async () => {
                    const rows = await api<Account[] | null>(
                      "import_scope",
                      revision(task),
                    );
                    if (rows) preview(rows);
                  })
                }
              >
                导入台账
              </Button>
              <Button
                disabled={busy}
                icon={<Plus size={16} />}
                onClick={() => open(blank)}
              >
                添加账户
              </Button>
            </>
          )}
        </div>
        {reviewing ? (
          <AccountDraft
            rows={drafts.filter((x) => matched(x.account))}
            eligible={eligible}
            initial={initial}
            locked={locked}
            busy={busy}
            open={reviewRecord}
            edit={open}
            save={save}
            adopt={adopt}
          />
        ) : shown.length ? (
          <div className="scroll">
            <table className="records">
              <thead>
                <tr>
                  <th>子公司 / 银行</th>
                  <th>本地账号 / 币种</th>
                  {outside ? (
                    <th>资料日期</th>
                  ) : (
                    <>
                      <th>截止日 / 来源</th>
                      <th>银行原件</th>
                      <th>调节表</th>
                      <th>企业余额来源</th>
                      <th>状态</th>
                    </>
                  )}
                  <th>操作</th>
                </tr>
              </thead>
              <tbody>
                {shown.map((a, i) => {
                  const p = positions.get(a.id);
                  return (
                    <tr key={a.id || i}>
                      <td>
                        {a.company || "待核实"}
                        <small>{a.bank || "银行待核实"}</small>
                      </td>
                      <td>
                        <b>{a.account || "账号待核实"}</b>
                        <small>{a.currency || "币种待核实"}</small>
                      </td>
                      {outside ? (
                        <td>{a.source || "待核实"}</td>
                      ) : (
                        <>
                          <td>
                            {p?.cutoff || "—"}
                            <small>{a.source}</small>
                          </td>
                          <td>{p?.active ? p.bank : "—"}</td>
                          <td>{p?.active ? p.form : "—"}</td>
                          <td>{p?.journal || "—"}</td>
                          <td>
                            <span
                              className={
                                "tag " +
                                (p?.status === "两类均缺" ||
                                p?.status === "待人工确认"
                                  ? "pending"
                                  : p?.status === "调节不符"
                                    ? "conflict"
                                    : p?.status === "余额一致" ||
                                        p?.status === "调节后相符"
                                      ? "auto"
                                      : "excluded")
                              }
                            >
                              {p?.status || "待核实"}
                            </span>
                            {a.waiver && (
                              <small className="scopeReason">
                                {a.waived_at} · {a.waiver}
                              </small>
                            )}
                          </td>
                        </>
                      )}
                      <td>
                        {outside ? (
                          locked ? (
                            "请先更正范围"
                          ) : (
                            <button
                              className="inlineLink"
                              disabled={busy}
                              onClick={() => open({ ...a, id: "" })}
                            >
                              加入清单
                            </button>
                          )
                        ) : (
                          <>
                            <button
                              className="inlineLink"
                              disabled={busy}
                              onClick={() => open(a)}
                            >
                              {!locked && <Pencil size={13} />}
                              {locked ? "查看" : "编辑"}
                            </button>
                            {!locked && (
                              <button
                                aria-label={"移除 " + a.account}
                                title="移除"
                                className="scopeRemove"
                                disabled={busy}
                                onClick={() => remove(a)}
                              >
                                <Trash2 size={14} />
                              </button>
                            )}
                          </>
                        )}
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        ) : (
          <div className="scopeEmpty">
            <ListChecks size={32} />
            <h2>
              {outside
                ? "暂无未关联资料"
                : query || mode !== "all"
                  ? "没有符合条件的账户"
                  : "建立本月账户清单"}
            </h2>
            {!accounts.length && !outside && (
              <p>
                {drafts.length
                  ? "请先查看自动整理的账户，也可以手工添加漏户。"
                  : "识别完成后会自动整理账户。也可手工添加，或导入已有的 Excel 台账。"}
              </p>
            )}
          </div>
        )}
      </div>
      <p className="scopeHelp">
        {locked
          ? "当月开户、销户仍纳入本期。临时豁免仅限本月，不计入应核总数或余额相符数。"
          : "首次建账请补齐未提交资料的账户。暂缓只影响本月清单，原件仍参与对账。Excel 台账可选。"}
      </p>
      <Modal
        title={
          locked
            ? "账户详情"
            : edit?.id
              ? "编辑账户"
              : edit?.source === "本月原件"
                ? "补充日期并加入清单"
                : "添加账户"
        }
        open={!!edit}
        okText={locked ? "关闭" : "保存账户"}
        cancelButtonProps={{ style: locked ? { display: "none" } : {} }}
        confirmLoading={busy}
        onCancel={() => !busy && setEdit(undefined)}
        onOk={saveAccount}
        okButtonProps={{ disabled: !locked && waive && !edit?.waiver.trim() }}
        width={560}
      >
        {edit && (
          <fieldset className="scopeEditor" disabled={locked || busy}>
            {fields.map(([k, name], i) => (
              <label key={k}>
                {name}
                {i >= 4 ? "（可选）" : ""}
                <input
                  type={i >= 4 ? "date" : "text"}
                  disabled={edit.source === "本月原件" && !edit.id && i < 4}
                  value={edit[k]}
                  placeholder={
                    k === "currency"
                      ? "如 USD"
                      : k === "account"
                        ? "保留前导零"
                        : ""
                  }
                  onChange={(e) =>
                    setEdit({
                      ...edit,
                      [k]:
                        k === "currency"
                          ? e.target.value.toUpperCase()
                          : e.target.value,
                    })
                  }
                />
              </label>
            ))}
            <p>
              当月销户仍需核对，截止日按销户日单列。销户账户次月起停止纳入。
            </p>
            <label className="scopeWaiver">
              <input
                type="checkbox"
                checked={waive}
                onChange={(e) => waiving(e.target.checked)}
              />
              仅本月豁免此账户币种
            </label>
            {waive && (
              <label className="scopeWide">
                豁免理由 {edit.waived_at}
                <input
                  value={edit.waiver}
                  onChange={(e) => setEdit({ ...edit, waiver: e.target.value })}
                  placeholder="说明本月特殊情况，豁免不等于已对平"
                />
              </label>
            )}
          </fieldset>
        )}
      </Modal>
      <Modal
        title="更正本月范围"
        open={reason !== undefined}
        okText="退回待核定"
        okButtonProps={{ disabled: !reason?.trim() }}
        confirmLoading={busy}
        onCancel={() => !busy && reopen(undefined)}
        onOk={() => {
          filter("all");
          save({ op: "reopen", reason });
        }}
      >
        <p>更正后需重新核定。已有原件与人工补录保留。</p>
        <input
          className="scopeText"
          aria-label="更正原因"
          placeholder="填写更正原因"
          value={reason ?? ""}
          onChange={(e) => reopen(e.target.value)}
        />
      </Modal>
      <Modal
        title={"导入账户台账 · " + (imports?.length ?? 0) + " 项"}
        open={!!imports}
        okText="追加到清单"
        confirmLoading={busy}
        onCancel={() => !busy && preview(undefined)}
        onOk={() => save({ op: "import", accounts: imports })}
        width={720}
      >
        <p>
          台账列为子公司、银行、本地账号、币种，可另列启用日期和销户日期。账号须为文本。相同账户会跳过，日期有差异时整批停止。
        </p>
        <div className="scopePreview">
          <table>
            <thead>
              <tr>
                {fields.map(([k, label]) => (
                  <th key={k}>{label}</th>
                ))}
              </tr>
            </thead>
            <tbody>
              {imports?.map((a) => (
                <tr key={a.id}>
                  {fields.map(([k]) => (
                    <td key={k}>{a[k] || "—"}</td>
                  ))}
                </tr>
              ))}
            </tbody>
          </table>
        </div>
      </Modal>
    </section>
  );
}
