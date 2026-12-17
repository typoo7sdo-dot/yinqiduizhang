import { useState } from "react";
import { App, Button, Checkbox, Input, Modal, Select } from "antd";
import { AlertCircle, ArrowRight, CircleMinus, RotateCcw } from "lucide-react";
import {
  type Account,
  type EditFields,
  type Entry,
  type Snapshot,
  readAmount,
  balanceText,
  hintText,
  labelPage,
  monthLabel,
  status,
} from "./model";
import type { Desk } from "./use-desk";
import { Preview } from "./preview";
import { useRecordAction } from "./ledger";

type Props = {
  data: Snapshot;
  desk: Desk;
  row: Entry;
  append: boolean;
  close: () => void;
  next: (r: Entry) => void;
};

function searchLabel(a: Account) {
  return [
    a.closed && "已销户",
    a.account,
    a.bank,
    a.currency || "待补币种",
    a.short_name,
    a.company || "待补单位",
    a.note,
  ]
    .filter(Boolean)
    .join(" · ");
}

function AccountChoice({ account: a }: { account: Account }) {
  return (
    <span className="account-choice">
      <span className="choice-company">
        {a.closed && <span className="negative">已销户 · </span>}
        {a.company || "待补单位"}
        {a.short_name && a.short_name !== a.company && `（${a.short_name}）`}
      </span>
      <span className="choice-currency">{a.currency || "待补币种"}</span>
      <span className="choice-identity">
        <b>{a.account}</b> · {a.bank || "待补开户行"}
        {a.note && <span className="choice-note"> · {a.note}</span>}
      </span>
    </span>
  );
}

export function Review({ data, desk, row, append, close, next }: Props) {
  const { message, modal } = App.useApp();
  const initial: EditFields = {
    account: append ? "" : row.account,
    balance: append ? "" : row.balance,
    date: append ? "" : row.date,
    bank: row.bank,
    currency: row.currency,
  };
  const [draft, change] = useState(initial);
  const initialId = append ? "" : row.matched;
  const [accountId, link] = useState(initialId);
  const selected = data.accounts.find((a) => a.id === accountId);
  // A previously matched row may already contain the ledger's company name.
  // Clear that label when the user edits the identity or adds a different row.
  const company = selected
    ? selected.company
    : !append && !row.matched && draft.account === row.account
      ? row.company
      : "";
  function changeIdentity(value: EditFields) {
    change(value);
    link("");
  }
  const [page, go] = useState(row.page || 1);
  const originalRemember =
    !!row.format &&
    !!row.raw_account &&
    row.status !== "confirmed" &&
    !!row.bank &&
    !!row.currency &&
    !/销户|开户单位/.test(row.account_issue) &&
    !data.accounts.some((a) => a.id === initialId && a.closed);
  const canRemember =
    !selected?.closed && !!draft.bank.trim() && !!draft.currency.trim();
  const [remember, setRemember] = useState(originalRemember);
  const crossed = !!draft.date && draft.date.slice(0, 7) !== data.month;
  const [confirmedDate, confirmDate] = useState(
    !append && row.confirmed_month === data.month ? row.date : "",
  );
  const confirmPeriod = crossed && confirmedDate === draft.date;
  const edited =
    JSON.stringify(draft) !== JSON.stringify(initial) ||
    accountId !== initialId ||
    remember !== originalRemember;
  const excluded = row.status === "excluded";
  const busy = !!desk.busy;
  const action = useRecordAction(desk, data);
  const hasNext =
    !append &&
    status(row) === "pending" &&
    data.rows.some((r) => r.id !== row.id && status(r) === "pending");
  const issues = append
    ? []
    : Array.from(
        new Set(
          [row.conflict, row.account_issue, ...row.issues].filter(Boolean),
        ),
      );
  const known = (id: string) => data.accounts.find((a) => a.id === id);
  function select(a?: Account) {
    if (a) {
      link(a.id);
      if (a.closed) setRemember(false);
      change({
        ...draft,
        account: a.account,
        bank: a.bank || draft.bank,
        currency: a.currency || draft.currency,
      });
    }
  }
  async function abandon() {
    if (busy) return;
    if (
      edited &&
      !(await modal.confirm({
        title: "放弃本次修改？",
        content: "所填内容尚未保存。",
        okText: "放弃修改",
        cancelText: "继续编辑",
      }))
    )
      return;
    close();
  }
  async function save(advance: boolean) {
    if (excluded || busy || (crossed && !confirmPeriod)) return;
    if (!data.allow_missing_bank && !draft.bank.trim()) {
      void message.warning("请补全开户行后保存。");
      return;
    }
    const balance = readAmount(draft.balance);
    if (!draft.account.trim() || !balance || !draft.date) {
      void message.warning(
        "请填写完整账号、有效余额和对账单日期。负数请保留负号。",
      );
      return;
    }
    const fields = {
      ...draft,
      account_id: accountId,
      balance,
      account: draft.account.trim(),
      bank: draft.bank.trim(),
      confirm_period: confirmPeriod,
      currency: draft.currency.trim().toUpperCase(),
    };
    const result = await desk.apply(
      append
        ? { action: "append", id: row.id, page, ...fields }
        : {
            action: "review",
            id: row.id,
            remember: canRemember && remember,
            ...fields,
          },
    );
    if (!result) return;
    const i = result.rows.findIndex((r) => r.id === row.id);
    const updated = append ? result.rows.at(-1) : result.rows[i];
    const toReview = [
      ...result.rows.slice(i + 1),
      ...result.rows.slice(0, i),
    ].find((r) => status(r) === "pending");
    if (updated?.conflict) void message.warning("已保存。" + updated.conflict);
    else
      void message.success(
        append
          ? "已补录一条记录"
          : canRemember && remember
            ? "已确认并记住格式"
            : "已确认",
      );
    if (advance && toReview) next(toReview);
    else close();
  }
  return (
    <Modal
      open
      width="min(1460px, 96vw)"
      centered
      className="review-dialog"
      closable={!busy}
      keyboard={!busy}
      onCancel={abandon}
      maskClosable={false}
      footer={null}
      title={
        <div className="line">
          <span>
            {append ? "补录同份原件" : excluded ? "已排除记录" : "核对原件"}
          </span>
          <span className="small muted">
            {append
              ? labelPage({ ...row, page, end_page: page })
              : labelPage(row)}
          </span>
        </div>
      }
    >
      <div className="review-grid">
        {desk.scope && (
          <Preview {...desk.scope} row={row} page={page} go={go} />
        )}
        <form
          className="review-form"
          onSubmit={(e) => {
            e.preventDefault();
            void save(false);
          }}
        >
          <div className="review-body">
            <div className="split">
              <b>{append ? "新增一条记录" : "提取结果"}</b>
              <span className="truncate muted small" title={row.format_name}>
                {row.format_name}
              </span>
            </div>
            {append && (
              <div className="attention">
                补录记录与左侧当前页关联，不会改变原记录。
              </div>
            )}
            {!!issues.length && (
              <div className="attention line">
                <AlertCircle size={16} />
                <div className="break">
                  {issues.map((issue, i) => (
                    <div key={i}>{issue}</div>
                  ))}
                </div>
              </div>
            )}
            <div className="field-pair">
              <div>
                <label htmlFor="row-bank">
                  开户行 {data.allow_missing_bank && <span>选填</span>}
                </label>
                <Input
                  id="row-bank"
                  aria-label="开户行"
                  placeholder="填写银行名称"
                  value={draft.bank}
                  required={!data.allow_missing_bank}
                  disabled={excluded}
                  onChange={(e) =>
                    changeIdentity({ ...draft, bank: e.target.value })
                  }
                />
              </div>
              <div>
                <label htmlFor="row-currency">
                  币种 <span>选填</span>
                </label>
                <Input
                  id="row-currency"
                  pattern="[A-Za-z]{3}"
                  placeholder="如 USD"
                  value={draft.currency}
                  maxLength={3}
                  disabled={excluded}
                  onChange={(e) =>
                    changeIdentity({
                      ...draft,
                      currency: e.target.value.toUpperCase(),
                    })
                  }
                />
              </div>
            </div>
            {!append &&
              !excluded &&
              row.raw_bank &&
              row.raw_bank !== draft.bank && (
                <button
                  type="button"
                  className="raw-account break"
                  onClick={() =>
                    changeIdentity({ ...draft, bank: row.raw_bank })
                  }
                >
                  使用原件开户行 {row.raw_bank}
                </button>
              )}
            <label htmlFor="row-account">账号</label>
            <div className="pick-account">
              <Input
                id="row-account"
                placeholder="输入完整银行账号"
                value={draft.account}
                disabled={excluded}
                autoComplete="off"
                required
                onChange={(e) =>
                  changeIdentity({ ...draft, account: e.target.value })
                }
              />
              {!!data.accounts.length && !excluded && (
                <Select
                  className="pick-known"
                  aria-label="从账户台账选择"
                  showSearch
                  optionFilterProp="label"
                  value={null}
                  placeholder="选台账账户"
                  popupMatchSelectWidth={412}
                  placement="bottomRight"
                  options={data.accounts.map((a) => ({
                    value: a.id,
                    label: searchLabel(a),
                    account: a,
                  }))}
                  optionRender={({ data }) => (
                    <AccountChoice account={data.account} />
                  )}
                  onChange={(id: string) => select(known(id))}
                />
              )}
            </div>
            <div className="review-identity" aria-live="polite">
              <div>
                <span>开户单位{selected && " · 关联台账"}</span>
                <strong>
                  {company || "待补单位"}
                  {selected?.short_name &&
                    selected.short_name !== company &&
                    `（${selected.short_name}）`}
                </strong>
              </div>
              <div>
                <span>币种</span>
                <strong>
                  {selected
                    ? selected.currency || "待补币种"
                    : draft.currency || "待补币种"}
                </strong>
              </div>
            </div>
            {selected?.closed && (
              <small className="negative">
                已销户，请核实是否为历史对账单。
              </small>
            )}
            {!append && !excluded && (
              <>
                {row.raw_account && row.raw_account !== draft.account && (
                  <button
                    type="button"
                    className="raw-account break"
                    onClick={() =>
                      changeIdentity({ ...draft, account: row.raw_account })
                    }
                  >
                    使用原件账号 {row.raw_account}
                  </button>
                )}
                {hintText(row.hint) && <small>{hintText(row.hint)}</small>}
                {!!row.suggested.length && (
                  <div className="candidate-line suggested-accounts">
                    <span>建议账号</span>
                    {row.suggested.map((id) => {
                      const a = known(id);
                      return (
                        a && (
                          <button
                            key={id}
                            type="button"
                            onClick={() => select(a)}
                          >
                            <AccountChoice account={a} />
                          </button>
                        )
                      );
                    })}
                  </div>
                )}
              </>
            )}
            <div className="values">
              <div>
                <label htmlFor="row-balance">余额</label>
                <Input
                  id="row-balance"
                  placeholder="保留负号和小数"
                  autoComplete="off"
                  required
                  value={draft.balance}
                  disabled={excluded}
                  onChange={(e) =>
                    change({ ...draft, balance: e.target.value })
                  }
                />
              </div>
              <div>
                <label htmlFor="row-date">日期</label>
                <Input
                  id="row-date"
                  type="date"
                  min="1900-01-01"
                  max="9999-12-31"
                  value={draft.date}
                  required
                  disabled={excluded}
                  onChange={(e) => {
                    confirmDate("");
                    change({ ...draft, date: e.target.value });
                  }}
                />
              </div>
            </div>
            {!append && !excluded && !!row.candidates.length && (
              <div className="candidate-line">
                <span>候选余额</span>
                {row.candidates.map((v, i) => (
                  <button
                    key={i}
                    type="button"
                    onClick={() => change({ ...draft, balance: v })}
                  >
                    {balanceText(v)}
                  </button>
                ))}
              </div>
            )}
            {crossed && !excluded && (
              <div className="attention">
                <div>
                  日期不在{monthLabel(data.month)}
                  。请核对日期，或在列表的更多操作中将整份原件转到其他月份。
                </div>
                <Checkbox
                  checked={confirmPeriod}
                  onChange={(e) =>
                    confirmDate(e.target.checked ? draft.date : "")
                  }
                >
                  确认按原日期跨期归入{monthLabel(data.month)}
                </Checkbox>
              </div>
            )}
            {!append && !excluded && row.format && (
              <div className="remember">
                <Checkbox
                  checked={canRemember && remember}
                  disabled={!canRemember}
                  onChange={(e) => setRemember(e.target.checked)}
                >
                  记住此开户行、账号和对账单格式
                </Checkbox>
                <small>
                  {!canRemember
                    ? selected?.closed
                      ? "已销户账户仅关联本条记录。"
                      : "补齐开户行和币种后可记住格式。"
                    : row.raw_account
                      ? "本项目内跨月匹配，每次重新读取余额和日期。"
                      : "未读到完整账号。下次若无法唯一匹配，只给出候选，余额仍须核实。"}
                </small>
              </div>
            )}
            {!append && row.evidence.length > 0 && (
              <details className="evidence">
                <summary>识别原文</summary>
                {row.evidence.map((line, i) => (
                  <div className="break" key={i}>
                    {line}
                  </div>
                ))}
              </details>
            )}
          </div>
          <div className="split review-footer">
            {append ? (
              <Button type="text" disabled={busy} onClick={abandon}>
                取消
              </Button>
            ) : (
              <Button
                type="text"
                icon={
                  excluded ? <RotateCcw size={15} /> : <CircleMinus size={15} />
                }
                disabled={busy}
                onClick={async () => {
                  if (await action(excluded ? "restore" : "exclude", row))
                    close();
                }}
              >
                {excluded ? "恢复记录" : "排除此条"}
              </Button>
            )}
            {excluded ? (
              <Button onClick={close} type="primary">
                关闭
              </Button>
            ) : (
              <div className="actions">
                <Button
                  htmlType="submit"
                  type={hasNext ? "default" : "primary"}
                  disabled={busy || (crossed && !confirmPeriod)}
                >
                  {append ? "确认补录" : "保存确认"}
                </Button>
                {hasNext && (
                  <Button
                    type="primary"
                    loading={busy}
                    disabled={crossed && !confirmPeriod}
                    onClick={() => save(true)}
                  >
                    确认并下一条
                    <ArrowRight size={14} />
                  </Button>
                )}
              </div>
            )}
          </div>
        </form>
      </div>
    </Modal>
  );
}
