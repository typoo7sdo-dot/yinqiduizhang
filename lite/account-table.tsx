import { Checkbox, Input, Select } from "antd";
import { Search } from "lucide-react";
import { useState, type ReactNode } from "react";
import { includesQuery, type Account, type Collection } from "./model";

export type Selection = {
  ids: Set<string>;
  toggle: (accounts: Account[], on: boolean) => void;
  reset: () => void;
};

export function useSelection(initial: string[] = []): Selection {
  const [ids, set] = useState(() => new Set(initial));
  return {
    ids,
    toggle: (accounts, on) =>
      set((previous) => {
        const next = new Set(previous);
        for (const a of accounts) {
          if (on) next.add(a.id);
          else next.delete(a.id);
        }
        return next;
      }),
    reset: () => set(new Set()),
  };
}

export function matches(a: Account, query: string) {
  return includesQuery(
    query,
    a.short_name,
    a.company,
    a.bank,
    a.account,
    a.currency,
    a.note,
    ...(a.aliases || []),
  );
}

export function useAccountFilters(accounts: Account[]) {
  const [query, search] = useState("");
  const [status, select] = useState<string>();
  const [currency, setCurrency] = useState<string>();
  const [bank, setBank] = useState<string>();
  const choices = (key: "currency" | "bank") =>
    [...new Set(accounts.map((a) => a[key]).filter(Boolean))]
      .sort()
      .map((value) => ({ value, label: value }));
  const filtered = accounts.filter(
    (a) =>
      matches(a, query) &&
      (!bank || bank === a.bank) &&
      (!currency || currency === a.currency) &&
      (!status ||
        (status === "unit"
          ? !a.company
          : status === "closed"
            ? a.closed
            : !a.closed)),
  );
  const filters = (
    <div className="actions register-filters">
      <Input
        className="query"
        allowClear
        prefix={<Search size={16} />}
        aria-label="搜索账户"
        value={query}
        onChange={(e) => search(e.target.value)}
        placeholder="搜索单位、账号、IBAN 或备注"
      />
      <Select
        showSearch
        allowClear
        aria-label="筛选开户行"
        placeholder="开户行"
        options={choices("bank")}
        value={bank}
        onChange={setBank}
        popupMatchSelectWidth={260}
        className="bank-filter"
      />
      <Select
        allowClear
        aria-label="筛选币种"
        placeholder="币种"
        options={choices("currency")}
        value={currency}
        onChange={setCurrency}
      />
      <Select
        allowClear
        aria-label="筛选账户状态"
        placeholder="账户状态"
        value={status}
        onChange={select}
        options={[
          { value: "active", label: "正常" },
          { value: "closed", label: "已销户" },
          { value: "unit", label: "待补单位" },
        ]}
      />
    </div>
  );
  const resetFilters = () => {
    search("");
    select(undefined);
    setCurrency(undefined);
    setBank(undefined);
  };
  return { filtered, filters, resetFilters };
}

type Props = {
  accounts: Account[];
  selection?: Selection;
  title: string;
  captions: string[];
  cells: (a: Account) => ReactNode;
  empty: string;
};

export function AccountTable({
  accounts,
  selection,
  title,
  captions,
  cells,
  empty,
}: Props) {
  const count = selection
    ? accounts.filter((a) => selection.ids.has(a.id)).length
    : 0;
  return (
    <div className="account-scroll" tabIndex={0}>
      <table className="account-table" aria-label={title}>
        <thead>
          <tr>
            {selection && (
              <th scope="col" className="check-cell">
                <Checkbox
                  aria-label="全选当前筛选结果"
                  disabled={!accounts.length}
                  checked={!!count && count === accounts.length}
                  indeterminate={!!count && count !== accounts.length}
                  onChange={(e) => selection.toggle(accounts, e.target.checked)}
                />
              </th>
            )}
            <th scope="col">开户单位</th>
            <th scope="col">开户行</th>
            <th scope="col">银行账号</th>
            <th scope="col">币种</th>
            {captions.map((c) => (
              <th scope="col" key={c}>
                {c}
              </th>
            ))}
          </tr>
        </thead>
        <tbody>
          {accounts.map((a) => (
            <tr key={a.id} aria-selected={selection?.ids.has(a.id)}>
              {selection && (
                <td className="check-cell">
                  <Checkbox
                    aria-label={["选择", a.bank, a.account, a.currency].join(
                      " ",
                    )}
                    checked={selection.ids.has(a.id)}
                    onChange={(e) => selection.toggle([a], e.target.checked)}
                  />
                </td>
              )}
              <td>
                {a.company || <span className="missing">待补单位</span>}
                {a.short_name && <small>{a.short_name}</small>}
              </td>
              <td>{a.bank || <span className="missing">待补开户行</span>}</td>
              <td>
                <strong className="acct-cell">{a.account}</strong>
                {!!a.aliases?.length && (
                  <details className="aliases-list">
                    <summary>其他账号 · {a.aliases.length}</summary>
                    {a.aliases.map((id) => (
                      <small key={id}>{id}</small>
                    ))}
                  </details>
                )}
                {a.closed && <small>已销户</small>}
              </td>
              <td>{a.currency || "—"}</td>
              {cells(a)}
            </tr>
          ))}
        </tbody>
      </table>
      {!accounts.length && <div className="no-rows">{empty}</div>}
    </div>
  );
}

export function Delivery({ receipt }: { receipt?: Collection }) {
  return (
    <>
      <td>
        {receipt?.received ? (
          <span className="status ready">已收到</span>
        ) : (
          <span className={receipt?.expected ? "missing" : "muted"}>
            未收到
          </span>
        )}
        {receipt?.pending && <small className="missing">待复核</small>}
      </td>
      <td>
        {receipt?.month_end && (
          <div
            className={
              /待|缺|不连续|冲突/.test(receipt.month_end) ? "missing" : ""
            }
          >
            {receipt.month_end}
          </div>
        )}
        {receipt?.reason && receipt.reason !== receipt.month_end ? (
          <small>{receipt.reason}</small>
        ) : (
          !receipt?.month_end && "—"
        )}
      </td>
    </>
  );
}
