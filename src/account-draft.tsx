import { Button } from "antd";
import { FileSearch, ClipboardCheck } from "lucide-react";
import type { Account, Suggestion } from "./scope";

type Props = {
  rows: Suggestion[];
  eligible: string[];
  initial: boolean;
  locked: boolean;
  busy: boolean;
  open: (id: string) => void;
  edit: (a: Account) => void;
  save: (payload: Record<string, unknown>) => Promise<void>;
  adopt: () => void;
};

export function AccountDraft({
  rows,
  eligible,
  initial,
  locked,
  busy,
  open,
  edit,
  save,
  adopt,
}: Props) {
  return (
    <div className="autoRegister">
      <div className="draftIntro">
        <ClipboardCheck size={18} />
        <span>
          {locked
            ? "核定后发现了清单外的账户。如需纳入，请先更正范围。"
            : initial
              ? "核定时将纳入 " +
                eligible.length +
                " 户。暂缓和待复核的账户不会自动纳入。"
              : "新发现的账户需确认后才会加入本月清单。"}
        </span>
        {!locked && !initial && eligible.length > 0 && (
          <Button size="small" disabled={busy} onClick={adopt}>
            纳入可确认的 {eligible.length} 户
          </Button>
        )}
      </div>
      {rows.length ? (
        <div className="scroll">
          <table className="records">
            <thead>
              <tr>
                <th>子公司 / 银行</th>
                <th>本地账号</th>
                <th>币种</th>
                <th>资料来源</th>
                <th>核实状态</th>
                <th>操作</th>
              </tr>
            </thead>
            <tbody>
              {rows.map(
                ({
                  account: a,
                  statements,
                  forms,
                  record,
                  warning,
                  deferred,
                }) => (
                  <tr key={a.id} className="draftRow">
                    <td>
                      {a.company}
                      <small>{a.bank}</small>
                    </td>
                    <td className="draftNumber">{a.account}</td>
                    <td>{a.currency}</td>
                    <td>
                      {[statements ? "对账单" : "", forms ? "调节表" : ""]
                        .filter(Boolean)
                        .join(" · ")}
                    </td>
                    <td>
                      <span
                        className={
                          "tag " +
                          (deferred ? "excluded" : warning ? "pending" : "auto")
                        }
                      >
                        {deferred
                          ? "已暂缓"
                          : warning || (initial ? "待核定" : "待确认")}
                      </span>
                    </td>
                    <td>
                      <div className="draftActions">
                        <button
                          className="inlineLink"
                          disabled={busy}
                          onClick={() => open(record)}
                        >
                          <FileSearch size={14} />
                          原件
                        </button>
                        {!locked &&
                          !deferred &&
                          (warning || initial ? (
                            <button
                              className="inlineLink"
                              disabled={busy}
                              onClick={() =>
                                edit({
                                  ...a,
                                  id: "",
                                  source: warning ? "" : "本月原件",
                                })
                              }
                            >
                              {warning ? "手工核实" : "补充日期"}
                            </button>
                          ) : (
                            <button
                              className="inlineLink"
                              disabled={busy}
                              onClick={() => save({ op: "adopt", ids: [a.id] })}
                            >
                              纳入
                            </button>
                          ))}
                        {!locked && (
                          <button
                            className="inlineLink draftHold"
                            disabled={busy}
                            onClick={() =>
                              save({
                                op: "defer",
                                id: a.id,
                                deferred: !deferred,
                              })
                            }
                          >
                            {deferred ? "恢复" : "暂缓"}
                          </button>
                        )}
                      </div>
                    </td>
                  </tr>
                ),
              )}
            </tbody>
          </table>
        </div>
      ) : (
        <p className="scopeEmpty">没有符合条件的账户</p>
      )}
    </div>
  );
}
