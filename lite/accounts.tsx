import { useEffect, useRef, useState } from "react";
import { App, Button, Input, Modal, type InputRef } from "antd";
import {
  ArrowLeft,
  BookOpen,
  ChevronRight,
  Link2,
  PencilLine,
  Plus,
  Search,
  Trash2,
} from "lucide-react";
import {
  hintText,
  includesQuery,
  type Snapshot,
  type Account,
  type Rule,
} from "./model";
import type { Desk } from "./use-desk";

const blank: Account = {
  id: "",
  account: "",
  bank: "",
  currency: "",
  note: "",
};
type Props = { data: Snapshot; desk: Desk; close: () => void };

export function Accounts({ data, desk, close }: Props) {
  const { message, modal } = App.useApp();
  const [rules, setRules] = useState(false);
  const [query, setQuery] = useState("");
  const [form, setForm] = useState<Account>();
  // The previous button can disappear after a delete or account edit.
  // Keep keyboard focus inside the catalog instead of returning to the page.
  const search = useRef<InputRef>(null);
  const focusList = () => search.current?.focus({ preventScroll: true });
  useEffect(() => {
    if (!form) focusList();
  }, [form, data.rev]);
  const original = data.accounts.find((a) => a.id === form?.id) || blank;
  const busy = !!desk.busy;
  const affected = (a: Account) =>
    data.rules.filter((r) => r.account_id === a.id).length;
  const accounts = data.accounts.filter((a) =>
    includesQuery(query, a.account, a.bank, a.currency, a.note),
  );
  const lookup = new Map(data.accounts.map((a) => [a.id, a]));
  const memories = data.rules.filter((r) =>
    includesQuery(
      query,
      r.raw_account,
      r.format_name,
      r.bank,
      r.currency,
      hintText(r.hint),
      lookup.get(r.account_id)?.account || "",
      lookup.get(r.account_id)?.bank || "",
    ),
  );
  const identityChanged = !!(
    form &&
    form.id &&
    (original.account !== form.account.trim() ||
      original.currency !== form.currency.trim().toUpperCase())
  );
  async function leave(toList = false) {
    if (busy) return;
    if (
      form &&
      Object.keys(form).some(
        (k) => form[k as keyof Account] !== original[k as keyof Account],
      ) &&
      !(await modal.confirm({
        title: "放弃未保存的账号修改？",
        okText: "放弃修改",
        cancelText: "继续编辑",
      }))
    )
      return;
    if (toList) setForm(undefined);
    else close();
  }
  async function save() {
    if (!form || busy || !form.account.trim()) return;
    if (
      identityChanged &&
      affected(original) &&
      !(await modal.confirm({
        title: "修改账号信息并清除旧的格式记忆？",
        content:
          "该账号关联的 " +
          affected(original) +
          " 条格式记忆将被清除。已确认的记录保持原样。",
        okText: "确认修改",
        cancelText: "取消",
      }))
    )
      return;
    const next = await desk.apply({
      action: "account",
      ...form,
      account: form.account.trim(),
      bank: form.bank.trim(),
      currency: form.currency.trim().toUpperCase(),
      note: form.note.trim(),
    });
    if (next) {
      void message.success(form.id ? "已更新账号" : "已新增账号");
      setQuery("");
      setRules(false);
      setForm(undefined);
    }
  }
  async function remove(a: Account) {
    if (
      !(await modal.confirm({
        title: "删除账号？",
        focusTriggerAfterClose: false,
        afterClose: focusList,
        content: (
          <>
            <p className="break">{a.account}</p>
            {affected(a) > 0 && (
              <p>一并删除此账号关联的 {affected(a)} 条格式记忆。</p>
            )}
            已确认的记录保持原样。
          </>
        ),
        okButtonProps: { danger: true },
        okText: "确认删除",
        cancelText: "取消",
      }))
    )
      return;
    if (await desk.apply({ action: "delete_account", id: a.id }))
      void message.success("账号已删除");
  }
  async function forget(r: Rule) {
    if (
      !(await modal.confirm({
        title: "删除这条格式记忆？",
        focusTriggerAfterClose: false,
        afterClose: focusList,
        content: (
          <>
            <p className="break">
              {r.format_name} · {lookup.get(r.account_id)?.account}
            </p>
            下次导入时不再使用这条记忆。账号簿和已确认记录保持原样。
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
  return (
    <Modal
      open
      width={form ? 494 : 778}
      centered
      title={form ? (form.id ? "编辑账号" : "新增账号") : "账号管理"}
      footer={null}
      onCancel={() => leave()}
      closable={!busy}
      keyboard={!busy}
      maskClosable={false}
    >
      {form ? (
        <form
          className="account-edit"
          onSubmit={(e) => {
            e.preventDefault();
            void save();
          }}
        >
          <label htmlFor="acct">银行账号</label>
          <Input
            required
            autoFocus
            id="acct"
            autoComplete="off"
            value={form.account}
            onChange={(e) => setForm({ ...form, account: e.target.value })}
            placeholder="输入完整账号，保留前导零"
          />
          <div className="field-pair">
            <div>
              <label htmlFor="bank">开户行</label>
              <Input
                id="bank"
                value={form.bank}
                onChange={(e) => setForm({ ...form, bank: e.target.value })}
                placeholder="如 ECOBANK"
              />
            </div>
            <div>
              <label htmlFor="currency">币种</label>
              <Input
                id="currency"
                pattern="[A-Za-z]{3}"
                maxLength={3}
                placeholder="选填，如 USD"
                value={form.currency}
                onChange={(e) =>
                  setForm({ ...form, currency: e.target.value.toUpperCase() })
                }
              />
            </div>
          </div>
          <label htmlFor="note">备注</label>
          <Input
            id="note"
            value={form.note}
            onChange={(e) => setForm({ ...form, note: e.target.value })}
            placeholder="选填，如账户简称或所属公司"
          />
          {form.id && (
            <p
              className={
                identityChanged && affected(original)
                  ? "attention"
                  : "muted small"
              }
            >
              修改开户行名称保留格式记忆。修改账号或币种会清除关联记忆，已确认记录保持原样。
            </p>
          )}
          <div className="split edit-footer">
            <Button
              icon={<ArrowLeft size={15} />}
              disabled={busy}
              onClick={() => leave(true)}
            >
              返回
            </Button>
            <Button
              htmlType="submit"
              type="primary"
              disabled={!form.account.trim()}
              loading={busy}
            >
              保存账号
            </Button>
          </div>
        </form>
      ) : (
        <>
          <div className="split catalog-head">
            <div className="list-tabs" role="group" aria-label="账号信息">
              <button
                aria-pressed={!rules}
                onClick={() => {
                  setRules(false);
                  setQuery("");
                }}
              >
                账号簿<span>{data.accounts.length}</span>
              </button>
              <button
                aria-pressed={rules}
                onClick={() => {
                  setRules(true);
                  setQuery("");
                }}
              >
                格式记忆<span>{data.rules.length}</span>
              </button>
            </div>
            {!rules && (
              <Button
                type="primary"
                icon={<Plus size={16} />}
                onClick={() => setForm(blank)}
              >
                新增账号
              </Button>
            )}
          </div>
          <div className="catalog-caption split">
            <span className="muted small">
              {rules
                ? "复核时可记住开户行、账号和对账单格式。"
                : "本项目各月共享账号簿和格式记忆。"}
            </span>
            <Input
              className="query"
              allowClear
              prefix={<Search size={15} />}
              placeholder={
                rules ? "搜索账号、开户行或格式" : "搜索账号、开户行或备注"
              }
              value={query}
              ref={search}
              aria-label="搜索账号信息"
              onChange={(e) => setQuery(e.target.value)}
            />
          </div>
          <div className="catalog-list">
            {rules
              ? memories.map((r) => (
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
                          {[
                            lookup.get(r.account_id)?.bank,
                            lookup.get(r.account_id)?.account,
                          ]
                            .filter(Boolean)
                            .join(" · ") || "账号已移除"}
                        </b>
                      </div>
                      {hintText(r.hint) && (
                        <small className="break">{hintText(r.hint)}</small>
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
                ))
              : accounts.map((a) => (
                  <div className="catalog-row" key={a.id}>
                    <BookOpen size={17} className="muted" />
                    <div className="catalog-item">
                      <div className="line break">
                        <strong>{a.account}</strong>
                        <span className="muted small">
                          {[a.bank, a.currency].filter(Boolean).join(" · ")}
                        </span>
                      </div>
                      {a.note && <small className="break">{a.note}</small>}
                    </div>
                    {affected(a) > 0 && (
                      <Button
                        type="link"
                        size="small"
                        onClick={() => {
                          setRules(true);
                          setQuery(a.account);
                        }}
                      >
                        {affected(a)} 条记忆
                      </Button>
                    )}
                    <Button
                      type="text"
                      icon={<PencilLine size={15} />}
                      disabled={busy}
                      onClick={() => setForm(a)}
                    >
                      编辑
                    </Button>
                    <Button
                      type="text"
                      danger
                      icon={<Trash2 size={15} />}
                      disabled={busy}
                      onClick={() => remove(a)}
                    >
                      删除
                    </Button>
                  </div>
                ))}
            {(rules ? !memories.length : !accounts.length) && (
              <div className="no-rows">
                {query
                  ? "没有找到匹配项"
                  : rules
                    ? "暂未保存格式记忆"
                    : "还没有维护账号"}
                {query && (
                  <Button type="link" onClick={() => setQuery("")}>
                    清除搜索
                  </Button>
                )}
                {!query && !rules && (
                  <small>可在此手工新增，也可在复核时记住账号。</small>
                )}
              </div>
            )}
          </div>
        </>
      )}
    </Modal>
  );
}
