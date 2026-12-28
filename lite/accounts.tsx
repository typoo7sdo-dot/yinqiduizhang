import { useEffect, useRef, useState } from "react";
import { App, Button, Dropdown, Input, Modal, type InputRef } from "antd";
import {
  ChevronDown,
  ChevronRight,
  Link2,
  Plus,
  Search,
  Trash2,
  Upload,
} from "lucide-react";
import { AccountTable, useAccountFilters, useSelection } from "./account-table";
import { AccountEditor, blank } from "./account-editor";
import { PreviewRegister } from "./register-preview";
import {
  hintText,
  labelNames,
  includesQuery,
  labelPage,
  monthLabel,
  type Snapshot,
  type Account,
  type Entry,
  type RegisterPreview,
  type Rule,
} from "./model";
import type { Desk } from "./use-desk";

type Props = {
  data: Snapshot;
  desk: Desk;
  close: () => void;
  review: (r: Entry) => void;
};
const tabs = [
  ["accounts", "账户清单"],
  ["pending", "待确认账户"],
  ["rules", "格式记忆"],
] as const;

export function Accounts({ data, desk, close, review }: Props) {
  const { message, modal } = App.useApp();
  const [tab, setTab] = useState<(typeof tabs)[number][0]>("accounts");
  const [query, search] = useState("");
  const [editor, edit] = useState<Account | "batch">();
  const [preview, showPreview] = useState<RegisterPreview>();
  const { filtered, filters, resetFilters } = useAccountFilters(data.accounts);
  const selection = useSelection();
  const list = tab === "accounts";
  const searchRef = useRef<InputRef>(null);
  const focus = () => searchRef.current?.focus({ preventScroll: true });
  useEffect(focus, [tab, data.rev]);
  const lookup = new Map(data.accounts.map((a) => [a.id, a]));
  const counts = new Map<string, number>();
  data.rules.forEach((r) =>
    counts.set(r.account_id, (counts.get(r.account_id) || 0) + 1),
  );
  const closed = data.accounts.filter((a) => a.closed).length;
  const busy = !!desk.busy;
  async function remove(a: Account) {
    if (
      !(await modal.confirm({
        title: "删除未使用的账户？",
        content: (
          <>
            <p className="break">
              {a.bank} · {a.account} · {a.currency}
            </p>
            删除账户会同时移除关联记忆。已关联对账单的账户请在「编辑」中标记为已销户。
          </>
        ),
        okText: "确认删除",
        okButtonProps: { danger: true },
        cancelText: "取消",
      }))
    )
      return;
    if (await desk.apply({ action: "delete_account", id: a.id })) {
      selection.toggle([a], false);
      void message.success("已删除账户");
    }
  }
  async function forget(r: Rule) {
    if (
      !(await modal.confirm({
        title: "删除这条格式记忆？",
        focusTriggerAfterClose: false,
        afterClose: focus,
        content: (
          <>
            <p className="break">
              {r.format_name} · {lookup.get(r.account_id)?.account}
            </p>
            关联的字段标签也将删除。台账和已确认记录保持原样。
          </>
        ),
        okText: "确认删除",
        okButtonProps: { danger: true },
        cancelText: "取消",
      }))
    )
      return;
    if (await desk.apply({ action: "forget", id: r.id }))
      void message.success("已删除格式记忆");
  }
  async function load(kind: "excel" | "history") {
    const next = await desk.previewRegister(kind);
    if (next) showPreview(next);
  }
  function reset(saved?: boolean) {
    edit(undefined);
    showPreview(undefined);
    if (saved) {
      selection.reset();
      resetFilters();
    }
  }
  return (
    <Modal
      open
      width={1240}
      centered
      title="账户台账"
      className="register"
      footer={null}
      onCancel={close}
      closable={!busy}
      keyboard={!busy}
      maskClosable={false}
    >
      <div className="split catalog-head">
        <div className="list-tabs" role="group" aria-label="台账内容">
          {tabs.map(([key, label]) => (
            <button
              key={key}
              className={key}
              disabled={busy}
              aria-pressed={key === tab}
              onClick={() => {
                setTab(key);
                search("");
              }}
            >
              {label}
              <span>{data[key].length}</span>
            </button>
          ))}
        </div>
        {list && (
          <div className="actions">
            <Dropdown
              disabled={busy}
              trigger={["click"]}
              menu={{
                items: [
                  { key: "template", label: "获取台账模板" },
                  {
                    key: "ledger",
                    label: "导出完整台账",
                    disabled: !data.accounts.length,
                  },
                  {
                    key: "history",
                    label: "从历史对账单建档",
                    disabled: !data.month,
                  },
                ],
                onClick: ({ key }) => {
                  if (key === "history") void load("history");
                  else if (key === "template" || key === "ledger")
                    void desk.saveExcel(false, key);
                },
              }}
            >
              <Button disabled={busy}>
                台账工具
                <ChevronDown size={15} />
              </Button>
            </Dropdown>
            <Button
              disabled={busy}
              icon={<Upload size={16} />}
              onClick={() => load("excel")}
            >
              导入台账
            </Button>
            <Button
              type="primary"
              disabled={busy}
              icon={<Plus size={16} />}
              onClick={() => edit(blank)}
            >
              新增账户
            </Button>
          </div>
        )}
      </div>
      {list ? (
        <>
          <div className="split catalog-caption">
            {filters}
            <Button
              disabled={busy || !selection.ids.size}
              onClick={() => edit("batch")}
            >
              批量填写单位
              {selection.ids.size ? " (" + selection.ids.size + ")" : ""}
            </Button>
          </div>
          <AccountTable
            title="账户清单"
            accounts={filtered}
            selection={selection}
            captions={["来源", "首次发现 / 最近收件", "操作"]}
            cells={(a) => (
              <>
                <td>
                  {a.source || "原有账号"}
                  {!!counts.get(a.id) && (
                    <button
                      className="rule-link"
                      onClick={() => {
                        setTab("rules");
                        search(a.account);
                      }}
                    >
                      {counts.get(a.id)} 条记忆
                    </button>
                  )}
                </td>
                <td>
                  {a.first_month || "—"} / {a.last_month || "—"}
                </td>
                <td>
                  <div className="actions">
                    <Button
                      type="link"
                      size="small"
                      disabled={busy}
                      onClick={() => edit(a)}
                    >
                      编辑
                    </Button>
                    {!a.used && (
                      <Button
                        size="small"
                        type="text"
                        aria-label={"删除账户 " + a.account}
                        icon={<Trash2 size={15} />}
                        disabled={busy}
                        onClick={() => remove(a)}
                      />
                    )}
                  </div>
                </td>
              </>
            )}
            empty={
              data.accounts.length
                ? "没有匹配的账户"
                : "可新增账户、导入台账，或通过读取银行对账单自动建档。"
            }
          />
          <div className="split register-summary">
            <span>
              正常 {data.accounts.length - closed} 户　已销户 {closed}{" "}
              户　待补单位 {data.accounts.filter((a) => !a.company).length} 户
            </span>
            <span>
              显示 {filtered.length} 户　{" "}
              {selection.ids.size ? (
                <Button type="link" size="small" onClick={selection.reset}>
                  取消全部勾选
                </Button>
              ) : (
                "项目内跨月共享"
              )}
            </span>
          </div>
        </>
      ) : (
        <>
          <div className="split catalog-caption">
            <span className="muted">
              {tab === "pending"
                ? "核对账户归属时，将打开原件所在月份。文件夹名仅供参考。"
                : "复核对账单时可记住格式，供本项目跨月匹配。"}
            </span>
            <Input
              allowClear
              prefix={<Search size={15} />}
              className="query"
              value={query}
              ref={searchRef}
              aria-label="搜索账号信息"
              placeholder="搜索单位、币种、账号或来源"
              onChange={(e) => search(e.target.value)}
            />
          </div>
          <div className="catalog-list" tabIndex={0}>
            {tab === "pending"
              ? data.pending
                  .filter((r) =>
                    includesQuery(
                      query,
                      r.file,
                      r.account,
                      r.raw_account,
                      r.bank,
                      r.company,
                      r.period,
                      r.currency,
                      ...(r.identifiers || []),
                    ),
                  )
                  .map((r) => (
                    <div className="catalog-row" key={r.period + "-" + r.id}>
                      <div className="catalog-item break">
                        <b>
                          {[
                            monthLabel(r.period),
                            r.bank,
                            r.account || r.raw_account || "未识别账号",
                          ]
                            .filter(Boolean)
                            .join(" · ")}
                        </b>
                        <div className="account-context">
                          开户单位　{r.company || "待补单位"}　·　币种　
                          {r.currency || "待补币种"}
                        </div>
                        <small>
                          {r.file} · {labelPage(r)}
                          {r.folder_hint && " · 文件夹 " + r.folder_hint}
                        </small>
                        <small className="missing">{r.account_issue}</small>
                      </div>
                      <Button disabled={busy} onClick={() => review(r)}>
                        核对原件
                        <ChevronRight size={16} />
                      </Button>
                    </div>
                  ))
              : data.rules
                  .filter((r) =>
                    includesQuery(
                      query,
                      r.raw_account,
                      r.format_name,
                      r.bank,
                      r.currency,
                      hintText(r.hint),
                      lookup.get(r.account_id)?.account || "",
                      ...(lookup.get(r.account_id)?.aliases || []),
                      ...Object.values(r.labels || {}),
                      lookup.get(r.account_id)?.bank || "",
                      lookup.get(r.account_id)?.company || "",
                      lookup.get(r.account_id)?.short_name || "",
                      lookup.get(r.account_id)?.currency || "",
                    ),
                  )
                  .map((r) => {
                    const account = lookup.get(r.account_id);
                    return (
                      <div className="catalog-row" key={r.id}>
                        <Link2 size={18} className="muted" />
                        <div className="catalog-item">
                          <div className="line break">
                            <strong>{r.format_name || "对账单格式"}</strong>
                            <span className="muted small">
                              {[r.bank, r.currency].filter(Boolean).join(" · ")}
                            </span>
                          </div>
                          <div className="memory-map">
                            <span>{r.raw_account || "原件未列完整账号"}</span>
                            <ChevronRight size={16} />
                            <b>
                              {[account?.bank, account?.account]
                                .filter(Boolean)
                                .join(" · ") || "账户已移除"}
                            </b>
                          </div>
                          {account && (
                            <div className="account-context">
                              开户单位　{account.company || "待补单位"}
                              {account.short_name &&
                                account.short_name !== account.company &&
                                `（${account.short_name}）`}
                              　·　币种　{account.currency || "待补币种"}
                            </div>
                          )}
                          {hintText(r.hint) && (
                            <small>{hintText(r.hint)}</small>
                          )}
                          {r.labels &&
                            Object.values(r.labels).some(Boolean) && (
                              <small className="break">
                                {(
                                  Object.keys(
                                    labelNames,
                                  ) as (keyof typeof labelNames)[]
                                )
                                  .filter((key) => r.labels?.[key])
                                  .map(
                                    (key) =>
                                      labelNames[key] + " → " + r.labels?.[key],
                                  )
                                  .join("　")}
                              </small>
                            )}
                        </div>
                        <Button
                          type="text"
                          danger
                          disabled={busy}
                          onClick={() => forget(r)}
                          icon={<Trash2 size={15} />}
                        >
                          删除记忆
                        </Button>
                      </div>
                    );
                  })}
            <div className="no-rows">
              {query
                ? "没有找到匹配项"
                : tab === "pending"
                  ? "暂无待确认账户"
                  : "暂未保存格式记忆"}
            </div>
          </div>
        </>
      )}
      {editor && (
        <AccountEditor
          data={data}
          desk={desk}
          original={editor === "batch" ? blank : editor}
          batch={editor === "batch" ? selection.ids : undefined}
          close={reset}
        />
      )}
      {preview && (
        <PreviewRegister desk={desk} preview={preview} close={reset} />
      )}
    </Modal>
  );
}
