import { useMemo, useState } from "react";
import { App, Button, Dropdown, Input, Modal, Select } from "antd";
import {
  AlertCircle,
  CheckCheck,
  ChevronDown,
  ChevronRight,
  CircleCheck,
  CircleMinus,
  CalendarRange,
  FileSpreadsheet,
  Files,
  FolderOpen,
  History,
  RefreshCw,
  MoreHorizontal,
  Plus,
  RotateCcw,
  ScanLine,
  Search,
  Trash2,
  X,
} from "lucide-react";
import type { Desk } from "./use-desk";
import {
  type Entry,
  type Snapshot,
  status,
  summary,
  labelPage,
  recognition,
  sourceLabel,
  monthLabel,
  includesQuery,
  balanceText,
} from "./model";
import { StatementArt } from "./brand";
import { CollectionBar, due, MissingAccounts } from "./checklist";

const filters = [
  ["all", "全部对账单"],
  ["pending", "待复核"],
  ["missing", "未收到"],
  ["ready", "已完成"],
  ["history", "历史日结"],
  ["excluded", "已排除"],
] as const;
type Filter = (typeof filters)[number][0];
export type OpenRecord = (row: Entry, append?: boolean) => void;

export function importActions(desk: Desk, empty = false) {
  return (
    <div className="actions">
      <Button
        icon={<Files size={17} />}
        type={empty ? "primary" : "default"}
        disabled={!!desk.busy}
        size={empty ? "large" : "middle"}
        onClick={() => desk.pick("files")}
      >
        选择文件
      </Button>
      <Button
        icon={<FolderOpen size={17} />}
        disabled={!!desk.busy}
        size={empty ? "large" : "middle"}
        onClick={() => desk.pick("folder")}
      >
        导入文件夹
      </Button>
      <Button
        icon={<ScanLine size={17} />}
        disabled={!!desk.busy}
        size={empty ? "large" : "middle"}
        title="扫描当月的 01_银行对账单 文件夹及其子目录"
        onClick={() => desk.pick("scan")}
      >
        扫描新增
      </Button>
    </div>
  );
}

export function Empty({ desk }: { desk: Desk }) {
  return (
    <section className="empty">
      <StatementArt />
      <h1>导入银行对账单</h1>
      <p>本机离线识别多语种对账单，支持 PDF、扫描件、Excel 和日结网页。</p>
      {importActions(desk, true)}
      {desk.hasResult && (
        <Button type="link" onClick={desk.openResult}>
          上次导入结果
        </Button>
      )}
      <div className="learn-hint">
        <button
          className="line"
          disabled={!!desk.busy}
          onClick={() => desk.open("input")}
        >
          <FolderOpen size={16} />
          打开当月原件目录
        </button>
        <span>放入对账单后，点击「扫描新增」即可读取。</span>
      </div>
    </section>
  );
}

export function StateLabel({ row: r }: { row: Entry }) {
  const s = status(r);
  const [Icon, label] =
    s === "history"
      ? ([History, "历史日结"] as const)
      : s === "excluded"
        ? ([CircleMinus, "已排除"] as const)
        : s === "pending"
          ? ([AlertCircle, r.conflict ? "有冲突" : "待复核"] as const)
          : r.status === "confirmed"
            ? ([CheckCheck, "已确认"] as const)
            : ([CircleCheck, r.matched ? "已匹配" : "已识别"] as const);
  return (
    <span
      className={"status " + s}
      title={r.conflict || r.issues.join("，") || label}
    >
      <Icon size={15} />
      {label}
    </span>
  );
}

type GridProps = { data: Snapshot; desk: Desk; open: OpenRecord };

export function useRecordAction(desk: Desk, data: Snapshot) {
  const { modal, message } = App.useApp();
  return async (
    action: "exclude" | "restore" | "remove" | "clear",
    r?: Entry,
  ) => {
    const count = data.rows.filter((row) => row.source === r?.source).length;
    if (action !== "restore") {
      const clear = action === "clear";
      const remove = action === "remove";
      const ok = await modal.confirm({
        title: clear
          ? "清空" + monthLabel(data.month) + "的提取记录？"
          : remove
            ? "移除这份文件的全部记录？"
            : "排除这一条记录？",
        content: (
          <>
            {r && (
              <p className="break">
                {r.file}
                {!remove && " · " + labelPage(r)}
              </p>
            )}
            <p>
              {clear
                ? "将清空本月 " +
                  data.rows.length +
                  " 条记录，保留原件、账户台账、格式记忆和已导出的文件。"
                : remove
                  ? "将移除这份文件的 " +
                    count +
                    " 条记录，保留原件。之后可重新导入。"
                  : "该记录将不参与导出，可随时在「已排除」中恢复。"}
            </p>
          </>
        ),
        okText: clear ? "确认清空" : remove ? "确认移除" : "确认排除",
        okButtonProps: { danger: clear || remove },
        cancelText: "取消",
      });
      if (!ok) return false;
    }
    const next = await desk.apply(
      action === "clear"
        ? { action: "clear" }
        : action === "remove"
          ? { action: "remove", source: r!.source }
          : { action, id: r!.id },
    );
    if (next)
      void message.success(
        {
          clear: "本月记录已清空",
          remove: "已移除该份文件的记录",
          exclude: "已排除，可在「已排除」中恢复",
          restore: "已恢复记录",
        }[action],
      );
    return !!next;
  };
}

function RowActions({
  row,
  disabled,
  open,
  change,
  reparse,
  move,
}: {
  row: Entry;
  disabled: boolean;
  open: OpenRecord;
  change: ReturnType<typeof useRecordAction>;
  reparse: Desk["reparse"];
  move: (r: Entry) => void;
}) {
  const excluded = status(row) === "excluded";
  const history = status(row) === "history";
  return (
    <div className="row-actions">
      <Button
        type="link"
        size="small"
        disabled={disabled}
        onClick={() => open(row)}
      >
        {status(row) === "pending" ? "复核" : "查看"}
        <ChevronRight size={14} />
      </Button>
      <Dropdown
        disabled={disabled}
        trigger={["click"]}
        placement="bottomRight"
        menu={{
          items: [
            ...(!excluded && !history
              ? [
                  {
                    key: "reparse",
                    label: "重新识别整份原件",
                    icon: <RefreshCw size={15} />,
                  },
                ]
              : []),
            ...(excluded || history
              ? []
              : [
                  {
                    key: "append",
                    label: "补录同份原件",
                    icon: <Plus size={15} />,
                  },
                ]),
            excluded
              ? {
                  key: "restore",
                  label: "恢复记录",
                  icon: <RotateCcw size={15} />,
                }
              : {
                  key: "exclude",
                  label: "排除此条",
                  icon: <CircleMinus size={15} />,
                },
            { type: "divider" },
            {
              key: "move",
              label: "转到其他月份",
              icon: <CalendarRange size={15} />,
            },
            {
              key: "remove",
              label: "移除整份文件",
              danger: true,
              icon: <Trash2 size={15} />,
            },
          ],
          onClick: ({ key }) => {
            if (key === "append") open(row, true);
            else if (key === "reparse") void reparse(row.source, row.file);
            else if (key === "move") move(row);
            else if (key === "remove" || key === "exclude" || key === "restore")
              void change(key, row);
          },
        }}
      >
        <Button
          type="text"
          size="small"
          aria-label="更多操作"
          icon={<MoreHorizontal size={17} />}
        />
      </Dropdown>
    </div>
  );
}

export function Ledger({ data, desk, open }: GridProps) {
  const [query, setQuery] = useState("");
  const [moving, move] = useState<Entry>();
  const [filter, setFilter] = useState<Filter>("all");
  const count = useMemo(
    () => ({ ...summary(data.rows), missing: due(data).missing }),
    [data],
  );
  const accounts = useMemo(
    () => new Map(data.accounts.map((a) => [a.id, a])),
    [data],
  );
  const files = new Set(data.rows.map((r) => r.source)).size;
  const change = useRecordAction(desk, data);
  const active = filter === "all" || count[filter] ? filter : "all";
  const rows =
    active === "missing"
      ? []
      : data.rows.filter(
          (r) =>
            (active === "all"
              ? status(r) !== "history"
              : status(r) === active) &&
            includesQuery(
              query,
              r.account,
              r.raw_account,
              r.file,
              r.bank,
              r.raw_bank || "",
              recognition([r]),
              r.date,
              r.currency,
              accounts.get(r.matched)?.short_name || "",
              accounts.get(r.matched)?.company || r.company || "",
              ...(r.identifiers || []),
              ...(accounts.get(r.matched)?.aliases || []),
            ),
        );
  const busy = !!desk.busy;
  const filtered = active !== "all" || !!query.trim();
  return (
    <section className="ledger">
      <div className="ledger-title split">
        <div className="headline">
          <h1>对账单</h1>
          <span>{files} 份原件</span>
        </div>
        <div className="import-export">
          {importActions(desk)}
          <div className="export-menu">
            <Button
              type="primary"
              disabled={!count.ready || busy}
              loading={desk.busy === "正在导出"}
              icon={<FileSpreadsheet size={17} />}
              title="导出四列对账单"
              onClick={() => desk.saveExcel(filtered)}
            >
              导出 Excel
            </Button>
            <Dropdown
              trigger={["click"]}
              disabled={busy}
              menu={{
                items: [
                  {
                    key: "standard",
                    label: "对账单（四列）",
                    disabled: !count.ready,
                  },
                  {
                    key: "details",
                    label: "对账单明细（含单位、币种）",
                    disabled: !count.ready,
                  },
                  {
                    key: "checklist",
                    label: "月度收件清单",
                    disabled: !data.accounts.length,
                  },
                  {
                    key: "ledger",
                    label: "账户台账",
                    disabled: !data.accounts.length,
                  },
                ],
                onClick: ({ key }) => {
                  if (
                    key === "standard" ||
                    key === "details" ||
                    key === "checklist" ||
                    key === "ledger"
                  )
                    void desk.saveExcel(filtered, key);
                },
              }}
            >
              <Button
                type="primary"
                aria-label="更多导出选项"
                disabled={busy}
                icon={<ChevronDown size={16} />}
              />
            </Dropdown>
          </div>
        </div>
      </div>
      <CollectionBar data={data} desk={desk} />
      <div className="grid-panel">
        <div className="filters split">
          <div className="list-tabs" role="group" aria-label="按状态筛选">
            {filters
              .filter(([k]) => !["excluded", "history"].includes(k) || count[k])
              .map(([k, name]) => (
                <button
                  key={k}
                  className={k}
                  disabled={!count[k]}
                  aria-pressed={active === k}
                  onClick={() => setFilter(k)}
                >
                  {name}
                  <span>{count[k]}</span>
                </button>
              ))}
          </div>
          <Input
            allowClear
            prefix={<Search size={16} />}
            className="query"
            aria-label="搜索对账单"
            placeholder={
              active === "missing"
                ? "搜索单位、开户行或账号"
                : "搜索账号、原件或语种等"
            }
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </div>
        {active === "missing" ? (
          <MissingAccounts data={data} query={query} />
        ) : (
          <div className="grid-scroll" tabIndex={0} key={active + "-" + query}>
            <table className="records" aria-label="对账单记录">
              <colgroup>
                <col className="bank-col" />
                <col className="account-col" />
                <col className="amount-col" />
                <col className="date-col" />
                <col />
                <col className="state-col" />
                <col className="action-col" />
              </colgroup>
              <thead>
                <tr>
                  {[
                    "开户行 / 开户单位",
                    "账号 / 币种",
                    "余额",
                    "日期",
                    "来源",
                    "状态",
                    "操作",
                  ].map((c) => (
                    <th key={c} scope="col">
                      {c}
                    </th>
                  ))}
                </tr>
              </thead>
              <tbody>
                {rows.map((r) => (
                  <tr key={r.id} className={status(r)}>
                    <td className="bank-cell break">
                      {r.bank ||
                        (data.allow_missing_bank ? (
                          <span className="muted">未填写</span>
                        ) : (
                          <span className="missing">待补开户行</span>
                        ))}
                      <small
                        className="break"
                        title={accounts.get(r.matched)?.short_name || undefined}
                      >
                        {accounts.get(r.matched)?.company ||
                          r.company ||
                          "待补单位"}
                      </small>
                    </td>
                    <td>
                      <div className="acct-cell wrap-num">
                        {r.account || <span className="missing">待补账号</span>}
                      </div>
                      <small>
                        {r.currency ||
                          accounts.get(r.matched)?.currency ||
                          "待补币种"}
                      </small>
                    </td>
                    <td className="amount-cell wrap-num">
                      {r.balance ? (
                        <span
                          className={
                            r.balance.startsWith("-") ? "negative" : ""
                          }
                        >
                          {balanceText(r.balance)}
                        </span>
                      ) : (
                        <span className="missing">待核实</span>
                      )}
                    </td>
                    <td className="date-cell">
                      {r.date || <span className="missing">待核实</span>}
                      {r.month_end && r.status !== "history" && (
                        <small
                          className={
                            /待|缺|不连续|冲突/.test(r.month_end)
                              ? "missing"
                              : ""
                          }
                        >
                          {r.month_end}
                        </small>
                      )}
                      {r.date && r.date.slice(0, 7) !== data.month && (
                        <small
                          className={
                            r.confirmed_month === data.month ? "" : "missing"
                          }
                        >
                          {r.confirmed_month === data.month
                            ? "已跨期归档"
                            : "月份不符"}
                        </small>
                      )}
                    </td>
                    <td>
                      <button
                        type="button"
                        className="source-link"
                        onClick={() => open(r)}
                        disabled={busy}
                        title={[r.file, recognition([r])]
                          .filter(Boolean)
                          .join("\n")}
                      >
                        <span className="truncate">{r.file}</span>
                        <small className="truncate">{sourceLabel(r)}</small>
                      </button>
                    </td>
                    <td>
                      <StateLabel row={r} />
                    </td>
                    <td>
                      <RowActions
                        open={open}
                        row={r}
                        reparse={desk.reparse}
                        disabled={busy}
                        change={change}
                        move={move}
                      />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
            {!count.all && !query && active !== "history" ? (
              <div className="no-rows">
                <h2>导入银行对账单</h2>
                <span>
                  选择文件、导入文件夹，或将资料放入当月原件目录后扫描。
                </span>
              </div>
            ) : (
              rows.length === 0 && (
                <div role="status" className="no-rows">
                  <span>
                    {query
                      ? "没有匹配的对账单"
                      : active === "pending"
                        ? "本月没有待复核记录"
                        : "此筛选条件下没有记录"}
                  </span>
                  <Button
                    type="link"
                    onClick={() => {
                      setQuery("");
                      setFilter("all");
                    }}
                  >
                    查看全部
                  </Button>
                </div>
              )
            )}
          </div>
        )}
        <div className="grid-foot split">
          <span role="status">
            {active === "missing"
              ? "本月未收到 " + count.missing + " 户"
              : "显示 " + rows.length + " 条"}
          </span>
          <div className="actions">
            {desk.hasResult && (
              <Button
                type="link"
                size="small"
                disabled={busy}
                onClick={desk.openResult}
              >
                上次导入结果
              </Button>
            )}
            <Button
              type="text"
              size="small"
              disabled={busy}
              icon={<FolderOpen size={15} />}
              onClick={() => desk.open("input")}
            >
              打开当月原件目录
            </Button>
            <Button
              type="text"
              size="small"
              disabled={busy}
              icon={<FileSpreadsheet size={15} />}
              onClick={() => desk.open("monthly")}
            >
              当月导出目录
            </Button>
            <span className="divider" />
            <Button
              type="text"
              size="small"
              disabled={busy}
              icon={<X size={15} />}
              onClick={() => change("clear")}
              hidden={active === "missing" || !data.rows.length}
            >
              清空本月记录
            </Button>
          </div>
        </div>
      </div>
      {moving && (
        <MoveFile
          row={moving}
          data={data}
          desk={desk}
          close={() => move(undefined)}
        />
      )}
    </section>
  );
}

function MoveFile({
  row,
  data,
  desk,
  close,
}: Omit<GridProps, "open"> & { row: Entry; close: () => void }) {
  const { message } = App.useApp();
  const choices = desk
    .project!.months.filter((m) => m !== data.month)
    .sort()
    .reverse();
  const [month, setMonth] = useState(
    choices.find((m) => row.date.slice(0, 7) === m),
  );
  const count = data.rows.filter((r) => r.source === row.source).length;
  const busy = !!desk.busy;
  return (
    <Modal
      open
      centered
      title="将整份对账单转到其他月份"
      onCancel={close}
      maskClosable={false}
      closable={!busy}
      keyboard={!busy}
      cancelButtonProps={{ disabled: busy }}
      okText="确认转移"
      okButtonProps={{ disabled: !month }}
      confirmLoading={busy}
      onOk={async () => {
        if (
          month &&
          (await desk.apply({ action: "move", source: row.source, month }))
        ) {
          close();
          void message.success("已转到" + monthLabel(month));
        }
      }}
    >
      <p className="break">
        {row.file} · 共 {count} 条记录
      </p>
      {choices.length ? (
        <>
          <Select
            aria-label="目标月份"
            className="move-month"
            options={choices.map((m) => ({ label: monthLabel(m), value: m }))}
            placeholder="选择目标月份"
            disabled={busy}
            value={month}
            onChange={setMonth}
          />
          <p className="small">
            整份文件的记录会一起转移。原月份保留原件副本，扫描新增时自动跳过这份文件。
          </p>
        </>
      ) : (
        <p className="attention">
          请先在顶部月份菜单中新建目标月份，再返回当前月份转移原件。
        </p>
      )}
    </Modal>
  );
}
