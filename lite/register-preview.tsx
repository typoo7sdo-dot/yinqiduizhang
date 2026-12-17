import { useState } from "react";
import { App, Checkbox, Modal } from "antd";
import { type RegisterPreview, type ImportLine, type Account } from "./model";
import type { Desk } from "./use-desk";

const kinds = {
  new: "新增",
  fill: "补充",
  duplicate: "重复",
  conflict: "冲突",
  invalid: "无效",
};
const safe = (line: ImportLine) => line.kind === "new" || line.kind === "fill";

function Summary({ account: a }: { account: Account }) {
  return (
    <div className="break">
      <div>
        {[a.company || "待补单位", a.short_name, a.closed ? "已销户" : "正常"]
          .filter(Boolean)
          .join(" · ")}
      </div>
      <small>
        {[a.bank, a.account, a.currency, a.note].filter(Boolean).join(" · ")}
      </small>
    </div>
  );
}

type Props = {
  desk: Desk;
  preview: RegisterPreview;
  close: (saved?: boolean) => void;
};

export function PreviewRegister({ desk, preview, close }: Props) {
  const { message, modal } = App.useApp();
  const safeLines = preview.lines.filter(safe).map((l) => l.line);
  const [selected, select] = useState(() => new Set(safeLines));
  const conflicts = preview.lines.filter(
    (l) => l.kind === "conflict" && selected.has(l.line),
  ).length;
  const busy = !!desk.busy;
  async function commit() {
    if (
      conflicts &&
      !(await modal.confirm({
        title: "确认更新 " + conflicts + " 个有冲突的账户？",
        content:
          "已勾选的冲突行将按预览中的新值覆盖台账。请核对单位名称、备注和销户状态。",
        okText: "确认覆盖",
        cancelText: "返回核对",
      }))
    )
      return;
    if (await desk.commitRegister(preview.token, [...selected])) {
      void message.success("已导入 " + selected.size + " 个账户");
      close(true);
    }
  }
  return (
    <Modal
      open
      centered
      title="核对导入内容"
      width={1050}
      className="register"
      onCancel={() => close()}
      keyboard={!busy}
      maskClosable={false}
      closable={!busy}
      okText={"导入所选 " + selected.size + " 行"}
      confirmLoading={busy}
      cancelButtonProps={{ disabled: busy }}
      okButtonProps={{ disabled: !selected.size }}
      onOk={commit}
    >
      <p className="break">{preview.file}</p>
      <div className="split catalog-caption">
        <div className="line">
          {Object.entries(kinds).map(([key, label]) => (
            <span key={key}>
              {label} {preview.lines.filter((l) => l.kind === key).length}
            </span>
          ))}
        </div>
        <Checkbox
          checked={
            !!safeLines.length && safeLines.every((line) => selected.has(line))
          }
          disabled={!safeLines.length}
          onChange={(e) => {
            const next = new Set(selected);
            for (const n of safeLines)
              e.target.checked ? next.add(n) : next.delete(n);
            select(next);
          }}
        >
          全选新增与补充
        </Checkbox>
      </div>
      <div className="account-scroll" tabIndex={0}>
        <table className="account-table preview-table" aria-label="导入预览">
          <thead>
            <tr>
              {["选择", "行号", "处理", "当前台账", "导入后", "原因"].map(
                (h) => (
                  <th key={h} scope="col">
                    {h}
                  </th>
                ),
              )}
            </tr>
          </thead>
          <tbody>
            {preview.lines.map((l) => {
              const allowed = safe(l) || (l.kind === "conflict" && !!l.current);
              return (
                <tr key={l.line} aria-selected={selected.has(l.line)}>
                  <td>
                    <Checkbox
                      disabled={!allowed || busy}
                      aria-label={"导入第 " + l.line + " 行"}
                      checked={selected.has(l.line)}
                      onChange={(e) => {
                        const next = new Set(selected);
                        if (e.target.checked) next.add(l.line);
                        else next.delete(l.line);
                        select(next);
                      }}
                    />
                  </td>
                  <td>{l.line}</td>
                  <td
                    className={
                      l.kind === "conflict" || l.kind === "invalid"
                        ? "missing"
                        : ""
                    }
                  >
                    {kinds[l.kind]}
                  </td>
                  <td>{l.current ? <Summary account={l.current} /> : "—"}</td>
                  <td>
                    {l.kind === "invalid" ? (
                      "—"
                    ) : (
                      <Summary account={l.account} />
                    )}
                  </td>
                  <td>{l.reason}</td>
                </tr>
              );
            })}
          </tbody>
        </table>
        {!preview.lines.length && (
          <div className="no-rows">没有可导入的账户</div>
        )}
      </div>
      <p className="muted">
        默认只勾选新增和可补全的账户。请逐条核实冲突行，再决定是否覆盖。
      </p>
    </Modal>
  );
}
