import { Button, Dropdown } from "antd";
import {
  Play,
  RotateCcw,
  Link2,
  FilePlus2,
  ScanSearch,
  FolderOpen,
  FileClock,
  ChevronDown,
  ExternalLink,
  FileInput,
  ArchiveX,
} from "lucide-react";
import {
  titles,
  file,
  ready,
  done,
  candidates,
  state,
  sourceStatus,
} from "./data";
import type { Base } from "./panels";
import { companyKey } from "./workspace";
import { FileActions, useFileChanges, pages } from "./file-changes";
export function FileList({
  task: t,
  company,
  filterFiles,
  busy,
  run,
  refreshSources,
  changed,
  scan,
  folder,
  start,
  retry,
  relink,
  append,
  open,
  add,
}: Base &
  FileActions & {
    company: string;
    filterFiles: (key: string) => void;
    scan: () => void;
    folder: () => void;
    start: () => void;
    retry: (i: number) => void;
    relink: (i: number) => void;
    append: () => void;
  }) {
  const change = useFileChanges({
    task: t,
    busy,
    run,
    refreshSources,
    changed,
  });
  const docs = t.docs.filter((d) => d.selected),
    processed = docs.filter((d) => d.done).length,
    all = done(t),
    todo = candidates(t);

  const issues = [
    ["duplicate", "重复"],
    ["conflict", "余额冲突"],
    ["verify", "待核实"],
  ].flatMap(([key, label]) => {
    const count = todo.filter((r) => state(r) === key).length;
    return count ? [`${label} ${count} 条`] : [];
  });
  const stats = [
    ["已选文件", docs.length, "份"],
    ["提取记录", t.rows.length, "条"],
    ["单据已通过", t.rows.filter(ready).length, "条"],
    ["待复核", todo.length, "条"],
  ];
  const companies = [...new Set(docs.map((d) => d.company))];
  const companyOptions = new Map(
    docs.map((d) => [companyKey(d.company), d.company]),
  );
  const filter = all && companyOptions.has(company) ? company : "";
  const shown = t.docs
    .map((d, i) => ({ d, i, issue: sourceStatus(t, i) }))
    .filter(
      ({ d }) => d.selected && (!filter || companyKey(d.company) === filter),
    )
    .sort(
      (a, b) =>
        Number(!!(b.issue || b.d.pending_replace)) -
        Number(!!(a.issue || a.d.pending_replace)),
    );
  return (
    <section className="fileList">
      <div className="heading">
        <div>
          <h1>{all ? "文件清单" : "单据识别"}</h1>
          <p>
            {all
              ? "查看原件和识别记录，替换或移除文件后可在历史版本中恢复。"
              : "已完成 " + processed + " / " + docs.length + " 份文件"}
          </p>
        </div>
        {all ? (
          <div className="actions">
            <Button
              onClick={folder}
              icon={<FolderOpen size={16} />}
              disabled={busy}
            >
              当月目录
            </Button>
            <Button
              onClick={scan}
              icon={<ScanSearch size={16} />}
              disabled={busy}
            >
              扫描新增
            </Button>
            <Button
              type="primary"
              onClick={append}
              icon={<FilePlus2 size={16} />}
              disabled={busy}
            >
              导入资料
            </Button>
          </div>
        ) : (
          <Button
            type="primary"
            icon={<Play size={16} />}
            disabled={busy || !docs.length}
            onClick={start}
          >
            {processed ? "继续识别" : "开始识别"}
          </Button>
        )}
      </div>
      {!!docs.length && (
        <div className="metrics">
          {stats.map(([l, n, u], i) => (
            <div key={l}>
              <span>{l}</span>
              <strong>
                {n}
                <small>{u}</small>
              </strong>
              <small>
                {
                  [
                    companies.length + " 家子公司",
                    docs.reduce((n, d) => n + d.count, 0) + " 页 / 工作表",
                    "含人工确认",
                    issues.join(" · ") || "暂无重复或冲突",
                  ][i]
                }
              </small>
            </div>
          ))}
        </div>
      )}
      <div className="panel">
        <div className="bar">
          <h2>原件列表</h2>
          <small>
            显示 {shown.length} / {docs.length} 份
          </small>
          <div className="grow" />
          {all && !!docs.length && (
            <select
              aria-label="文件所属子公司"
              value={filter}
              onChange={(e) => filterFiles(e.target.value)}
            >
              <option value="">全部子公司</option>
              {Array.from(
                companyOptions,
                ([key, name]) =>
                  key && (
                    <option key={key} value={key}>
                      {name}
                    </option>
                  ),
              )}
            </select>
          )}
          <Button
            disabled={busy}
            icon={<FileClock size={16} />}
            onClick={() => change.showHistory()}
          >
            历史版本
          </Button>
        </div>
        {!all && (
          <div className="meter">
            <i
              style={{ width: (100 * processed) / (docs.length || 1) + "%" }}
            />
          </div>
        )}
        {!docs.length ? (
          <p className="fileEmpty">
            本月暂无原件。可导入资料、扫描新增，或从历史版本中恢复。
          </p>
        ) : (
          <div className="scroll">
            <table>
              <thead>
                <tr>
                  <th>子公司</th>
                  <th>文件名</th>
                  <th>类型</th>
                  <th>状态</th>
                  <th>操作</th>
                </tr>
              </thead>
              <tbody>
                {shown.map(({ d, i, issue }) => {
                  const overwritten = issue?.state === "changed";
                  const inaccessible = !!issue && !overwritten;
                  const closed = !!t.closing?.closed;
                  const oldRows = t.rows.filter((r) => r.source === i).length;
                  const row =
                    todo.find((r) => r.source === i) ??
                    t.rows.find(
                      (r) => r.source === i && r.state !== "excluded",
                    ) ??
                    t.rows.find((r) => r.source === i);
                  return (
                    <tr
                      key={i}
                      className={
                        issue || d.pending_replace ? "fileAlert" : undefined
                      }
                    >
                      <td>{d.company}</td>
                      <td title={d.path}>
                        <span className="filename">{file(d)}</span>
                      </td>
                      <td>{titles[d.kind]}</td>
                      <td
                        title={issue?.message || d.error}
                        className={
                          issue || d.error || d.pending_replace ? "warn" : ""
                        }
                      >
                        {issue ? (
                          <>
                            {overwritten
                              ? "原件已变更 · 新版待验证"
                              : issue.state === "missing"
                                ? "原件缺失"
                                : "原件无法读取"}
                            <small>
                              原版 {pages(d)} · {oldRows} 条记录
                            </small>
                          </>
                        ) : d.pending_replace ? (
                          <>
                            <span className="tag pending">待换新</span>
                            <small>沿用旧版 · {oldRows} 条记录</small>
                          </>
                        ) : d.error ? (
                          "请检查文件"
                        ) : d.done ? (
                          pages(d) +
                          (d.scanned.length ? " · OCR " + d.scanned.length : "")
                        ) : (
                          "等待识别"
                        )}
                      </td>
                      <td>
                        <div className="actions fileOps">
                          {overwritten && (
                            <Button
                              size="small"
                              disabled={busy}
                              onClick={() => change.start(i, "keep")}
                            >
                              保留原版本
                            </Button>
                          )}
                          {inaccessible && (
                            <Button
                              size="small"
                              type="primary"
                              disabled={busy}
                              title="关联内容与原件完全相同的文件"
                              onClick={() => relink(i)}
                            >
                              重新关联原件
                            </Button>
                          )}
                          {(inaccessible || (!issue && d.pending_replace)) && (
                            <Button
                              size="small"
                              disabled={busy}
                              type={inaccessible ? "default" : "primary"}
                              onClick={() => change.start(i, "replace")}
                            >
                              替换文件
                            </Button>
                          )}
                          {!!issue && (
                            <Button
                              size="small"
                              type="text"
                              danger
                              disabled={busy}
                              onClick={() => change.start(i, "remove")}
                            >
                              移除文件
                            </Button>
                          )}
                          {overwritten && (
                            <Button
                              size="small"
                              type="primary"
                              disabled={busy}
                              onClick={() => change.start(i, "current")}
                            >
                              使用新版本
                            </Button>
                          )}
                          {!issue &&
                            (d.pending_replace ? (
                              <Button
                                size="small"
                                disabled={busy}
                                onClick={() => change.start(i, "accept")}
                              >
                                继续使用旧版
                              </Button>
                            ) : (
                              <Button
                                type="link"
                                size="small"
                                disabled={busy || !row}
                                onClick={() => row && open(row)}
                              >
                                查看
                              </Button>
                            ))}
                          <Dropdown
                            trigger={["click"]}
                            placement="bottomRight"
                            disabled={busy}
                            menu={{
                              items: [
                                {
                                  key: "open",
                                  label: "查看原件",
                                  icon: <ExternalLink size={15} />,
                                  disabled: !!issue,
                                  onClick: () => change.openOriginal(i),
                                },
                                issue || d.pending_replace
                                  ? {
                                      key: "records",
                                      label: "查看记录",
                                      disabled: !row,
                                      onClick: () => row && open(row),
                                    }
                                  : null,
                                {
                                  key: "add",
                                  label: "新增记录",
                                  icon: <FilePlus2 size={15} />,
                                  disabled: closed || !d.done || !!issue,
                                  onClick: () => add(i),
                                },
                                {
                                  key: "retry",
                                  label: "重新识别",
                                  title: closed
                                    ? "请先重开本月核对"
                                    : undefined,
                                  icon: <RotateCcw size={15} />,
                                  disabled:
                                    closed ||
                                    !!issue ||
                                    !d.done ||
                                    d.pending_replace,
                                  onClick: () => retry(i),
                                },
                                {
                                  key: "relink",
                                  label: "重新关联原件",
                                  title: "仅关联与原件内容完全相同的文件",
                                  icon: <Link2 size={15} />,
                                  onClick: () => relink(i),
                                },
                                {
                                  key: "replace",
                                  label: "替换文件",
                                  icon: <FileInput size={15} />,
                                  onClick: () => change.start(i, "replace"),
                                },
                                {
                                  key: "history",
                                  label: "历史版本",
                                  icon: <FileClock size={15} />,
                                  onClick: () => change.showHistory(i),
                                },
                                { type: "divider" },
                                {
                                  key: "remove",
                                  label: "移除文件",
                                  danger: true,
                                  icon: <ArchiveX size={15} />,
                                  onClick: () => change.start(i, "remove"),
                                },
                              ],
                            }}
                          >
                            <Button
                              size="small"
                              type="text"
                              aria-label="更多"
                              disabled={busy}
                            >
                              更多
                              <ChevronDown size={14} />
                            </Button>
                          </Dropdown>
                        </div>
                      </td>
                    </tr>
                  );
                })}
              </tbody>
            </table>
          </div>
        )}
      </div>
      {change.dialogs}
    </section>
  );
}
