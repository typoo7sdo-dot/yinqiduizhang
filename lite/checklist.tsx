import { App, Button, Modal } from "antd";
import { ListChecks, Undo2 } from "lucide-react";
import { useState } from "react";
import {
  AccountTable,
  Delivery,
  matches,
  useAccountFilters,
  useSelection,
} from "./account-table";
import { monthLabel, type Snapshot } from "./model";
import type { Desk } from "./use-desk";

type Props = { data: Snapshot; desk: Desk };

export function due(data: Snapshot) {
  const expected = data.receipts.filter((item) => item.expected);
  const missing = expected.filter((item) => !item.received);
  return {
    expected: expected.length,
    received: expected.length - missing.length,
    missing: missing.length,
    pending: expected.filter((item) => item.pending).length,
  };
}

export function CollectionBar({ data, desk }: Props) {
  const [editing, edit] = useState(false);
  const { expected, received, missing, pending } = due(data);
  return (
    <div className="collection-bar split">
      <div className="line">
        <span>
          本月应收 <strong>{expected}</strong> 户
        </span>
        <span>
          已收到 <strong>{received}</strong> 户
        </span>
        <span className={missing ? "missing" : ""}>
          未收到 <strong>{missing}</strong> 户
        </span>
        <span title="应收范围内有异常的账户，按户去重">
          待复核 <strong>{pending}</strong> 户
        </span>
      </div>
      <Button
        type="link"
        icon={<ListChecks size={16} />}
        onClick={() => edit(true)}
        disabled={!!desk.busy}
      >
        应收清单
      </Button>
      {editing && (
        <Checklist data={data} desk={desk} close={() => edit(false)} />
      )}
    </div>
  );
}

export function MissingAccounts({
  data,
  query,
}: {
  data: Snapshot;
  query: string;
}) {
  const missing = new Map(
    data.receipts
      .filter((r) => r.expected && !r.received)
      .map((r) => [r.account_id, r]),
  );
  const accounts = data.accounts.filter(
    (a) => missing.has(a.id) && matches(a, query),
  );
  return (
    <AccountTable
      title="未收到对账单的账户"
      captions={["收件状态", "月末状态 / 原因"]}
      accounts={accounts}
      cells={(a) => <Delivery receipt={missing.get(a.id)} />}
      empty={query ? "没有匹配的账户" : "清单内账户均已收到对账单"}
    />
  );
}

function Checklist({ data, desk, close }: Props & { close: () => void }) {
  const { message, modal } = App.useApp();
  const { filtered, filters } = useAccountFilters(data.accounts);
  const lookup = new Map(data.receipts.map((r) => [r.account_id, r]));
  const selection = useSelection(
    data.receipts.filter((r) => r.expected).map((r) => r.account_id),
  );
  const dirty = data.accounts.some(
    (a) => !!lookup.get(a.id)?.expected !== selection.ids.has(a.id),
  );
  const closed = data.accounts.filter(
    (a) => a.closed && selection.ids.has(a.id) && !lookup.get(a.id)?.expected,
  );
  const selected = data.receipts.filter(
    (r) => r.received && selection.ids.has(r.account_id),
  ).length;
  const busy = !!desk.busy;
  async function save() {
    if (
      closed.length &&
      !(await modal.confirm({
        title: "将已销户账户列为本月应收？",
        content:
          "新勾选的 " +
          closed.length +
          " 个已销户账户仅在本月计入应收，账户状态保持不变。",
        okText: "确认计入",
        cancelText: "返回核对",
      }))
    )
      return;
    if (await desk.apply({ action: "scope", ids: [...selection.ids] })) {
      void message.success("本月应收清单已保存");
      close();
    }
  }
  async function cancel() {
    if (
      !dirty ||
      (await modal.confirm({
        title: "放弃本月应收清单的修改？",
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
      width={1100}
      title={monthLabel(data.month) + " · 应收清单"}
      className="register"
      onCancel={cancel}
      maskClosable={false}
      keyboard={!busy}
      closable={!busy}
      footer={
        <div className="split">
          <span className="muted">
            应收 {selection.ids.size} 户　已收到 {selected} 户　未收到{" "}
            {selection.ids.size - selected} 户
          </span>
          <div className="actions">
            <Button onClick={cancel} disabled={busy}>
              取消
            </Button>
            <Button type="primary" onClick={save} loading={busy}>
              保存本月清单
            </Button>
          </div>
        </div>
      }
    >
      <p className="muted">
        勾选本月应收到对账单的账户。已有月份的清单独立保存，新建月份沿用之前最近一个月的选择并跳过已销户账户。
      </p>
      <div className="split catalog-caption">
        {filters}
        <Button
          type="text"
          disabled={busy}
          icon={<Undo2 size={16} />}
          onClick={() => {
            selection.reset();
            selection.toggle(
              data.accounts.filter((a) => !a.closed),
              true,
            );
          }}
        >
          全选正常账户
        </Button>
      </div>
      <AccountTable
        title="本月应收清单"
        accounts={filtered}
        selection={selection}
        captions={["收件状态", "月末状态 / 原因"]}
        cells={(a) => <Delivery receipt={lookup.get(a.id)} />}
        empty={
          data.accounts.length
            ? "没有匹配的账户"
            : "请先添加账户或导入银行对账单"
        }
      />
    </Modal>
  );
}
