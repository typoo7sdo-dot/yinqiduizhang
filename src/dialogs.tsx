import { useState } from "react";
import { App, Button, Modal } from "antd";
import {
  ChevronRight,
  Files,
  FolderOpen,
  Sheet,
  Scale,
  ExternalLink,
} from "lucide-react";
import {
  Task,
  Doc,
  previousMonth,
  revision,
  api,
  message,
  candidates,
  hasSourceIssues,
  pendingFiles,
  file,
} from "./data";
import { Snapshot, outstanding } from "./workspace";
import type { ImportMode } from "./use-task";

export function NewMonth({
  busy,
  close,
  create,
  existing,
}: {
  busy: boolean;
  close: () => void;
  create: (month: string) => void;
  existing: string[];
}) {
  const [month, setMonth] = useState(previousMonth());
  const present = existing.includes(month);
  return (
    <Modal
      title="新建月份"
      open
      width={430}
      onCancel={() => !busy && close()}
      okText={present ? "打开已有月份" : "创建月份"}
      confirmLoading={busy}
      okButtonProps={{ disabled: !month }}
      onOk={() => create(month)}
    >
      <label className="monthField">
        对账月份
        <input
          type="month"
          aria-label="对账月份"
          value={month}
          min="1900-01"
          max="9999-12"
          onChange={(e) => setMonth(e.target.value)}
        />
      </label>
      <p className="dialogHint">
        {present
          ? "该月份已创建，将继续原来的对账进度。"
          : "自动建立当月的单据、台账和导出目录。"}
      </p>
    </Modal>
  );
}

export function ImportDialog({
  busy,
  close,
  choose,
}: {
  busy: boolean;
  close: () => void;
  choose: (mode: ImportMode) => void;
}) {
  return (
    <Modal
      title="导入资料"
      open
      footer={null}
      onCancel={() => !busy && close()}
      width={480}
    >
      <button
        className="choice"
        disabled={busy}
        onClick={() => choose("folder")}
      >
        <FolderOpen />
        <div>
          导入文件夹<small>可同时包含银行对账单和余额调节表</small>
        </div>
        <ChevronRight />
      </button>
      <button
        className="choice"
        disabled={busy}
        onClick={() => choose("files")}
      >
        <Files />
        <div>
          选择文件<small>支持多选 PDF、扫描件和 Excel</small>
        </div>
        <ChevronRight />
      </button>
      {busy && <p role="status">正在检查资料…</p>}
    </Modal>
  );
}
// A filename only collides within the same company's document folder.
// Re-evaluate when the operator corrects the company or document type.
function importNamesakes(existing: Doc[], incoming: Doc[]) {
  const key = (d: Doc) =>
    JSON.stringify([d.company.trim(), d.kind, file(d)]).toLowerCase();
  const hashes = new Map<string, string>();
  const collisions = new Set<string>();
  for (const d of [...existing, ...incoming]) {
    if (!d.selected || !d.hash || !d.company.trim()) continue;
    const name = key(d);
    if (hashes.has(name) && hashes.get(name) !== d.hash) collisions.add(name);
    hashes.set(name, d.hash);
  }
  return new Set(incoming.filter((d) => d.selected && collisions.has(key(d))));
}

export function AppendDialog({
  initial,
  task,
  close,
  submit,
  busy,
}: {
  initial: Doc[];
  task: Task;
  close: () => void;
  submit: (incoming: Doc[], reopen: boolean) => void;
  busy: boolean;
}) {
  const [docs, change] = useState(initial);
  const [reopen, ack] = useState(false);
  const [keepVersions, confirmVersions] = useState(false);
  const namesakes = importNamesakes(task.docs, docs);
  const closed = !!task.closing?.closed;
  const edit = (i: number, values: Partial<Doc>) => {
    confirmVersions(false);
    change(docs.map((d, j) => (i === j ? { ...d, ...values } : d)));
  };
  const selected = docs.filter((d) => d.selected);
  return (
    <Modal
      title={"确认导入资料　·　" + task.month}
      width={790}
      open
      centered
      okText="加入并识别"
      confirmLoading={busy}
      okButtonProps={{
        disabled:
          (closed && !reopen) ||
          (namesakes.size > 0 && !keepVersions) ||
          !selected.length ||
          selected.some((d) => !d.company.trim()),
      }}
      onOk={() => submit(docs, reopen)}
      onCancel={() => !busy && close()}
    >
      <p className="dialogHint">
        请核对所属子公司和单据类型，确认后归档至当月目录。重复原件会自动跳过。
      </p>
      <div
        className="scroll"
        style={{
          maxHeight: namesakes.size
            ? "calc(100vh - 375px)"
            : "calc(100vh - 320px)",
        }}
      >
        <table>
          <thead>
            <tr>
              <th>加入</th>
              <th>文件</th>
              <th>子公司</th>
              <th>类型</th>
            </tr>
          </thead>
          <tbody>
            {docs.map((d, i) => (
              <tr key={i}>
                <td>
                  <input
                    type="checkbox"
                    aria-label={"加入" + file(d)}
                    disabled={busy || !initial[i].selected}
                    checked={d.selected}
                    onChange={(e) => edit(i, { selected: e.target.checked })}
                  />
                </td>
                <td title={d.path}>
                  <span className="filename" style={{ maxWidth: 218 }}>
                    {file(d)}
                  </span>
                  {d.error && <small className="warn">{d.error}</small>}
                  {namesakes.has(d) && (
                    <small className="warn" style={{ display: "block" }}>
                      文件同名，内容不同
                    </small>
                  )}
                </td>
                <td>
                  <input
                    aria-label="导入子公司"
                    className="short"
                    value={d.company}
                    disabled={busy || !d.selected}
                    onChange={(e) => edit(i, { company: e.target.value })}
                  />
                </td>
                <td>
                  <select
                    aria-label="导入单据类型"
                    disabled={busy || !d.selected}
                    value={d.kind}
                    onChange={(e) =>
                      edit(i, { kind: e.target.value as Doc["kind"] })
                    }
                  >
                    <option value="bank">银行对账单</option>
                    <option value="form">余额调节表</option>
                  </select>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
      </div>
      <p className="dialogHint">
        将加入 {selected.length} 份，跳过 {docs.length - selected.length} 份。
      </p>
      {namesakes.size > 0 && (
        <label className="ack">
          <input
            type="checkbox"
            disabled={busy}
            checked={keepVersions}
            onChange={(e) => confirmVersions(e.target.checked)}
          />{" "}
          已核实 {namesakes.size} 份同名资料，保留不同版本
        </label>
      )}
      {closed && (
        <label className="ack">
          <input
            type="checkbox"
            aria-label="重开本月核对"
            disabled={busy}
            checked={reopen}
            onChange={(e) => ack(e.target.checked)}
          />{" "}
          重开本月核对并保留原月结版本
        </label>
      )}
    </Modal>
  );
}

export function ExportDialog({
  task,
  snapshot,
  close,
  files,
}: {
  task: Task;
  snapshot: Snapshot;
  close: () => void;
  files: () => void;
}) {
  const { message: toast, modal } = App.useApp();
  const [saving, wait] = useState("");
  const [ack, accept] = useState(false);
  const { checks, export: info } = snapshot;
  const waiting = pendingFiles(task).length;
  const todo = candidates(task).filter(
    (r) => !task.docs[r.source].pending_replace,
  ).length;
  const partial = !!(todo || waiting);
  const eligible = info.bank + info.form;
  if (hasSourceIssues(task))
    return (
      <Modal
        title="导出前需核实原件"
        open
        centered
        okText="前往文件清单"
        onOk={files}
        onCancel={close}
      >
        <p>
          部分原件已变更、缺失或无法读取。请先在文件清单中核实，再导出本月数据。
        </p>
      </Modal>
    );
  const save = async (report: boolean) => {
    if (saving) return;
    const cmd = report ? "export_checks" : "export_excel";
    wait(cmd);
    try {
      const dest = await api<string>(
        cmd,
        report
          ? revision(task)
          : { ...revision(task), partial: partial && ack },
      );
      if (dest) {
        close();
        modal.success({
          title: report
            ? waiting
              ? "已导出初核报告"
              : "已导出对账结果和异常清单"
            : partial
              ? "已部分导出月末余额"
              : "已导出月末余额",
          okText: "完成",
          width: 520,
          content: (
            <div className="exportResult">
              <p>{dest}</p>
              <div className="actions">
                <Button
                  icon={<ExternalLink size={16} />}
                  onClick={() =>
                    api("open_location", { kind: "file", path: dest }).catch(
                      (e) => toast.error(message(e)),
                    )
                  }
                >
                  打开文件
                </Button>
                <Button
                  icon={<FolderOpen size={16} />}
                  onClick={() =>
                    api("open_location", { kind: "folder", path: dest }).catch(
                      (e) => toast.error(message(e)),
                    )
                  }
                >
                  所在文件夹
                </Button>
              </div>
            </div>
          ),
        });
      }
    } catch (e) {
      toast.error(message(e));
    } finally {
      wait("");
    }
  };
  return (
    <Modal
      title={"导出 Excel　·　" + task.month}
      open
      centered
      footer={null}
      onCancel={() => !saving && close()}
      width={610}
    >
      <p className="dialogHint">
        按整月导出至「04_导出结果」，保留历史版本，不受筛选影响。
      </p>
      {!!waiting && (
        <div className="notice">
          {waiting}{" "}
          份原件待换新。初核报告将标注涉及旧版的账户，余额提取表将跳过待换新原件。
          <button disabled={!!saving} onClick={files}>
            前往文件清单
          </button>
        </div>
      )}
      <div className="exportOption">
        <h2>
          <Scale size={19} />
          对账结果与异常清单
        </h2>
        {!snapshot.scope.confirmed && (
          <p className="warn">应核范围未确认，将标注“按已收到材料初核”。</p>
        )}
        <p>
          全部 <b>{checks.length}</b> 组，其中 <b>{outstanding(checks)}</b>{" "}
          组待人工确认或调节不符。含差额、原因、来源和建议操作。
        </p>
        <Button
          type="primary"
          disabled={!checks.length || !!saving}
          loading={saving === "export_checks"}
          onClick={() => save(true)}
        >
          {waiting ? "导出初核报告" : "导出全部对账结果"}
        </Button>
      </div>
      <div className="exportOption">
        <h2>
          <Sheet size={19} />
          月末余额提取表
        </h2>
        <p>
          银行对账单 <b>{info.bank}</b> 条，银行余额调节表 <b>{info.form}</b>{" "}
          条。两张表都仅含账号、币种、日期、期末余额。调节表分四段，账号顺序一致。
        </p>
        {info.excluded > 0 && <p>已排除 {info.excluded} 条。</p>}
        {info.text > 0 && <p>{info.text} 项高精度金额将以文本保存。</p>}
        {!eligible ? (
          <p className="warn">暂无通过复核的记录。</p>
        ) : (
          partial && (
            <label className="ack">
              <input
                type="checkbox"
                checked={ack}
                onChange={(e) => accept(e.target.checked)}
              />
              　
              {[
                waiting && waiting + " 份待换新原件",
                todo && todo + " 条未通过的记录",
              ]
                .filter(Boolean)
                .join("及")}
              将跳过，仅导出已通过的部分
            </label>
          )
        )}
        <Button
          disabled={!eligible || !!saving || (partial && !ack)}
          loading={saving === "export_excel"}
          onClick={() => save(false)}
        >
          {partial ? "仅导出已通过记录" : "导出月末余额"}
        </Button>
      </div>
    </Modal>
  );
}
