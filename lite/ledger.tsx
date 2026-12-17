import { useMemo, useState } from "react";
import { App, Button, Dropdown, Input } from "antd";
import {
  AlertCircle,
  CheckCheck,
  ChevronRight,
  CircleCheck,
  CircleMinus,
  FileSearch,
  FileSpreadsheet,
  Files,
  FolderOpen,
  MoreHorizontal,
  Plus,
  RotateCcw,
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
  includesQuery,
  balanceText,
} from "./model";
import { StatementArt } from "./brand";

const filters = [
  ["all", "全部"],
  ["pending", "待复核"],
  ["ready", "可导出"],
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
    </div>
  );
}

export function Empty({ desk }: { desk: Desk }) {
  return (
    <section className="empty">
      <StatementArt />
      <h1>导入银行对账单</h1>
      <p>从 PDF、扫描版 PDF 或 Excel 中提取账号、余额和日期。</p>
      {importActions(desk, true)}
      <div className="learn-hint">
        <FileSearch size={18} />
        <span>首次复核时可记住对账单格式，下次导入自动匹配账号。</span>
      </div>
    </section>
  );
}

function StateLabel({ row: r }: { row: Entry }) {
  const s = status(r);
  const [Icon, label] =
    s === "excluded"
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
          ? "清空本批提取记录？"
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
                ? "将清空本批 " +
                  data.rows.length +
                  " 条记录，保留原件、账号簿、格式记忆和已导出的文件。"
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
          clear: "本批记录已清空",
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
}: {
  row: Entry;
  disabled: boolean;
  open: OpenRecord;
  change: ReturnType<typeof useRecordAction>;
}) {
  const excluded = status(row) === "excluded";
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
            ...(excluded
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
              key: "remove",
              label: "移除整份文件",
              danger: true,
              icon: <Trash2 size={15} />,
            },
          ],
          onClick: ({ key }) => {
            if (key === "append") open(row, true);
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
  const [filter, setFilter] = useState<Filter>("all");
  const count = useMemo(() => summary(data.rows), [data]);
  const files = new Set(data.rows.map((r) => r.source)).size;
  const change = useRecordAction(desk, data);
  const active = filter === "all" || count[filter] ? filter : "all";
  const rows = data.rows.filter(
    (r) =>
      (active === "all" || status(r) === active) &&
      includesQuery(
        query,
        r.account,
        r.raw_account,
        r.file,
        r.bank,
        r.date,
        r.currency,
      ),
  );
  const busy = !!desk.busy;
  return (
    <section className="ledger">
      <div className="ledger-title split">
        <div className="headline">
          <h1>对账单</h1>
          <span>{files} 份原件</span>
        </div>
        <div className="import-export">
          {importActions(desk)}
          <Button
            type="primary"
            disabled={!count.ready || busy}
            loading={desk.busy === "正在导出"}
            icon={<FileSpreadsheet size={17} />}
            onClick={() => desk.saveExcel(active !== "all" || !!query.trim())}
          >
            导出 Excel
          </Button>
        </div>
      </div>
      <div className="grid-panel">
        <div className="filters split">
          <div className="list-tabs" role="group" aria-label="按状态筛选">
            {filters
              .filter(([k]) => k !== "excluded" || count[k])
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
            placeholder="搜索账号、原件或银行"
            value={query}
            onChange={(e) => setQuery(e.target.value)}
          />
        </div>
        <div className="grid-scroll" tabIndex={0} key={active + "-" + query}>
          <table className="records" aria-label="对账单记录">
            <colgroup>
              <col className="account-col" />
              <col className="amount-col" />
              <col className="date-col" />
              <col />
              <col className="state-col" />
              <col className="action-col" />
            </colgroup>
            <thead>
              <tr>
                {["账号", "余额", "日期", "来源", "状态", "操作"].map((c) => (
                  <th key={c} scope="col">
                    {c}
                  </th>
                ))}
              </tr>
            </thead>
            <tbody>
              {rows.map((r) => (
                <tr key={r.id} className={status(r)}>
                  <td>
                    <div className="acct-cell wrap-num">
                      {r.account || <span className="missing">待补账号</span>}
                    </div>
                    {(r.bank || r.currency) && (
                      <small className="truncate">
                        {[r.bank, r.currency].filter(Boolean).join(" · ")}
                      </small>
                    )}
                  </td>
                  <td className="amount-cell wrap-num">
                    {r.balance ? (
                      <span
                        className={r.balance.startsWith("-") ? "negative" : ""}
                      >
                        {balanceText(r.balance)}
                      </span>
                    ) : (
                      <span className="missing">待核实</span>
                    )}
                  </td>
                  <td className="date-cell">
                    {r.date || <span className="missing">待核实</span>}
                  </td>
                  <td>
                    <button
                      type="button"
                      className="source-link"
                      onClick={() => open(r)}
                      disabled={busy}
                      title={r.file}
                    >
                      <span className="truncate">{r.file}</span>
                      <small>{labelPage(r)}</small>
                    </button>
                  </td>
                  <td>
                    <StateLabel row={r} />
                  </td>
                  <td>
                    <RowActions
                      open={open}
                      row={r}
                      disabled={busy}
                      change={change}
                    />
                  </td>
                </tr>
              ))}
            </tbody>
          </table>
          {rows.length === 0 && (
            <div role="status" className="no-rows">
              <span>
                {query
                  ? "没有匹配的对账单"
                  : active === "pending"
                    ? "本批没有待复核记录"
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
          )}
        </div>
        <div className="grid-foot split">
          <span role="status">
            显示 {rows.length} 条 <span className="divider" /> Excel
            仅导出账号、余额和日期
          </span>
          <Button
            type="text"
            size="small"
            disabled={busy}
            icon={<X size={15} />}
            onClick={() => change("clear")}
          >
            清空本批
          </Button>
        </div>
      </div>
    </section>
  );
}
