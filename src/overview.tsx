import { useState } from "react";
import { Button } from "antd";
import {
  ArrowRight,
  ChevronRight,
  ScanLine,
  CircleCheck,
  ArrowUpRight,
  FilePlus2,
  ScanSearch,
  Building2,
  ShieldCheck,
  AlertTriangle,
} from "lucide-react";
import { Task, View, candidates, ready } from "./data";
import {
  Snapshot,
  SearchState,
  companyKey,
  operations,
  todoActions,
  statuses,
  outstanding,
  passed,
  countByStatus,
} from "./workspace";
import "./overview.css";
import { sourceKind } from "./checks";
import { Link2, ClipboardList, CalendarCheck, FileClock } from "lucide-react";

type Props = {
  task: Task;
  snapshot: Snapshot;
  go: (v: View) => void;
  append: () => void;
  scan: () => void;
  companyFiles: (key: string) => void;
  inspect: (v?: Partial<SearchState>) => void;
};

export function Overview({
  task,
  snapshot,
  go,
  inspect,
  companyFiles,
  append,
  scan,
}: Props) {
  const { checks, export: info } = snapshot;
  const [sources, toggle] = useState(false);
  const docs = task.docs.filter((d) => d.selected);
  const todo = candidates(task);
  const issues = outstanding(checks);
  const counts = countByStatus(checks);
  const total = checks.length;
  const matched = total - issues;

  const pending = todoActions
    .map((action) => ({
      action,
      count: checks.filter((c) => c.next_action === action).length,
    }))
    .filter((x) => x.count);
  const companies = Array.from(
    new Map(
      [...docs, ...checks].map((d) => [companyKey(d.company), d.company]),
    ).entries(),
  )
    .map(([key, company]) => {
      const list = checks.filter((c) => companyKey(c.company) === key);
      const files = docs.filter((d) => companyKey(d.company) === key);
      const rows = task.rows.filter(
        (r) => companyKey(task.docs[r.source].company) === key,
      );
      const unfinished = outstanding(list);
      return {
        company,
        key,
        groupCount: list.length,
        counts: countByStatus(list),
        unfinished,
        files,
        rows,
      };
    })
    .sort(
      (a, b) =>
        b.unfinished - a.unfinished || a.company.localeCompare(b.company, "zh"),
    );

  const { scope, tracking, pairs } = snapshot;
  const changedItems = tracking.changed?.length ?? 0;
  const discoveries = scope.suggestions.filter((x) => !x.deferred);
  const pendingAccounts = discoveries.filter((x) => x.warning).length;
  const known = task.scope?.accounts.length ?? 0;
  const firstList = !task.scope?.from_month && !known;
  const [allActions, showActions] = useState(false);
  const [detail, show] = useState(false);
  const nPairs = pairs.filter((p) => p.state === "pending").length;
  const conflict = checks.filter((c) => c.next_action === "conflict").length;
  const folded = task.rows.filter(
    (r) => r.state === "excluded" && r.duplicate_of,
  ).length;
  const needsBalanceReview = task.rows.some(
    (r) =>
      r.conflict.length && (!r.conflict_kind || r.conflict_kind === "balance"),
  );
  const need = (s: string) =>
    checks.filter((c) => sourceKind(c) === s && !passed(c)).length;
  const requests = checks.filter(
    (c) => c.next_action === "form" || c.next_action === "statement",
  ).length;
  const stages = [
    ...(changedItems
      ? [
          {
            name: "核实未达事项来源",
            n: changedItems + " 项",
            icon: FileClock,
            cls: "yellow",
            click: () => go("tracking"),
          },
        ]
      : []),
    ...(conflict
      ? [
          {
            name: "处理重复或冲突",
            n: conflict + " 组",
            icon: AlertTriangle,
            cls: needsBalanceReview ? "red" : "yellow",
            click: () => inspect({ action: "conflict" }),
          },
        ]
      : []),
    ...(nPairs
      ? [
          {
            name: "核对长短账号",
            n: nPairs + " 对",
            icon: Link2,
            cls: "yellow",
            click: () => go("pairing"),
          },
        ]
      : []),
    ...(requests
      ? [
          {
            name: "按公司整理补件",
            n: "查看",
            icon: ClipboardList,
            cls: "green",
            click: () => go("requests"),
          },
        ]
      : []),
    ...pending
      .filter((x) => !["conflict", "form", "statement"].includes(x.action))
      .map((x) => ({
        name: operations[x.action],
        n: x.count + " 组",
        icon: ScanLine,
        cls: "green",
        click: () => inspect({ action: x.action }),
      })),
    ...(tracking.open && !changedItems
      ? [
          {
            name: "跟踪未达事项",
            n: tracking.open + " 项",
            icon: FileClock,
            cls: "green",
            click: () => go("tracking"),
          },
        ]
      : []),
  ];
  const closed = task.closing?.closed;
  const pct = (n: number, d: number) =>
    d
      ? Math.min(n < d ? 99.9 : 100, Math.round((1000 * n) / d) / 10) + "%"
      : "—";
  return (
    <section className="overview">
      <div className="heading">
        <div className="monthSummary">
          <h1>月度对账</h1>
          <span>
            {companies.length} 家子公司 <i /> {docs.length} 份原件 <i />{" "}
            {task.rows.length} 条提取记录
            {folded > 0 && (
              <span title="可到单据与档案的已排除记录中查看和恢复">
                （同页去重 {folded} 条）
              </span>
            )}
          </span>
        </div>
        <div className="actions">
          <button className="inlineLink" onClick={() => go("closing")}>
            <CalendarCheck size={16} />
            {snapshot.gate.prior
              ? "上月结转待核实"
              : closed
                ? tracking.open || changedItems
                  ? "已核对，仍有跟踪项"
                  : "本月核对完成"
                : task.closing?.reopened
                  ? "已重开 · 查看变动"
                  : "月结检查"}
          </button>
          <Button onClick={scan} icon={<ScanSearch size={16} />}>
            扫描新增
          </Button>
          <Button onClick={append} icon={<FilePlus2 size={16} />}>
            导入资料
          </Button>
        </div>
      </div>
      <div className="overviewTop">
        <div className="balanceHero">
          <svg
            aria-hidden="true"
            className="contours"
            viewBox="0 0 450 255"
            preserveAspectRatio="none"
          >
            {Array.from({ length: 36 }, (_, i) => (
              <path
                key={i}
                d={
                  "M " +
                  (-100 + i * 4) +
                  " 250 C " +
                  (115 + i * 3) +
                  " " +
                  (60 + i * 3.2) +
                  " " +
                  (230 - i * 1.5) +
                  " " +
                  (268 - i * 6) +
                  " 510 " +
                  (i * 3.8 - 60)
                }
                stroke="#a4e6a1"
                opacity={0.08 + i * 0.007}
                fill="none"
                strokeWidth=".9"
              />
            ))}
          </svg>
          <div className="heroTitle">
            <span>{counts[2] ? "待处理对账组" : "待人工确认"}</span>
            <button onClick={() => inspect()}>
              共 {total} 组 <ArrowUpRight size={16} />
            </button>
          </div>
          <div className="heroCount">
            <strong>{issues}</strong>
            <span>组</span>
            <span className="matchRate">已相符 {matched} 组</span>
            <Button
              className="limeButton"
              onClick={() => inspect({ status: issues ? "异常" : "" })}
            >
              {issues ? "开始处理" : "查看明细"} <ArrowRight size={16} />
            </Button>
          </div>
          <div className="heroTrack">
            {counts.map(
              (n, i) =>
                n > 0 && (
                  <i key={i} className={"dot" + i} style={{ flex: n }} />
                ),
            )}
          </div>
          <div className="heroNumbers">
            {statuses.map((status, i) => (
              <button key={status} onClick={() => inspect({ status })}>
                <span>{status}</span>
                <b>{counts[i]}</b>
              </button>
            ))}
          </div>
        </div>
        <div className="panel rangeBox">
          <div className="line">
            <h2>
              {discoveries.length
                ? firstList
                  ? "已自动整理账户清单"
                  : "发现清单外账户"
                : "本月资料收齐了吗？"}
            </h2>
            <span
              className={
                "tag " +
                (scope.confirmed && !discoveries.length ? "auto" : "pending")
              }
            >
              {discoveries.length && !firstList
                ? discoveries.length + " 户待核实"
                : scope.confirmed
                  ? "范围已核定"
                  : "范围待确认"}
            </span>
          </div>
          {scope.confirmed ? (
            <div className="coverage">
              {[
                ["本月应核", scope.total + " 户"],
                ["银行原件覆盖率", pct(scope.covered, scope.total)],
                ["余额相符进度", pct(scope.matched, scope.total)],
              ].map(([label, n]) => (
                <div key={label}>
                  <strong>{n}</strong>
                  <small>{label}</small>
                </div>
              ))}
            </div>
          ) : (
            <p>
              {known
                ? "本月清单 " +
                  known +
                  " 户" +
                  (scope.draft_missing
                    ? "，其中 " + scope.draft_missing + " 户两类资料均缺。"
                    : "。")
                : ""}
              {discoveries.length
                ? (firstList ? "共 " : "新发现 ") +
                  discoveries.length +
                  " 户，" +
                  (discoveries.length - pendingAccounts) +
                  " 户可确认，" +
                  pendingAccounts +
                  " 户待核实。"
                : known
                  ? "请核实本月新增、销户及币种变化。"
                  : "暂未找到身份完整的账户，请复核原件或手工补充。"}
              {firstList && discoveries.length > 0 && "请补齐漏户。"}
            </p>
          )}
          <div className="line">
            <Button type="primary" onClick={() => go("scope")}>
              {discoveries.length
                ? firstList
                  ? "查看账户清单"
                  : "核实新账户"
                : scope.confirmed
                  ? "查看应核清单"
                  : "核定本月范围"}
            </Button>
            <button className="inlineLink" onClick={() => go("files")}>
              查看单据 <ArrowRight size={15} />
            </button>
          </div>
        </div>
        <div className="panel breakdown">
          <div className="line">
            <h2>{issues ? "待处理的 " + issues + " 组" : "本月对账组"}</h2>
            <small>按材料来源拆分</small>
          </div>
          <table>
            <thead>
              <tr>
                <th>现有材料</th>
                <th>组数</th>
                <th>优先检查</th>
                <th />
              </tr>
            </thead>
            <tbody>
              {[
                ["两边都缺", "核实清单，补齐两类材料"],
                ["仅调节表", "查找其他账号写法的银行原件"],
                ["仅对账单", "匹配调节表或补录日记账"],
                ["两边都有", "核对账期、余额与调节项目"],
              ].map(([name, tip]) => {
                const n = need(name);
                return !n ? null : (
                  <tr key={name}>
                    <td>{name}</td>
                    <td>
                      <strong>{n}</strong>
                    </td>
                    <td>{tip}</td>
                    <td>
                      <button
                        className="inlineLink"
                        onClick={() =>
                          inspect({ source: name, status: "异常" })
                        }
                      >
                        核对
                        <ChevronRight size={14} />
                      </button>
                    </td>
                  </tr>
                );
              })}
            </tbody>
          </table>
          {!issues && (
            <p className="muted">
              {total ? "已收到的材料中没有待处理对账组" : "暂无有效来源"}
            </p>
          )}
          <div className="line foot">
            <small>
              可导出 {info.bank + info.form} 条单据，待复核 {todo.length} 条
            </small>
            <button
              className="inlineLink"
              onClick={() => go(todo.length ? "review" : "bank")}
            >
              {todo.length ? "复核原件" : "查看单据"}
              <ArrowRight size={14} />
            </button>
          </div>
        </div>
        <div className="panel backlog">
          <div className="line">
            <h2>从这里开始</h2>
            {stages.length > 3 && (
              <button
                className="inlineLink"
                aria-expanded={allActions}
                onClick={() => showActions(!allActions)}
              >
                {allActions ? "收起" : "查看全部"}
                <ChevronRight size={14} />
              </button>
            )}
          </div>
          <div className="todos">
            {(allActions ? stages : stages.slice(0, 3)).map(
              ({ name, n, icon: Icon, cls, click }) => (
                <button key={name} onClick={click}>
                  <span className={"taskGlyph " + cls}>
                    <Icon size={17} />
                  </span>
                  {name}
                  <b>{n}</b>
                  <ChevronRight size={15} />
                </button>
              ),
            )}
          </div>
          {!stages.length && (
            <button
              className="noIssues"
              onClick={() => go(scope.confirmed ? "closing" : "scope")}
            >
              <CircleCheck size={23} />
              {scope.confirmed
                ? closed
                  ? "本月核对已完成"
                  : "检查月结条件"
                : "请先核定本月范围"}
            </button>
          )}
        </div>
      </div>
      <button
        className="companyToggle"
        aria-expanded={detail}
        onClick={() => show(!detail)}
      >
        <Building2 size={17} />
        子公司进度<small>{companies.length} 家</small>
        <span>{detail ? "收起" : "展开"}</span>
        <ChevronRight size={15} />
      </button>
      {detail && (
        <div className="panel companies">
          <div className="bar">
            <h2>子公司进度</h2>
            <span className="sourceJump">
              单据已通过 {info.bank + info.form} 条
              {info.excluded > 0 && " · 已排除 " + info.excluded + " 条"}
              {todo.length > 0 && (
                <button className="inlineLink" onClick={() => go("review")}>
                  复核剩余 {todo.length} 条<ChevronRight size={14} />
                </button>
              )}
            </span>
            <div className="grow" />
            <div className="switcher">
              <button aria-pressed={!sources} onClick={() => toggle(false)}>
                对账结果
              </button>
              <button aria-pressed={sources} onClick={() => toggle(true)}>
                单据识别
              </button>
            </div>
          </div>
          <div className="scroll">
            <table>
              <thead>
                <tr>
                  <th>子公司</th>
                  {(sources
                    ? [
                        "对账单文件",
                        "调节表文件",
                        "自动通过",
                        "人工确认",
                        "待复核",
                        "已排除",
                      ]
                    : ["对账组数", ...statuses, "相符进度"]
                  ).map((s) => (
                    <th key={s}>{s}</th>
                  ))}
                  <th>操作</th>
                </tr>
              </thead>
              <tbody>
                {companies.map(
                  ({
                    company,
                    key,
                    groupCount: n,
                    counts,
                    unfinished,
                    files,
                    rows,
                  }) => {
                    const pending = rows.filter(
                      (r) => !ready(r) && r.state !== "excluded",
                    );
                    const complete = n - unfinished;
                    return (
                      <tr key={key}>
                        <td>
                          <div className="firmName">
                            <Building2 size={16} />
                            <strong>{company}</strong>
                          </div>
                        </td>
                        {sources ? (
                          <>
                            <td>
                              {files.filter((d) => d.kind === "bank").length}
                            </td>
                            <td>
                              {files.filter((d) => d.kind === "form").length}
                            </td>
                            <td>
                              {
                                rows.filter(
                                  (r) => ready(r) && r.state === "auto",
                                ).length
                              }
                            </td>
                            <td>
                              {
                                rows.filter(
                                  (r) => ready(r) && r.state === "confirmed",
                                ).length
                              }
                            </td>
                            <td className={pending.length ? "warn" : ""}>
                              {pending.length}
                            </td>
                            <td>
                              {
                                rows.filter((r) => r.state === "excluded")
                                  .length
                              }
                            </td>
                          </>
                        ) : (
                          <>
                            <td>{n}</td>
                            {counts.map((x, i) => (
                              <td
                                key={i}
                                className={x && i >= 2 ? "dot" + i : ""}
                              >
                                {x}
                              </td>
                            ))}
                            <td>
                              <div className="meter inline">
                                <i
                                  style={{
                                    width: (100 * complete) / (n || 1) + "%",
                                  }}
                                />
                              </div>
                              {complete} / {n}
                            </td>
                          </>
                        )}
                        <td>
                          {sources ? (
                            <button
                              className="inlineLink"
                              onClick={() => companyFiles(key)}
                            >
                              文件清单
                              <ChevronRight size={14} />
                            </button>
                          ) : (
                            <button
                              className="inlineLink"
                              onClick={() => inspect({ company: key })}
                            >
                              明细
                              <ChevronRight size={14} />
                            </button>
                          )}
                        </td>
                      </tr>
                    );
                  },
                )}
              </tbody>
            </table>
          </div>
        </div>
      )}
      <div className="deskFoot">
        <ShieldCheck size={14} />
        本机离线　·　v0.10.0
        <span>
          {scope.confirmed
            ? "本月缺件 " +
              scope.missing +
              " 户，范围外 " +
              scope.outside +
              " 组"
            : "范围核定后显示覆盖率"}
          　·　待办可能涉及同一组
        </span>
      </div>
    </section>
  );
}
