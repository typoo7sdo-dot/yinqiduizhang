import { useRef, useState } from "react";
import { App, Button, Checkbox, Input, Modal, Select } from "antd";
import {
  AlertCircle,
  ArrowRight,
  CircleMinus,
  RotateCcw,
  ScanText,
} from "lucide-react";
import {
  type Account,
  type EditFields,
  type FieldLabels,
  type Entry,
  type Snapshot,
  readAmount,
  balanceText,
  hintText,
  labelNames,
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
    ...(a.aliases || []),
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
  const [labels, setLabels] = useState<FieldLabels>({});
  const [learn, setLearn] = useState(false);
  const [target, selectTarget] = useState<keyof EditFields>("balance");
  const [applySimilar, setApplySimilar] = useState(false);
  const layoutEditor = useRef<HTMLDivElement>(null);
  const selectedLabels = Object.fromEntries(
    Object.entries(labels)
      .map(([field, value]) => [field, value.trim()])
      .filter(([, value]) => value),
  ) as FieldLabels;
  const labelCount = Object.keys(selectedLabels).length;
  const mappingActive =
    canRemember && remember && learn && row.learnable !== false;
  const history = row.status === "history";
  const crossed = !!draft.date && draft.date.slice(0, 7) !== data.month;
  const [y, m, d] = draft.date.split("-").map(Number);
  const earlyEnd =
    !crossed && !!draft.date && d !== new Date(Date.UTC(y, m, 0)).getUTCDate();
  const [confirmedEnd, confirmEnd] = useState(
    !append && row.end_confirmed ? row.date : "",
  );
  const [confirmedDate, confirmDate] = useState(
    !append && row.confirmed_month === data.month ? row.date : "",
  );
  const confirmPeriod = crossed && confirmedDate === draft.date;
  const needsConfirmation =
    (crossed && !confirmPeriod) || (earlyEnd && confirmedEnd !== draft.date);
  const edited =
    JSON.stringify(draft) !== JSON.stringify(initial) ||
    accountId !== initialId ||
    remember !== originalRemember ||
    (learn && labelCount > 0);
  const excluded = row.status === "excluded";
  const busy = !!desk.busy;
  const action = useRecordAction(desk, data);
  const hasNext =
    !append &&
    status(row) === "pending" &&
    data.rows.some((r) => r.id !== row.id && status(r) === "pending");
  const issues =
    append || history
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
  async function canLeave() {
    if (busy) return false;
    if (
      edited &&
      !(await modal.confirm({
        title: "放弃本次修改？",
        content: "所填内容尚未保存。",
        okText: "放弃修改",
        cancelText: "继续编辑",
      }))
    )
      return false;
    return true;
  }
  async function abandon() {
    if (await canLeave()) close();
  }
  async function save(advance: boolean) {
    if (excluded || history || busy || needsConfirmation) return;
    if (mappingActive && !labelCount) {
      void message.warning("请在原文中选取一个字段标签，或退出字段学习。");
      return;
    }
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
      confirm_end: earlyEnd && confirmedEnd === draft.date,
      currency: draft.currency.trim().toUpperCase(),
    };
    const result = await desk.apply(
      append
        ? { action: "append", id: row.id, page, ...fields }
        : {
            action: "review",
            id: row.id,
            remember: canRemember && remember,
            ...(mappingActive && {
              labels: selectedLabels,
              apply_similar: applySimilar,
            }),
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
    else if (updated && status(updated) === "pending")
      void message.warning("已保存。该记录还有其他待核事项。");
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
            {append
              ? "补录同份原件"
              : history
                ? "历史日结"
                : excluded
                  ? "已排除记录"
                  : "核对原件"}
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
          <Preview
            {...desk.scope}
            row={row}
            page={page}
            go={go}
            selecting={mappingActive ? labelNames[target] : ""}
            pickLabel={(value) => {
              setLabels({ ...labels, [target]: value });
              void message.success(
                "已选取" + labelNames[target] + "标签，请核对后再保存。",
              );
            }}
          />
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
            {history && (
              <p className="muted">用于核对日结余额衔接，不单独导出。</p>
            )}
            {!append && row.daily && (
              <DailyChain
                row={row}
                data={data}
                jump={async (target) => {
                  if (await canLeave()) next(target);
                }}
              />
            )}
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
                  disabled={excluded || history}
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
                  disabled={excluded || history}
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
              !history &&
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
                disabled={excluded || history}
                autoComplete="off"
                required
                onChange={(e) =>
                  changeIdentity({ ...draft, account: e.target.value })
                }
              />
              {!!data.accounts.length && !excluded && !history && (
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
            {!append && !excluded && !history && (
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
                {!!row.identifiers?.length && (
                  <div className="candidate-line">
                    <span>原件其他号码</span>
                    {Array.from(new Set(row.identifiers))
                      .filter(Boolean)
                      .map((id) => (
                        <button
                          type="button"
                          key={id}
                          aria-pressed={draft.account === id}
                          onClick={() =>
                            changeIdentity({ ...draft, account: id })
                          }
                        >
                          {id}
                        </button>
                      ))}
                  </div>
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
                  disabled={excluded || history}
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
                  disabled={excluded || history}
                  onChange={(e) => {
                    confirmDate("");
                    confirmEnd("");
                    change({ ...draft, date: e.target.value });
                  }}
                />
              </div>
            </div>
            {!append && !excluded && !history && !!row.candidates.length && (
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
            {earlyEnd && !excluded && !history && (
              <div className="attention">
                <div>截止日早于月末。请先核实此后是否发生交易。</div>
                <Checkbox
                  checked={confirmedEnd === draft.date}
                  onChange={(e) =>
                    confirmEnd(e.target.checked ? draft.date : "")
                  }
                >
                  确认余额可用于月末并保留原日期
                </Checkbox>
              </div>
            )}
            {crossed && !excluded && !history && (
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
            {!append && !excluded && !history && row.format && (
              <div className="remember">
                <Checkbox
                  checked={canRemember && remember}
                  disabled={!canRemember}
                  onChange={(e) => {
                    setRemember(e.target.checked);
                    if (!e.target.checked) setLearn(false);
                  }}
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
                {canRemember && remember && row.learnable === false && (
                  <small>
                    当前记录没有可学习的独立字段，仍可记住账户对应关系。
                  </small>
                )}
                {canRemember && remember && row.learnable !== false && (
                  <div className="teach-fields" ref={layoutEditor}>
                    <button
                      type="button"
                      className="line"
                      aria-expanded={learn}
                      onClick={() => {
                        setLearn(!learn);
                        if (!learn)
                          requestAnimationFrame(() =>
                            layoutEditor.current?.scrollIntoView({
                              block: "nearest",
                            }),
                          );
                      }}
                    >
                      <ScanText size={16} />
                      {learn ? "退出字段学习" : "学习字段位置"}
                    </button>
                    {learn && (
                      <>
                        <p>
                          先选字段，再点左侧原文。支持单记录原件首尾各两页的行首标签。标签后须紧跟已核实的值，可手动修正标签。
                        </p>
                        {(Object.keys(labelNames) as (keyof EditFields)[]).map(
                          (key) => (
                            <div className="map-field" key={key}>
                              <button
                                type="button"
                                aria-pressed={target === key}
                                onClick={() => selectTarget(key)}
                              >
                                {labelNames[key]}
                              </button>
                              <Input
                                size="small"
                                aria-label={labelNames[key] + "标签"}
                                placeholder={
                                  target === key ? "选择原文或输入标签" : "选填"
                                }
                                value={labels[key] || ""}
                                allowClear
                                onFocus={() => selectTarget(key)}
                                onChange={(e) =>
                                  setLabels({
                                    ...labels,
                                    [key]: e.target.value,
                                  })
                                }
                                maxLength={80}
                              />
                            </div>
                          ),
                        )}
                        <Checkbox
                          checked={applySimilar}
                          disabled={!labelCount}
                          onChange={(e) => setApplySimilar(e.target.checked)}
                        >
                          应用到本月同版式、未经人工确认的记录
                        </Checkbox>
                        <p>
                          保存时会更新这组标签，留空字段沿用默认规则。新提取的候选值须核实，不复制本条金额和日期。
                        </p>
                      </>
                    )}
                  </div>
                )}
              </div>
            )}
            {!append && row.evidence.length > 0 && (
              <details className="evidence">
                <summary>识别原文</summary>
                {row.evidence.map((line, i) => (
                  <div className="break" dir="auto" key={i}>
                    {line}
                  </div>
                ))}
              </details>
            )}
          </div>
          <div className="split review-footer">
            {history ? (
              <span />
            ) : append ? (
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
            {excluded || history ? (
              <Button onClick={close} type="primary">
                关闭
              </Button>
            ) : (
              <div className="actions">
                <Button
                  htmlType="submit"
                  type={hasNext ? "default" : "primary"}
                  disabled={busy || needsConfirmation}
                >
                  {append ? "确认补录" : "保存确认"}
                </Button>
                {hasNext && (
                  <Button
                    type="primary"
                    loading={busy}
                    disabled={needsConfirmation}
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

// Show the chronological evidence behind a merged daily result. The backend
// alone decides continuity and eligibility for export.
function DailyChain({
  row,
  data,
  jump,
}: {
  row: Entry;
  data: Snapshot;
  jump: (row: Entry) => void;
}) {
  const norm = (s: string) => s.toUpperCase().replace(/\s/g, "");
  const sources =
    row.raw_account && row.currency
      ? data.rows
          .filter(
            (r) =>
              r.daily &&
              r.status !== "excluded" &&
              r.date.startsWith(data.month) &&
              norm(r.raw_account) === norm(row.raw_account) &&
              norm(r.currency) === norm(row.currency) &&
              norm(r.raw_bank) === norm(row.raw_bank) &&
              norm(r.company) === norm(row.company) &&
              (!r.matched || !row.matched || row.matched === r.matched),
          )
          .sort((a, b) => a.date.localeCompare(b.date))
      : [];
  return (
    <>
      <small>
        日结单{row.sequence && " № " + row.sequence}　期初余额{" "}
        {row.opening ? balanceText(row.opening) : "待核实"}
      </small>
      {sources.length > 1 && sources.some((r) => r.id === row.id) && (
        <details className="daily-chain">
          <summary>本月同账号日结明细 · {sources.length} 份</summary>
          <div>
            <div>
              <span>日期</span>
              <span>期初余额</span>
              <span>当日结余</span>
            </div>
            {sources.map((r) => (
              <button
                type="button"
                key={r.id}
                title={r.file}
                disabled={r.id === row.id}
                onClick={() => jump(r)}
              >
                <span>{r.date}</span>
                <span>{r.opening ? balanceText(r.opening) : "—"}</span>
                <span>{r.balance ? balanceText(r.balance) : "—"}</span>
              </button>
            ))}
          </div>
        </details>
      )}
    </>
  );
}
