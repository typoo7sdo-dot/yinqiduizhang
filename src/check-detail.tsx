import { useState, useEffect } from "react";
import { App, Button } from "antd";
import {
  FileSearch,
  Link2,
  ArrowUpRight,
  Landmark,
  CircleCheck,
  CircleAlert,
  Plus,
  X,
  BookOpen,
} from "lucide-react";
import {
  Task,
  Row,
  api,
  message,
  money,
  ready,
  file,
  titles,
  originLabel,
} from "./data";
import "./check-detail.css";
import { Tag } from "./panels";
import { Check, operations, statuses, passed } from "./workspace";

export function Badge({ item: c }: { item: Check }) {
  return (
    <span
      className={
        "tag " +
        ["auto", "confirmed", "conflict", "pending"][statuses.indexOf(c.status)]
      }
    >
      {c.status}
    </span>
  );
}
const names = [
  "银行已收，企业未收",
  "银行已付，企业未付",
  "企业已收，银行未收",
  "企业已付，银行未付",
];

type DetailProps = {
  task: Task;
  c: Check;
  setTask: (t: Task) => void;
  open: (r: Row) => void;
  append: () => void;
  manualAction?: () => void;
  combinedAction?: () => void;
  proposed?: boolean;
};

export function CheckDetail({
  setEditing,
  exit,
  append,
  manualAction,
  combinedAction,
  proposed,
  c,
  task,
  setTask,
  open,
}: DetailProps & { setEditing: (v: boolean) => void; exit: () => void }) {
  const { message: toast, modal } = App.useApp();
  const [saving, wait] = useState(false);
  const [book, update] = useState(c.journal),
    [items, setItems] = useState(
      c.adjustments.map((v) => (v === "-" ? "" : v)),
    );
  const get = (id: string) => task.rows.find((r) => r.id === id)!;
  const bank = c.banks.length === 1 ? get(c.banks[0]) : undefined,
    form = c.forms.length === 1 ? get(c.forms[0]) : undefined;
  const [proof, setProof] = useState(bank?.journal_evidence || "");
  const [opinion, setOpinion] = useState(bank?.journal_note || "");
  const changes =
    book !== c.journal ||
    proof !== (bank?.journal_evidence || "") ||
    opinion !== (bank?.journal_note || "") ||
    items.some(
      (v, i) => v !== (c.adjustments[i] === "-" ? "" : c.adjustments[i]),
    );

  useEffect(() => {
    setEditing(changes || saving);
    return () => setEditing(false);
  }, [changes, saving, setEditing]);

  function leave(fn: () => void) {
    if (saving) return;
    if (!changes) return fn();
    modal.confirm({
      title: "放弃尚未保存的补录？",
      content: "离开当前账户后，本次修改不会保留。",
      okText: "放弃修改",
      cancelText: "继续编辑",
      onOk: () => {
        setEditing(false);
        fn();
      },
    });
  }

  async function save(r: Row, values: string[]) {
    wait(true);
    try {
      const t = await api<Task>("supplement", {
        id: task.id,
        updated: task.updated,
        record: r.id,
        values,
      });
      setTask(t);
      toast.success("已保存并重新对账");
    } catch (e) {
      toast.error(message(e));
    } finally {
      wait(false);
    }
  }

  const SourceIcon = passed(c) ? CircleCheck : CircleAlert;
  const sources = [...c.banks, ...c.forms];
  const copies = new Map<string, number>();
  for (const x of task.rows) {
    if (x.state === "excluded" && x.duplicate_of)
      copies.set(x.duplicate_of, (copies.get(x.duplicate_of) || 0) + 1);
  }
  return (
    <div className="checkDetail" role="region" aria-label="对账明细">
      <div className="cdHeading">
        <span className="cdEmblem">
          <Landmark size={21} />
        </span>
        <div className="cdIdentity">
          <h2>
            {c.account || "账号待核实"}
            <span>{c.currency || "币种待核实"}</span>
          </h2>
          <p>
            {c.company} · {c.bank || "银行待核实"} · {c.date || "日期待核实"}
          </p>
        </div>
        <Badge item={c} />
        <Button
          type="text"
          aria-label="返回对账列表"
          title="返回对账列表"
          disabled={saving}
          icon={<X size={18} />}
          onClick={() => leave(exit)}
        />
      </div>
      <div className="cdBody">
        <div className="cdMetrics">
          {[
            [
              "企业日记账余额",
              c.journal,
              form
                ? "来自调节表，未独立验账"
                : c.journal_source || "未取得日记账",
            ],
            c.intraday
              ? ["可用余额候选", c.intraday.available, "已按账号配对 · 待确认"]
              : [
                  c.combined_accounts?.length
                    ? "银行余额合计"
                    : "银行对账单余额",
                  c.statement,
                  c.combined_accounts?.length
                    ? "合并 " + c.banks.length + " 户 · 仅本月"
                    : bank
                      ? "银行原始对账单"
                      : c.banks.length
                        ? "对账单待核实"
                        : "未匹配对账单",
                ],
            ["初始差额", c.initial_diff, "企业方 − 银行方"],
          ].map(([label, amount, source]) => (
            <div key={label}>
              {label}
              <strong>{money(amount)}</strong>
              <small>{source}</small>
            </div>
          ))}
        </div>
        <div
          role="status"
          className={
            "notice " +
            (passed(c) ? "good" : c.status === "调节不符" ? "danger" : "")
          }
        >
          <SourceIcon size={17} />
          <span>
            {!passed(c) && <b>{operations[c.next_action]}　</b>}
            {c.reason}
          </span>
        </div>
        <div className="cdTitle">
          <h3>原始单据</h3>
          <small>{sources.length} 条来源</small>
          {combinedAction && (
            <Button
              size="small"
              type={proposed ? "primary" : "default"}
              disabled={saving}
              onClick={() => leave(combinedAction)}
            >
              {c.combined_accounts?.length
                ? "查看合并"
                : proposed
                  ? "核实合并建议"
                  : "合并对账"}
            </Button>
          )}
          {c.intraday && bank && (
            <Button
              size="small"
              type="primary"
              disabled={saving}
              onClick={() => leave(() => open(bank))}
            >
              复核可用余额
            </Button>
          )}
          {manualAction && (
            <Button
              size="small"
              icon={<Link2 size={15} />}
              disabled={saving}
              onClick={() => leave(manualAction)}
            >
              手工匹配
            </Button>
          )}
          {(!c.banks.length || !c.forms.length) && (
            <Button
              type="link"
              icon={<Plus size={15} />}
              size="small"
              disabled={saving}
              onClick={() => leave(append)}
            >
              补充单据
            </Button>
          )}
        </div>
        <div className="cdSources">
          {sources.map((id) => {
            const r = get(id),
              d = task.docs[r.source];
            const sourceInfo = [originLabel(r)];
            if (r.memory_note) sourceInfo.push(r.memory_note);
            if (copies.has(id))
              sourceInfo.push(`同页去重 ${copies.get(id)} 条`);
            if (c.combined_accounts?.length && d.kind === "bank")
              sourceInfo.unshift(r.account || "账号待核实");
            if (r.conflict.length || c.combined_accounts?.length) {
              const balance = r.amounts[d.kind === "bank" ? 0 : 1];
              if (balance)
                sourceInfo.push(
                  (d.kind === "form" ? "银行余额 " : "") +
                    r.currency +
                    " " +
                    money(balance),
                );
            }
            const page =
              d.sheets[r.page - 1] ||
              "第 " +
                r.page +
                (r.end_page > r.page ? "–" + r.end_page : "") +
                " 页";
            return (
              <button
                type="button"
                className="sourceLink"
                key={id}
                disabled={saving}
                onClick={() => leave(() => open(r))}
                title={[file(d), page, ...sourceInfo].join(" · ")}
              >
                {d.kind === "bank" ? (
                  <FileSearch size={19} />
                ) : (
                  <BookOpen size={19} />
                )}
                <span className="cdFilename">
                  <b>
                    {titles[d.kind]} · {page}
                  </b>
                  <small>{file(d)}</small>
                  {(!!c.combined_accounts?.length ||
                    r.conflict.length > 0 ||
                    r.memory_note ||
                    copies.has(id) ||
                    r.id.startsWith("manual:")) && (
                    <small className="cdOrigin">{sourceInfo.join(" · ")}</small>
                  )}
                </span>
                <Tag row={r} />
                <ArrowUpRight size={16} />
              </button>
            );
          })}
        </div>
        {bank && !c.forms.length && (
          <div className="cdManual">
            <div className="cdTitle">
              <h3>补录企业日记账余额</h3>
              {changes && <small className="cdChanged">尚未保存</small>}
            </div>
            <p>
              填写本月日记账的期末余额。缺少调节表且余额不一致时，仍需人工确认。
            </p>
            {ready(bank) ? (
              <div>
                <div className="journalDetails">
                  <input
                    aria-label="日记账来源"
                    value={proof}
                    placeholder="日记账来源，如账簿及页码"
                    onChange={(e) => setProof(e.target.value)}
                    maxLength={200}
                  />
                  <input
                    aria-label="复核意见"
                    value={opinion}
                    placeholder="复核意见，如已核对账期及科目"
                    onChange={(e) => setOpinion(e.target.value)}
                    maxLength={400}
                  />
                </div>
                <form
                  className="cdEntry"
                  onSubmit={(e) => {
                    e.preventDefault();
                    if (book.trim() && !saving)
                      save(bank, [book, proof, opinion]);
                  }}
                >
                  <label>
                    <span>{c.currency}</span>
                    <input
                      aria-label="手工日记账余额"
                      value={book}
                      disabled={saving}
                      placeholder="保留负号，不输入千分位"
                      onChange={(e) => update(e.target.value)}
                    />
                  </label>
                  <Button
                    htmlType="submit"
                    loading={saving}
                    disabled={!book.trim() || !proof.trim() || !opinion.trim()}
                    type="primary"
                  >
                    保存并对账
                  </Button>
                  {c.journal_source && (
                    <Button disabled={saving} onClick={() => save(bank, [""])}>
                      撤销补录
                    </Button>
                  )}
                </form>
              </div>
            ) : (
              <p className="warn">请先核实上方银行对账单。</p>
            )}
          </div>
        )}
        {form && (
          <div className="cdReconcile">
            <div>
              <div className="cdTitle">
                <h3>调节后余额核对</h3>
                <small>{c.currency}</small>
              </div>
              <table>
                <thead>
                  <tr>
                    <th>金额来源</th>
                    <th>企业方</th>
                    <th>银行方</th>
                  </tr>
                </thead>
                <tbody>
                  <tr>
                    <td>调节前表列</td>
                    <td>{money(c.journal)}</td>
                    <td>{money(c.form_bank)}</td>
                  </tr>
                  <tr>
                    <td>调节后表列</td>
                    <td>{money(c.adjusted_book)}</td>
                    <td>{money(c.adjusted_bank)}</td>
                  </tr>
                  <tr>
                    <td>按项目复算</td>
                    <td>{money(c.calc_book)}</td>
                    <td>{money(c.calc_bank)}</td>
                  </tr>
                </tbody>
              </table>
              <div className="cdGap">
                复算后差额<strong>{money(c.final_diff)}</strong>
              </div>
              <p>
                {c.status === "余额一致"
                  ? "原始余额一致，无需调节。表列金额供核查。"
                  : "银行方按原始对账单余额复算。长横线表示缺少数据或尚未计算。"}
              </p>
            </div>
            <div>
              <div className="cdTitle">
                <h3>调节项目</h3>
                {changes ? (
                  <small className="cdChanged">尚未保存</small>
                ) : (
                  c.verified && <small>已人工核实</small>
                )}
              </div>
              <div className="cdItems">
                {items.map((x, i) => (
                  <label key={i}>
                    <span>
                      <b>{["企业 ＋", "企业 −", "银行 ＋", "银行 −"][i]}</b>
                      {names[i]}
                    </span>
                    <input
                      aria-label={names[i]}
                      value={x}
                      disabled={saving || !ready(form)}
                      placeholder={
                        c.adjustments[i] === "-" ? "横杠待确认" : "未确定"
                      }
                      onChange={(e) =>
                        setItems(
                          items.map((old, j) =>
                            i === j ? e.target.value : old,
                          ),
                        )
                      }
                    />
                  </label>
                ))}
              </div>
              <p>加减项均填写非负数。无发生填 0，无法判断时先核对原件。</p>
              {ready(form) ? (
                <Button
                  type="primary"
                  loading={saving}
                  disabled={items.some((v) => !v.trim())}
                  onClick={() => save(form, items)}
                >
                  核实四项并重新对账
                </Button>
              ) : (
                <p className="warn">请先复核调节表，确认原始余额。</p>
              )}
            </div>
          </div>
        )}
        {form && !!c.evidence.length && (
          <details>
            <summary>调节项目依据 · {c.evidence.length} 条</summary>
            {c.evidence.map((v, i) => (
              <p key={i}>{v}</p>
            ))}
          </details>
        )}
        {c.note && (
          <p className="cdNote">
            <b>复核备注　</b>
            {c.note}
          </p>
        )}
      </div>
    </div>
  );
}
