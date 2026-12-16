import { Button } from "antd";
import {
  Play,
  RotateCcw,
  Link2,
  FilePlus2,
  ScanSearch,
  FolderOpen,
} from "lucide-react";
import { titles, file, ready, done, candidates, state } from "./data";
import type { Base } from "./panels";
import { companyKey } from "./workspace";
export function FileList({
  task: t,
  company,
  filterFiles,
  busy,
  scan,
  folder,
  start,
  retry,
  relink,
  append,
  open,
  add,
}: Base & {
  company: string;
  filterFiles: (key: string) => void;
  busy: boolean;
  scan: () => void;
  folder: () => void;
  start: () => void;
  retry: (i: number) => void;
  relink: (i: number) => void;
  append: () => void;
}) {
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
    t.docs.map((d) => [companyKey(d.company), d.company]),
  );
  const shown = t.docs
    .map((d, i) => ({ d, i }))
    .filter(({ d }) => !all || !company || companyKey(d.company) === company);
  return (
    <section>
      <div className="heading">
        <div>
          <h1>{all ? "文件清单" : "单据识别"}</h1>
          <p>
            {all
              ? "查看已归档的原件和识别记录。"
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
                  t.docs.reduce((n, d) => n + d.count, 0) + " 页 / 工作表",
                  "含人工确认",
                  issues.join(" · ") || "暂无重复或冲突",
                ][i]
              }
            </small>
          </div>
        ))}
      </div>
      <div className="panel">
        <div className="bar">
          <h2>原件列表</h2>
          <small>
            显示 {shown.length} / {t.docs.length} 份
          </small>
          <div className="grow" />
          {all && (
            <select
              aria-label="文件所属子公司"
              value={company}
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
        </div>
        {!all && (
          <div className="meter">
            <i
              style={{ width: (100 * processed) / (docs.length || 1) + "%" }}
            />
          </div>
        )}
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
              {shown.map(({ d, i }) => {
                const issue = t.source_issues?.find((v) =>
                  v.startsWith(d.path + " · "),
                );
                const row =
                  todo.find((r) => r.source === i) ??
                  t.rows.find(
                    (r) => r.source === i && r.state !== "excluded",
                  ) ??
                  t.rows.find((r) => r.source === i);
                return (
                  <tr key={i}>
                    <td>{d.company}</td>
                    <td title={d.path}>
                      <span className="filename">{file(d)}</span>
                    </td>
                    <td>{titles[d.kind]}</td>
                    <td
                      title={issue || d.error}
                      className={issue || d.error ? "warn" : ""}
                    >
                      {!d.selected
                        ? "跳过"
                        : issue
                          ? "需重新关联"
                          : d.error
                            ? "请检查文件"
                            : d.done
                              ? d.count +
                                (d.sheets.length ? " 张工作表" : " 页") +
                                (d.scanned.length
                                  ? " · OCR " + d.scanned.length
                                  : "")
                              : "等待识别"}
                    </td>
                    <td>
                      {!d.done && issue && (
                        <Button
                          size="small"
                          type="link"
                          disabled={busy}
                          icon={<Link2 size={15} />}
                          onClick={() => relink(i)}
                        >
                          重新关联原件
                        </Button>
                      )}
                      {d.done && (
                        <div className="actions">
                          <Button
                            type="link"
                            size="small"
                            disabled={busy || !row}
                            onClick={() => row && open(row)}
                          >
                            查看
                          </Button>
                          <Button
                            size="small"
                            type="text"
                            title="为漏识别的账户新增记录。修改已有记录请点“查看”。"
                            aria-label="新增记录"
                            icon={<FilePlus2 size={16} />}
                            disabled={busy}
                            onClick={() => add(i)}
                          />
                          <Button
                            disabled={busy}
                            title="重新关联原件"
                            aria-label="重新关联原件"
                            size="small"
                            type="text"
                            icon={<Link2 size={15} />}
                            onClick={() => relink(i)}
                          />
                          <Button
                            size="small"
                            type="text"
                            title="重新识别"
                            aria-label="重新识别"
                            icon={<RotateCcw size={15} />}
                            disabled={busy}
                            onClick={() => retry(i)}
                          />
                        </div>
                      )}
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
        </div>
      </div>
    </section>
  );
}
