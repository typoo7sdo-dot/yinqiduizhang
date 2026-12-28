import { useState } from "react";
import { App, Input, Modal, Switch } from "antd";
import { type Account, type Snapshot } from "./model";
import type { Desk } from "./use-desk";

export const blank: Account = {
  id: "",
  bank: "",
  account: "",
  currency: "",
  company: "",
  short_name: "",
  closed: false,
  source: "",
  note: "",
  first_month: "",
  last_month: "",
};

type Props = {
  data: Snapshot;
  desk: Desk;
  original: Account;
  batch?: Set<string>;
  close: (saved?: boolean) => void;
};

export function AccountEditor({ data, desk, original, batch, close }: Props) {
  const { modal, message } = App.useApp();
  const [form, set] = useState(original);
  const originalAliases = (original.aliases || []).join("\n");
  const [aliases, setAliases] = useState(originalAliases);
  const creating = !batch && !original.id;
  const busy = !!desk.busy;
  const affected = data.rules.filter(
    (r) => r.account_id === original.id,
  ).length;
  const identityChanged =
    !!original.id &&
    (original.account !== form.account.trim() ||
      aliases !== originalAliases ||
      original.currency !== form.currency.trim());
  const valid = batch
    ? form.company.trim()
    : form.account.trim() &&
      (original.id || (form.bank.trim() && form.currency.length === 3));
  async function save() {
    if (busy || !valid) return;
    const others = aliases
      .split(/[\n;,，；]+/)
      .map((v) => v.trim())
      .filter(Boolean);
    const normalized = [form.account, ...others].map((v) =>
      v.toUpperCase().replace(/\s/g, ""),
    );
    if (!batch && new Set(normalized).size !== normalized.length) {
      void message.warning("请去掉与银行账号或其他账号重复的号码。");
      return;
    }
    if (
      identityChanged &&
      affected &&
      !(await modal.confirm({
        title: "修改账户标识并清除关联记忆？",
        content: "将清除 " + affected + " 条格式记忆，保留已确认的对账单。",
        okText: "确认修改",
        cancelText: "继续编辑",
      }))
    )
      return;
    const company = form.company.trim(),
      short_name = form.short_name.trim();
    if (
      batch &&
      data.accounts.some(
        (a) =>
          batch.has(a.id) &&
          ((a.company && a.company !== company) ||
            (a.short_name && a.short_name !== short_name)),
      ) &&
      !(await modal.confirm({
        title: "覆盖所选账户中已有的单位信息？",
        content: (
          <div className="break">
            共 {batch.size} 户。将统一填写为「{company}」，
            {short_name ? "简称「" + short_name + "」。" : "同时清空简称。"}
          </div>
        ),
        okText: "确认更新",
        cancelText: "继续编辑",
      }))
    )
      return;
    const ok = await desk.apply(
      batch
        ? { action: "company", ids: [...batch], company, short_name }
        : {
            action: "account",
            ...form,
            bank: form.bank.trim(),
            account: form.account.trim(),
            aliases: others,
            company,
            short_name,
            note: form.note.trim(),
          },
    );
    if (ok) {
      void message.success(
        batch
          ? "已更新 " + batch.size + " 户的单位信息"
          : creating
            ? "已新增账户"
            : "账户已更新",
      );
      close(true);
    }
  }
  async function cancel() {
    if (
      (JSON.stringify(form) === JSON.stringify(original) &&
        aliases === originalAliases) ||
      (await modal.confirm({
        title: "放弃未保存的修改？",
        okText: "放弃修改",
        cancelText: "继续编辑",
      }))
    )
      close();
  }
  return (
    <Modal
      open
      centered
      width={560}
      title={
        batch
          ? "批量填写单位 · " + batch.size + " 户"
          : creating
            ? "新增账户"
            : "编辑账户"
      }
      keyboard={!busy}
      closable={!busy}
      onCancel={cancel}
      maskClosable={false}
      cancelButtonProps={{ disabled: busy }}
      confirmLoading={busy}
      okText={batch ? "保存单位" : "保存账户"}
      okButtonProps={{
        htmlType: "submit",
        form: "account-editor",
        disabled: !valid,
      }}
    >
      <form
        id="account-editor"
        className="account-edit"
        onSubmit={(e) => {
          e.preventDefault();
          void save();
        }}
      >
        {!batch && (
          <>
            <label htmlFor="acct">银行账号</label>
            <Input
              autoFocus
              required
              autoComplete="off"
              id="acct"
              value={form.account}
              maxLength={80}
              placeholder="输入完整账号，保留前导零"
              onChange={(e) => set({ ...form, account: e.target.value })}
            />
            <details
              className="aliases-list"
              open={!!original.aliases?.length || undefined}
            >
              <summary>其他账号、清算号或 IBAN</summary>
              <Input.TextArea
                aria-label="其他账号"
                autoComplete="off"
                value={aliases}
                autoSize={{ minRows: 2, maxRows: 4 }}
                placeholder="每行填写一个完整号码，保留前导零"
                onChange={(e) => setAliases(e.target.value)}
              />
              <small>
                仅填写同一账户的其他号码，用于匹配原件。导出使用上方银行账号。
              </small>
            </details>
            <div className="field-pair">
              <div>
                <label htmlFor="bank">开户行</label>
                <Input
                  required={creating}
                  id="bank"
                  maxLength={100}
                  value={form.bank}
                  placeholder="如 ECOBANK"
                  onChange={(e) => set({ ...form, bank: e.target.value })}
                />
              </div>
              <div>
                <label htmlFor="currency">币种</label>
                <Input
                  required={creating}
                  id="currency"
                  pattern="[A-Za-z]{3}"
                  maxLength={3}
                  value={form.currency}
                  placeholder="如 USD"
                  onChange={(e) =>
                    set({ ...form, currency: e.target.value.toUpperCase() })
                  }
                />
              </div>
            </div>
          </>
        )}
        <div className="field-pair">
          <div>
            <label htmlFor="company">开户单位</label>
            <Input
              required={!!batch}
              autoFocus={!!batch}
              id="company"
              maxLength={200}
              value={form.company}
              placeholder={
                batch ? "开户公司正式名称" : "开户公司正式名称，可稍后补全"
              }
              onChange={(e) => set({ ...form, company: e.target.value })}
            />
          </div>
          <div>
            <label htmlFor="short-name">单位简称</label>
            <Input
              id="short-name"
              maxLength={80}
              value={form.short_name}
              placeholder="选填"
              onChange={(e) => set({ ...form, short_name: e.target.value })}
            />
          </div>
        </div>
        {!batch && original.folder_hint && !original.company && (
          <p className="muted break">
            原件文件夹「{original.folder_hint}」，请核实开户单位全称。
          </p>
        )}
        {batch ? (
          <p className="muted">
            将同时更新所选账户的单位和简称。留空将清除原简称。
          </p>
        ) : (
          <>
            <label htmlFor="note">备注</label>
            <Input
              id="note"
              maxLength={250}
              value={form.note}
              placeholder="选填，如结算户"
              onChange={(e) => set({ ...form, note: e.target.value })}
            />
            <div className="line">
              <label htmlFor="closed">已销户</label>
              <Switch
                id="closed"
                checked={form.closed}
                onChange={(closed) => set({ ...form, closed })}
              />
            </div>
            <p className="muted">
              已销户账户保留历史资料和格式记忆，新建月份默认不计入应收。
            </p>
            {!!original.id && (
              <p
                className={identityChanged && affected ? "attention" : "muted"}
              >
                修改开户行显示名会保留记忆。修改账号、其他账号或币种会清除关联记忆，已确认记录保持原样。
              </p>
            )}
          </>
        )}
      </form>
    </Modal>
  );
}
