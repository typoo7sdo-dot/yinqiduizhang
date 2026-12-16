import { App, Button } from "antd";
import { Row, Task, fields, file, money, originLabel, state } from "../data";
import { pageRange, canChoose, sameIdentity, sameOrigin } from "./model";
function amount(r: Row, index: number) {
  if (r.blanks[index] && !r.amounts[index]) return "留空";
  return r.amounts[index] === "-" ? "横杠" : money(r.amounts[index]);
}

type Props = {
  task: Task;
  current: Row;
  edited: Row;
  peers: Row[];
  compared?: Row;
  show: (peer: Row) => void;
  open: (peer: Row) => void;
  choose: () => void;
};
export function Conflict({
  task,
  current,
  edited,
  peers,
  compared,
  show,
  open,
  choose,
}: Props) {
  const { modal } = App.useApp();
  const peer = peers.find((x) => x.id === compared?.id) ?? peers[0];
  const doc = task.docs[current.source];
  const label = (x: Row) => {
    const d = task.docs[x.source];
    return [
      originLabel(x),
      d.sheets[x.page - 1] || "第 " + pageRange(x) + " 页",
      file(d),
    ].join(" · ");
  };
  const kind = state(current);
  const duplicate = kind === "duplicate";
  const amountChanged = current.amounts.some(
    (v, i) =>
      v !== edited.amounts[i] || !!current.blanks[i] !== !!edited.blanks[i],
  );
  const identityChanged =
    !sameIdentity(edited, current) || !sameOrigin(edited, current);
  const eligible =
    canChoose(task, current, edited, peers) && !(duplicate && amountChanged);
  const count = peers.length + 1;
  const confirm = () =>
    modal.confirm({
      title: duplicate ? "合并这组重复记录？" : "仅保留当前记录？",
      width: 550,
      content: (
        <div className="rvSelection">
          <p>
            {doc.company} · {edited.bank} · {edited.account} · {edited.currency}{" "}
            · {edited.date}
          </p>
          {duplicate && (
            <p>
              只用当前记录对账和导出，余额不会相加。所有原件和操作历史均会保留。
            </p>
          )}
          <strong>选用当前记录</strong>
          <p>
            {label(edited)}
            <br />
            {fields(edited)
              .map((f, i) => f + " " + amount(edited, i))
              .join(" / ")}
          </p>
          <strong>将排除以下 {peers.length} 条记录，可在记录表恢复</strong>
          {peers.map((x) => (
            <p key={x.id}>
              {label(x)}
              <br />
              {x.amounts.map((_, i) => amount(x, i)).join(" / ")}
            </p>
          ))}
        </div>
      ),
      okText: duplicate ? "保留当前并合并" : "选用并排除其余记录",
      cancelText: "继续比较",
      autoFocusButton: "cancel",
      onOk: choose,
    });
  return (
    <div className="rvConflict" data-kind={kind}>
      <strong>
        {identityChanged
          ? "账户、账期或页码已修改，请先确认更正"
          : duplicate
            ? amountChanged
              ? "余额已修改，请重新核对"
              : `${count} 条记录的账户、账期及余额相同`
            : kind === "verify"
              ? `${count} 条记录需要核实归属和金额`
              : current.conflict_kind === "balance"
                ? `${count} 条记录的余额不一致`
                : `同账号、币种出现 ${count} 条记录`}
      </strong>
      <p>当前　{label(current)}</p>
      {peers.length > 1 ? (
        <select
          aria-label="选择对照记录"
          value={peer.id}
          onChange={(e) => show(peers.find((x) => x.id === e.target.value)!)}
        >
          {peers.map((x, index) => (
            <option key={x.id} value={x.id}>
              对照 {index + 1}　{label(x)}
            </option>
          ))}
        </select>
      ) : (
        <p>对照　{label(peer)}</p>
      )}
      {!eligible && (
        <p>
          {task.docs[peer.source].company} · {peer.bank || "银行未明"} ·{" "}
          {peer.currency || "币种未明"} · {peer.date || "日期未明"}
        </p>
      )}
      <table>
        <thead>
          <tr>
            <th>余额</th>
            <th>当前</th>
            <th>对照</th>
          </tr>
        </thead>
        <tbody>
          {fields(edited).map((f, i) => (
            <tr key={f}>
              <td>{f}</td>
              <td>{amount(edited, i)}</td>
              <td>{amount(peer, i)}</td>
            </tr>
          ))}
        </tbody>
      </table>
      <div className="chips">
        {compared?.id !== peer.id && (
          <button onClick={() => show(peer)}>并排查看</button>
        )}
        <button onClick={() => open(peer)}>切换到对照记录</button>
        {eligible && (
          <Button size="small" type="primary" onClick={confirm}>
            {duplicate ? "合并重复记录" : "仅保留当前记录"}
          </Button>
        )}
      </div>
      <p>
        {duplicate
          ? eligible
            ? "核对来源后合并，仅使用当前记录。单独确认不会合并。"
            : "请先核实并确认当前记录，再检查是否需要合并。"
          : eligible
            ? "可纠正账号，或选用一条。单独确认会保留其余记录。"
            : "请逐条核实账号和归属，修正或排除重复记录。"}
        处理前整组暂缓导出。
      </p>
    </div>
  );
}
