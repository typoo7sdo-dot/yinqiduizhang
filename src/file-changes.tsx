import { useState } from "react";
import { App, Button, Modal } from "antd";
import {
  api,
  Doc,
  file,
  fields,
  Kind,
  money,
  revision,
  Row,
  Task,
  titles,
} from "./data";
import { Tag } from "./panels";
import type { useTask } from "./use-task";
import "./file-changes.css";

type Action = "replace" | "current" | "remove" | "restore" | "keep" | "accept";
type Preview = {
  token: string;
  action: Action;
  company: string;
  kind: Kind;
  name: string;
  pages: number;
  rows: Row[];
  accounts: number;
  affected: number;
  old_rows: number;
  manual: number;
  pairs: number;
  tracking: number;
  drafts: number;
  merge: number[];
  warnings: string[];
};
type Version = {
  index: number;
  active: number | null;
  doc: Doc;
  action: string;
  at: string;
  available: boolean;
  rows: Row[];
  drafts: number;
};
export type FileActions = {
  task: Task;
  busy: boolean;
  run: ReturnType<typeof useTask>["run"];
  refreshSources: ReturnType<typeof useTask>["refreshSources"];
  changed: (t: Task) => void;
};

const prompts = {
  replace: ["替换文件", "确认替换", "已替换文件并重新核对"],
  current: ["使用新版本", "确认替换", "已使用新版本并重新核对"],
  remove: ["移除文件", "确认移除", "已从本月移除，可在历史版本中恢复"],
  restore: ["恢复历史版本", "确认恢复", "已恢复并重新识别原件"],
  keep: ["保留原版本", "保留原版本", "已保留原版本，标记为待换新"],
  accept: ["继续使用旧版", "继续使用旧版", "已确认继续使用旧版"],
};

export const pages = (doc: Doc) =>
  doc.count + (doc.sheets.length ? " 张工作表" : " 页");

function VersionRows({ rows, doc }: { rows: Row[]; doc?: Doc }) {
  if (!rows.length) return <p>没有已保存的记录。</p>;
  const labels = fields(rows[0]);
  return (
    <div className="versionRows">
      <table>
        <thead>
          <tr>
            <th>页 / 表</th>
            <th>银行</th>
            <th>账号</th>
            <th>币种</th>
            <th>截止日</th>
            {labels.map((s) => (
              <th className="amount" key={s}>
                {s}
              </th>
            ))}
            <th>状态</th>
          </tr>
        </thead>
        <tbody>
          {rows.map((r, i) => (
            <tr key={i}>
              <td>
                {doc?.sheets[r.page - 1] ||
                  (r.end_page > r.page ? r.page + "–" + r.end_page : r.page)}
              </td>
              <td>{r.bank || "—"}</td>
              <td>{r.account || "—"}</td>
              <td>{r.currency || "—"}</td>
              <td>{r.date || "—"}</td>
              {labels.map((s, i) => (
                <td className="amount" key={s}>
                  {money(r.amounts[i])}
                </td>
              ))}
              <td title={[r.note, ...r.issues].filter(Boolean).join(" · ")}>
                <Tag row={r} />
              </td>
            </tr>
          ))}
        </tbody>
      </table>
    </div>
  );
}

function ChangeDialog({
  task,
  busy,
  data: p,
  old,
  close,
  save,
}: {
  task: Task;
  busy: boolean;
  data: Preview;
  old?: Doc;
  close: () => void;
  save: (reopen: boolean, merge: boolean) => void;
}) {
  const [reopen, setReopen] = useState(false);
  const [merge, setMerge] = useState(false);
  const [title, okText] = prompts[p.action];
  const removing = p.action === "remove";
  const retaining = p.action === "keep" || p.action === "accept";
  const replacing = !removing && !retaining;
  const invalid = replacing && (!p.pages || !p.rows.length);
  const disabled =
    !p.token ||
    invalid ||
    (!!task.closing?.closed && !reopen) ||
    (!!p.merge.length && !merge);
  return (
    <Modal
      open
      centered
      title={title + " · " + task.month}
      width={replacing ? 884 : 590}
      okText={okText}
      cancelText="取消"
      confirmLoading={busy}
      okButtonProps={{ disabled, danger: removing }}
      onOk={() => !disabled && save(reopen, merge)}
      onCancel={() => !busy && close()}
    >
      <div className="fileChange">
        <div className="changeHeader">
          <p>
            {p.company}　·　{titles[p.kind]}
          </p>
          {old && (
            <div>
              <span>当前</span>
              <b>{file(old)}</b>
              <small>
                {pages(old)} · {p.old_rows} 条记录
              </small>
            </div>
          )}
          {replacing && (
            <div>
              <span>{p.action === "restore" ? "恢复" : "换入"}</span>
              <b>{p.name}</b>
              <small>
                {p.pages} 页 / 工作表 · {p.rows.length} 条记录 · {p.accounts}{" "}
                个账户
              </small>
            </div>
          )}
        </div>
        {invalid ? (
          <div className="notice danger">
            未识别出有效记录，请检查文件后重试。当前原件和结果保持不变。
          </div>
        ) : (
          replacing && <VersionRows rows={p.rows} />
        )}
        {retaining ? (
          <p>
            {p.action === "keep"
              ? "将目录中的新文件移入「05_历史版本」，恢复原件并保留核对记录。文件标为待换新，换新前只能导出初核报告和其他原件的部分数据。"
              : "确认这份旧版仍是本月有效原件。将取消待换新标记，保留现有记录和核对结果。"}
          </p>
        ) : (
          <>
            <div className="changeImpact">
              <strong>影响 {p.affected} 个账户</strong>
              <span>手工匹配 {p.manual} 组</span>
              <span>长短号决定 {p.pairs} 项</span>
              <span>未达事项 {p.tracking} 项</span>
              <span>复核草稿 {p.drafts} 份</span>
            </div>
            <p>
              {removing
                ? "将从本月撤下该文件及相关记录。可用原件移至「06_已移除文件」，项目外的原件不受影响。"
                : p.action === "restore"
                  ? "恢复后使用重新识别的记录，历史复核结果不会覆盖新记录。"
                  : "可用旧件归入「05_历史版本」，项目外的原件不受影响。"}
              {(old || !!p.merge.length) && "原有复核记录和草稿随旧件归档。"}
              {!!(p.manual || p.pairs) &&
                "受影响的匹配和长短号决定需重新确认。"}
              {!!p.tracking && "相关未达事项保留，需重新核实。"}
            </p>
          </>
        )}
        {!!p.warnings.length && (
          <div className="notice">
            {p.warnings.map((item, i) => (
              <div key={i}>{item}</div>
            ))}
          </div>
        )}
        {!!p.merge.length && (
          <label className="ack">
            <input
              type="checkbox"
              disabled={busy}
              checked={merge}
              onChange={(e) => setMerge(e.target.checked)}
            />{" "}
            合并重复文件，将 {p.merge.length} 份失效的导入记录转入历史版本
            <small>
              {p.merge
                .map((i) => task.docs[i].company + " / " + file(task.docs[i]))
                .join("、")}
            </small>
          </label>
        )}
        {task.closing?.closed && (
          <label className="ack">
            <input
              type="checkbox"
              disabled={busy}
              checked={reopen}
              onChange={(e) => setReopen(e.target.checked)}
            />{" "}
            重开本月核对并保留原月结版本
          </label>
        )}
      </div>
    </Modal>
  );
}

function HistoryDialog({
  task,
  busy,
  versions,
  selected,
  close,
  restore,
  openOriginal,
}: {
  task: Task;
  busy: boolean;
  versions: Version[];
  selected?: number;
  close: () => void;
  restore: (v: Version) => void;
  openOriginal: (index: number) => void;
}) {
  const [filter, setFilter] = useState(selected);
  const [expanded, expand] = useState<number>();
  const visible =
    filter === undefined
      ? versions
      : versions.filter((v) => v.active === filter);
  return (
    <Modal
      open
      centered
      title={"历史版本 · " + task.month}
      width={898}
      footer={null}
      onCancel={() => !busy && close()}
    >
      <div className="versionScope">
        <p>
          {filter !== undefined ? file(task.docs[filter]) : "本月全部文件"} ·{" "}
          {visible.length} 个历史版本
        </p>
        {filter !== undefined && (
          <Button size="small" type="link" onClick={() => setFilter(undefined)}>
            查看本月全部
          </Button>
        )}
      </div>
      <div className="fileHistory">
        {!visible.length && (
          <p>暂无历史版本。已移除或替换的文件可在这里查看和恢复。</p>
        )}
        {visible.map((v) => {
          const active = v.active == null ? undefined : task.docs[v.active];
          const same = !!active?.hash && active.hash === v.doc.hash;
          const opened = expanded === v.index;
          return (
            <article key={v.index} className="versionEntry">
              <div className="versionMeta">
                <span className="tag">{v.action}</span>
                <span>{v.at}</span>
                <span>
                  {v.doc.company} · {titles[v.doc.kind]}
                </span>
              </div>
              <div className="versionMain">
                <div>
                  <b title={v.doc.path}>{file(v.doc)}</b>
                  <p>
                    {pages(v.doc)} · {v.rows.length} 条记录 · {v.drafts} 份草稿
                  </p>
                </div>
                <div className="actions">
                  <Button
                    size="small"
                    type="link"
                    aria-expanded={opened}
                    onClick={() => expand(opened ? undefined : v.index)}
                  >
                    {opened ? "收起记录" : "查看记录"}
                  </Button>
                  <Button
                    size="small"
                    disabled={busy || !v.available}
                    onClick={() => openOriginal(v.index)}
                  >
                    查看原件
                  </Button>
                  <Button
                    size="small"
                    disabled={busy || same}
                    onClick={() => restore(v)}
                  >
                    {same ? "与当前一致" : "恢复此版本"}
                  </Button>
                </div>
              </div>
              <small>
                {active ? "当前版本 · " + file(active) : "已从本月移除"}
              </small>
              {!v.available && !same && (
                <p className="warn">
                  未找到可用的归档原件，恢复时需选择内容一致的副本。
                </p>
              )}
              {opened && (
                <>
                  <small>原始路径 · {v.doc.path}</small>
                  <small>文件指纹 · {v.doc.hash}</small>
                  <VersionRows rows={v.rows} doc={v.doc} />
                </>
              )}
            </article>
          );
        })}
      </div>
      {busy && <p role="status">正在读取原件，请稍候…</p>}
    </Modal>
  );
}

export function useFileChanges({
  task,
  busy,
  run,
  refreshSources,
  changed,
}: FileActions) {
  const { message: toast } = App.useApp();
  const [history, show] = useState<{
    versions: Version[];
    selected?: number;
  }>();
  const [preview, stage] = useState<{ data: Preview; old?: Doc }>();
  const openOriginal = (index: number) =>
    run(async () => {
      await api("open_original", { ...revision(task), index });
    }, "正在打开原件…");
  const showHistory = (selected?: number) =>
    run(async () => {
      const versions = await api<Version[]>("file_history", revision(task));
      show({ versions, selected });
    }, "正在读取历史版本…");
  const start = (
    index: number,
    action: Action,
    active: number | null = index,
  ) =>
    run(
      async () => {
        const data = await api<Preview | null>("preview_change", {
          ...revision(task),
          index,
          action,
        });
        if (data)
          stage({ data, old: active == null ? undefined : task.docs[active] });
      },
      ["remove", "keep", "accept"].includes(action)
        ? "正在核实文件及变更影响…"
        : "正在验证文件并识别新版本…",
    );
  const save = (reopen: boolean, merge: boolean) =>
    run(async () => {
      if (!preview) return;
      const t = await api<Task>("commit_change", {
        ...revision(task),
        token: preview.data.token,
        reopen,
        merge,
      }).catch(async (error) => {
        // Commit tokens are single-use even on a failed disk operation.
        stage(undefined);
        await refreshSources(true);
        throw error;
      });
      stage(undefined);
      show(undefined);
      changed(t);
      toast.success(prompts[preview.data.action][2]);
    }, "正在归档并更新本月核对结果…");
  const dialogs = preview ? (
    <ChangeDialog
      task={task}
      busy={busy}
      {...preview}
      close={() => stage(undefined)}
      save={save}
    />
  ) : history ? (
    <HistoryDialog
      task={task}
      busy={busy}
      {...history}
      openOriginal={openOriginal}
      restore={(v) => start(v.index, "restore", v.active)}
      close={() => show(undefined)}
    />
  ) : null;
  return { start, openOriginal, showHistory, dialogs };
}
