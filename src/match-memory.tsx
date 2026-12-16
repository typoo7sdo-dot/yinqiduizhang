import { useEffect, useRef, useState } from "react";
import { App, Button, Modal } from "antd";
import { History, RefreshCw, Search } from "lucide-react";
import { api, message } from "./data";
import "./match-memory.css";

type Source = {
  id: string;
  company: string;
  bank: string;
  account: string;
  currency: string;
  month: string;
};
type Rule = Source & {
  enabled: boolean;
  source_bank: string;
  source_account: string;
  layout: string;
  uses: number;
};
type Snapshot = { revision: string; rules: Rule[]; available: Source[] };
type Change =
  | { action: "edit" | "disable" | "enable" | "delete"; rule: Rule }
  | { action: "import" };

const labels = {
  edit: ["编辑匹配记忆", "保存修改", "已更新匹配记忆"],
  disable: ["停用这条匹配记忆？", "确认停用", "已停用匹配记忆"],
  enable: ["启用这条匹配记忆？", "确认启用", "已启用匹配记忆"],
  delete: ["删除这条匹配记忆？", "确认删除", "已删除匹配记忆"],
  import: ["从历史匹配导入", "确认导入", "已导入匹配记忆"],
};

function matches(r: Source | Rule, text: string) {
  const values = [r.company, r.bank, r.account, r.currency, r.month];
  if ("source_bank" in r)
    values.push(r.source_bank, r.source_account, r.layout);
  const source = values.join(" ").toLowerCase();
  return text
    .trim()
    .toLowerCase()
    .split(/\s+/)
    .every((word) => source.includes(word));
}

function MemorySearch({
  value,
  change,
  history = false,
}: {
  value: string;
  change: (v: string) => void;
  history?: boolean;
}) {
  return (
    <label className="search">
      <Search size={16} />
      <input
        type="search"
        value={value}
        onChange={(e) => change(e.target.value)}
        aria-label={history ? "搜索历史匹配" : "搜索匹配记忆"}
        placeholder="子公司、银行、账号、币种或月份"
      />
    </label>
  );
}

export function MatchMemory({ onChanged }: { onChanged: () => void }) {
  const { message: toast } = App.useApp();
  const [data, setData] = useState<Snapshot>();
  const [query, search] = useState("");
  const [status, filter] = useState("");
  const [dialog, show] = useState<Change>();
  const [error, setError] = useState("");
  const [loading, setLoading] = useState(true);
  const [reload, refresh] = useState(0);
  useEffect(() => {
    let active = true;
    setError("");
    setLoading(true);
    api<Snapshot>("match_memory", { payload: { action: "list" } })
      .then((v) => {
        if (active) setData(v);
      })
      .catch((e) => {
        if (active) setError(message(e));
      })
      .finally(() => {
        if (active) setLoading(false);
      });
    return () => {
      active = false;
    };
  }, [reload]);
  const rules = data?.rules ?? [];
  const entries = rules.filter(
    (r) =>
      (!status || (r.enabled ? "enabled" : "disabled") === status) &&
      matches(r, query),
  );
  const activeCount = rules.filter((r) => r.enabled).length;
  const disabled = loading || !!error;
  const available = data?.available.length ?? 0;

  return (
    <section className="matchMemory">
      <div className="heading">
        <div>
          <h1>匹配记忆</h1>
          <p>
            同一项目可跨月复用账户身份，补做往月也能使用。余额和截止日按当月原件核实，缺少账号时由你确认。
          </p>
        </div>
        <Button
          type="primary"
          aria-label="从历史匹配导入"
          icon={<History size={16} />}
          title={
            available
              ? "可导入 " + available + " 条历史匹配"
              : "暂无可导入的历史匹配"
          }
          disabled={disabled || !available}
          onClick={() => show({ action: "import" })}
        >
          从历史匹配导入
        </Button>
      </div>
      <div className="panel">
        <div className="bar">
          <MemorySearch value={query} change={search} />
          <select
            aria-label="匹配记忆状态"
            value={status}
            onChange={(e) => filter(e.target.value)}
          >
            <option value="">全部状态</option>
            <option value="enabled">已启用</option>
            <option value="disabled">已停用</option>
          </select>
          {(query || status) && (
            <Button
              type="link"
              size="small"
              onClick={() => {
                search("");
                filter("");
              }}
            >
              重置
            </Button>
          )}
          <span className="grow" />
          <small>
            {query || status
              ? "显示 " + entries.length + " / " + rules.length + " 条"
              : "已启用 " + activeCount + " 条 · 共 " + rules.length + " 条"}
          </small>
          <Button
            type="text"
            icon={<RefreshCw size={15} />}
            aria-label="刷新匹配记忆"
            title="刷新匹配记忆"
            loading={loading}
            onClick={() => refresh((n) => n + 1)}
          />
        </div>
        {error ? (
          <p className="muted warn" role="alert">
            {error}　
            <Button onClick={() => refresh((n) => n + 1)}>重新读取</Button>
          </p>
        ) : !data ? (
          <p className="muted">正在读取匹配记忆…</p>
        ) : !entries.length ? (
          <div className="muted">
            {rules.length ? (
              "没有符合条件的匹配记忆"
            ) : (
              <>
                <h2>暂无匹配记忆</h2>
                <p>
                  在手工匹配时勾选「记住本次匹配」
                  {available
                    ? "，也可以从历史匹配中导入。"
                    : "，确认后即可在这里查看。"}
                </p>
              </>
            )}
          </div>
        ) : (
          <div className="scroll">
            <table aria-label="匹配记忆列表">
              <thead>
                <tr>
                  <th>子公司 / 币种</th>
                  <th>对账单特征</th>
                  <th>记住的账户</th>
                  <th>匹配依据</th>
                  <th>状态</th>
                  <th>操作</th>
                </tr>
              </thead>
              <tbody>
                {entries.map((r) => (
                  <tr key={r.id} data-rule={r.id}>
                    <td>
                      {r.company}
                      <small>{r.currency}</small>
                    </td>
                    <td>
                      {r.source_account || (
                        <span className="memoryHint">无账号 · 仅推荐</span>
                      )}
                      <small>
                        {[r.source_bank, r.layout]
                          .filter(Boolean)
                          .join(" · ") || "未记录版式"}
                      </small>
                    </td>
                    <td>
                      <strong>{r.account}</strong>
                      <small>{r.bank}</small>
                    </td>
                    <td>
                      {r.month}
                      <small>{r.uses} 条匹配</small>
                    </td>
                    <td>
                      <span
                        className={"tag " + (r.enabled ? "auto" : "excluded")}
                      >
                        {r.enabled ? "已启用" : "已停用"}
                      </span>
                    </td>
                    <td>
                      <div className="actions">
                        <Button
                          type="link"
                          size="small"
                          aria-label="编辑"
                          disabled={disabled}
                          onClick={() => show({ action: "edit", rule: r })}
                        >
                          编辑
                        </Button>
                        <Button
                          type="link"
                          size="small"
                          disabled={disabled}
                          aria-label={r.enabled ? "停用" : "启用"}
                          onClick={() =>
                            show({
                              action: r.enabled ? "disable" : "enable",
                              rule: r,
                            })
                          }
                        >
                          {r.enabled ? "停用" : "启用"}
                        </Button>
                        <Button
                          type="link"
                          size="small"
                          danger
                          aria-label="删除"
                          disabled={disabled}
                          onClick={() => show({ action: "delete", rule: r })}
                        >
                          删除
                        </Button>
                      </div>
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          </div>
        )}
      </div>
      {data && dialog && (
        <MemoryDialog
          data={data}
          change={dialog}
          close={() => show(undefined)}
          done={(next) => {
            setData(next);
            show(undefined);
            toast.success(labels[dialog.action][2]);
            onChanged();
          }}
        />
      )}
    </section>
  );
}

function MemoryDialog({
  data,
  change,
  close,
  done,
}: {
  data: Snapshot;
  change: Change;
  close: () => void;
  done: (value: Snapshot) => void;
}) {
  const rule = change.action === "import" ? undefined : change.rule;
  const { action } = change;
  const [bank, setBank] = useState(rule?.bank ?? "");
  const [account, setAccount] = useState(rule?.account ?? "");
  const [selected, select] = useState(new Set<string>());
  const [query, search] = useState("");
  const [error, setError] = useState("");
  const [saving, save] = useState(false);
  const lock = useRef(false);
  const shown = data.available.filter((s) => matches(s, query));
  const count = shown.filter((s) => selected.has(s.id)).length;
  const [title, ok] = labels[action];
  const invalid =
    action === "import"
      ? !selected.size
      : action === "edit" &&
        (!bank.trim() ||
          !account.trim() ||
          (bank.trim() === rule?.bank && account.trim() === rule.account));
  function check(ids: string[], value: boolean) {
    select((old) => {
      const next = new Set(old);
      for (const id of ids) value ? next.add(id) : next.delete(id);
      return next;
    });
  }
  async function submit() {
    if (lock.current || invalid) return;
    lock.current = true;
    save(true);
    setError("");
    const payload = {
      revision: data.revision,
      action,
      ...(rule ? { id: rule.id } : { ids: Array.from(selected) }),
      ...(action === "edit"
        ? { bank: bank.trim(), account: account.trim() }
        : {}),
    };
    try {
      const result = await api<Snapshot>("match_memory", { payload });
      done(result);
    } catch (e) {
      setError(message(e));
      save(false);
      lock.current = false;
    }
  }
  return (
    <Modal
      open
      centered
      title={title}
      className="memoryDialog"
      width={rule ? 470 : 770}
      okText={ok}
      okButtonProps={{ disabled: invalid, danger: action === "delete" }}
      cancelText="取消"
      cancelButtonProps={{ disabled: saving }}
      closable={!saving}
      maskClosable={false}
      keyboard={!saving}
      onCancel={close}
      confirmLoading={saving}
      onOk={submit}
    >
      {!rule ? (
        <>
          <p>
            选择本项目其他月份可参考的账户。只记住账户身份，每月仍须核对当期余额和截止日期。
          </p>
          <div className="memoryBar">
            <MemorySearch history value={query} change={search} />
            <span className="grow" />
            <small>
              已选 {selected.size} / {data.available.length} 条
              {selected.size > count &&
                `（含筛选外 ${selected.size - count} 条）`}
            </small>
            <Button
              type="link"
              size="small"
              disabled={!selected.size || saving}
              onClick={() => select(new Set())}
            >
              清空选择
            </Button>
          </div>
          <div className="memorySources">
            <table aria-label="可导入的历史匹配">
              <thead>
                <tr>
                  <th>
                    <input
                      type="checkbox"
                      aria-label="全选当前列表"
                      disabled={!shown.length || saving}
                      checked={!!shown.length && count === shown.length}
                      ref={(el) => {
                        if (el)
                          el.indeterminate = count > 0 && count < shown.length;
                      }}
                      onChange={(e) =>
                        check(
                          shown.map((s) => s.id),
                          e.target.checked,
                        )
                      }
                    />
                  </th>
                  <th>月份</th>
                  <th>子公司</th>
                  <th>开户银行</th>
                  <th>本地收付款账号</th>
                  <th>币种</th>
                </tr>
              </thead>
              <tbody>
                {shown.map((s) => (
                  <tr
                    key={s.id}
                    data-source={s.id}
                    aria-selected={selected.has(s.id)}
                  >
                    <td>
                      <input
                        type="checkbox"
                        aria-label={`选择 ${s.month} ${s.company} ${s.account} ${s.currency}`}
                        checked={selected.has(s.id)}
                        disabled={saving}
                        onChange={(e) => check([s.id], e.target.checked)}
                      />
                    </td>
                    <td>{s.month}</td>
                    <td>{s.company}</td>
                    <td>{s.bank}</td>
                    <td>{s.account}</td>
                    <td>{s.currency}</td>
                  </tr>
                ))}
              </tbody>
            </table>
            {!shown.length && <p className="muted">没有符合条件的历史匹配</p>}
          </div>
        </>
      ) : (
        <>
          <div className="memorySummary">
            <strong>
              {rule.company} · {rule.currency}
            </strong>
            <span>
              {rule.bank}　{rule.account}
            </span>
            <small>依据月份　{rule.month}</small>
          </div>
          {action === "edit" ? (
            <>
              <label>
                银行名称
                <input
                  aria-label="银行名称"
                  autoComplete="off"
                  value={bank}
                  maxLength={255}
                  disabled={saving}
                  onChange={(e) => setBank(e.target.value)}
                />
              </label>
              <label>
                本地收付款账号
                <input
                  type="text"
                  aria-label="本地收付款账号"
                  autoComplete="off"
                  value={account}
                  maxLength={255}
                  disabled={saving}
                  onChange={(e) => setAccount(e.target.value)}
                />
              </label>
              <p>
                更正跨月复用的开户行和账号。原件、历史匹配和余额保持不变。
              </p>
            </>
          ) : (
            <p>
              {action === "delete"
                ? "将删除这条记忆，历史匹配和原件仍会保留。" +
                  (rule.enabled ? "如需暂时停用，可取消后选择「停用」。" : "")
                : action === "disable"
                  ? "本项目将停用这条跨月记忆。历史匹配不受影响，之后可重新启用。"
                  : "本项目将重新使用这条跨月记忆。未列账号的对账单仍需人工确认。"}
            </p>
          )}
        </>
      )}
      {error && (
        <p role="alert" className="warn">
          {error}
        </p>
      )}
    </Modal>
  );
}
