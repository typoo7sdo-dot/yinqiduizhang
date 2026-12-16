import { useEffect, useState } from "react";
import { Button, Checkbox, Modal } from "antd";
import { api, file, money, sourceStatus, type Row, type Task } from "../data";
import type { Check } from "../workspace";

type Props = {
  task: Task;
  row: Row;
  checks: Check[];
  disabled: boolean;
  busy: boolean;
  compare: (form: Row) => void;
  fill: (value: Pick<Row, "currency" | "date" | "amounts" | "blanks">) => void;
  confirm: (ids: string[]) => Promise<void>;
};

// Pair identities and eligibility come from the backend. Preserve the order
// of the actual statement, even when the forms are in a different order.
function onPage(task: Task, row: Row, checks: Check[]) {
  const pairs = new Map(
    checks.filter((c) => c.intraday).map((c) => [c.banks[0], c]),
  );
  if (!pairs.has(row.id)) return [];
  const rows = new Map(task.rows.map((r) => [r.id, r]));
  return task.rows.flatMap((bank) => {
    if (bank.source !== row.source || bank.page !== row.page) return [];
    const c = pairs.get(bank.id);
    const form = c && rows.get(c.forms[0]);
    if (!c?.intraday || !form) return [];
    const blocked = [bank, form].some((r) => {
      const d = task.docs[r.source];
      return (
        !d.selected ||
        d.pending_replace ||
        d.error ||
        sourceStatus(task, r.source)
      );
    });
    return [{ bank, form, c, info: c.intraday, blocked }];
  });
}
type Pair = ReturnType<typeof onPage>[number];

function location(task: Task, form: Row) {
  return task.docs[form.source].sheets[form.page - 1] || `第 ${form.page} 页`;
}

export function Intraday({
  task,
  row,
  checks,
  busy,
  disabled,
  compare,
  fill,
  confirm,
}: Props) {
  const [open, setOpen] = useState(false);
  const pairs = onPage(task, row, checks);
  const current = pairs.find((p) => p.bank.id === row.id);
  if (!current) return null;
  const { form, c, info } = current;
  const batch = pairs.filter((p) => p.info.agrees);
  const closed = task.closing?.closed;
  const unavailable = disabled || !!closed || current.blocked;
  return (
    <section className="rvIntraday" aria-label="可用余额复核">
      <strong>已按账号配对 · {c.account}</strong>
      <div>
        银行报表 {info.report_date} · 可用余额 {money(info.available)}
      </div>
      <div>
        <button
          className="inlineLink"
          title={file(task.docs[form.source])}
          onClick={() => compare(form)}
        >
          调节表{location(task, form)} ↗
        </button>
        {" · "}
        {c.date} · {c.currency} {money(c.form_bank)}
      </div>
      <p>
        {closed
          ? "本月已月结，重开后才能复核。"
          : current.blocked
            ? "原件异常或待换新，请先在文件清单中核实。"
            : info.agrees
              ? "金额相符。请核实可用余额能否作为该日的期末账面余额。"
              : "金额不一致，请逐条核实。带入的候选金额来自银行原件。"}
      </p>
      <div className="intradayActions">
        <Button
          size="small"
          disabled={unavailable || busy}
          onClick={() =>
            fill({
              currency: c.currency,
              date: c.date,
              amounts: [info.available],
              blanks: [false],
            })
          }
        >
          带入本条候选
        </Button>
        {info.agrees && (
          <Button
            type="primary"
            size="small"
            disabled={unavailable || busy}
            onClick={() => setOpen(true)}
          >
            核实本页 {batch.length} 户
          </Button>
        )}
      </div>
      {open && info.agrees && (
        <Confirmation
          task={task}
          row={row}
          pairs={batch}
          busy={busy}
          disabled={unavailable}
          cancel={() => setOpen(false)}
          confirm={confirm}
        />
      )}
    </section>
  );
}

function Confirmation({
  task,
  row,
  pairs,
  busy,
  disabled,
  cancel,
  confirm,
}: Pick<Props, "task" | "row" | "busy" | "disabled" | "confirm"> & {
  pairs: Pair[];
  cancel: () => void;
}) {
  const [agreed, setAgreed] = useState(false);
  const [selected, setSelected] = useState(() => pairs.map((p) => p.bank.id));
  const [warning, setWarning] = useState("正在检查复核草稿…");
  const [drafts, setDrafts] = useState(new Set<string>());
  const chosen = pairs.filter((p) => selected.includes(p.bank.id));
  const first = pairs[0];
  // Include both sides of each pair, including accounts not currently open.
  useEffect(() => {
    let active = true;
    const rows = pairs.flatMap(({ bank, form }) => [bank, form]);
    Promise.all(
      rows.map((r) =>
        api<Row | null>("read_draft", { id: task.id, record: r.id }),
      ),
    )
      .then((result) => {
        if (!active) return;
        setDrafts(new Set(rows.filter((_, i) => result[i]).map((r) => r.id)));
        setWarning("");
      })
      .catch(() => {
        if (active) setWarning("无法核实复核草稿，请关闭弹窗后重试。");
      });
    return () => {
      active = false;
    };
  }, [task.id, task.updated]);
  const hasDraft = ({ bank, form }: Pair) =>
    drafts.has(bank.id) || drafts.has(form.id);
  const reason =
    warning ||
    (disabled || chosen.some((p) => p.blocked)
      ? "所选原件状态已变化，请返回核实。"
      : chosen.some(hasDraft)
        ? "所选账户存在未提交的复核草稿，请先处理草稿或取消勾选该账户。"
        : "");
  const locked = !!reason || busy;
  return (
    <Modal
      open
      title="确认本页可用余额"
      width={790}
      onCancel={cancel}
      cancelText="返回核实"
      closable={!busy}
      maskClosable={false}
      keyboard={!busy}
      confirmLoading={busy}
      cancelButtonProps={{ disabled: busy }}
      okButtonProps={{ disabled: locked || !agreed }}
      okText={`确认采用 ${chosen.length} 户`}
      onOk={() => {
        if (!locked && agreed) void confirm(chosen.map((p) => p.bank.id));
      }}
    >
      <div className="intradayConfirm">
        <strong>
          {first.c.company} · {file(task.docs[first.bank.source])} · 第{" "}
          {first.bank.page} 页
        </strong>
        <p>
          报表日期 {first.info.report_date}
          。仅列金额相符的账户。币种和截止日取自调节表，可用余额取自银行原件。
        </p>
        <div className="intradayRows">
          <table>
            <thead>
              <tr>
                <th>{pairs.length > 1 ? "选择账号" : "账号"}</th>
                <th>币种</th>
                <th>截止日</th>
                <th>可用余额</th>
                <th>表内银行余额</th>
                <th>调节表</th>
              </tr>
            </thead>
            <tbody>
              {pairs.map((pair) => {
                const { bank, form, c, info, blocked } = pair;
                const current = bank.id === row.id;
                return (
                  <tr key={bank.id}>
                    <td>
                      {pairs.length > 1 && (
                        <Checkbox
                          aria-label={`选择账号 ${c.account}`}
                          title={current ? "保留正在复核的账号" : undefined}
                          checked={selected.includes(bank.id)}
                          disabled={current || busy}
                          onChange={(e) => {
                            setAgreed(false);
                            setSelected(
                              e.target.checked
                                ? [...selected, bank.id]
                                : selected.filter((id) => id !== bank.id),
                            );
                          }}
                        />
                      )}
                      {c.account}
                      {(blocked || hasDraft(pair)) && (
                        <small className="warn">
                          {blocked ? "原件异常" : "有未提交草稿"}
                        </small>
                      )}
                    </td>
                    <td>{c.currency}</td>
                    <td>{c.date}</td>
                    <td>{money(info.available)}</td>
                    <td>{money(c.form_bank)}</td>
                    <td title={file(task.docs[form.source])}>
                      {location(task, form)}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
        {reason ? (
          <p role="alert" className="warn">
            {reason}
          </p>
        ) : (
          <Checkbox
            checked={agreed}
            disabled={busy}
            onChange={(e) => setAgreed(e.target.checked)}
          >
            我已核实，所选 {chosen.length}{" "}
            户的可用余额可作为对应截止日的日终账面余额。
          </Checkbox>
        )}
      </div>
    </Modal>
  );
}
