import { useEffect, useRef, useState } from "react";
import { createRoot } from "react-dom/client";
import { App as AntApp, Button, ConfigProvider, Spin } from "antd";
import zhCN from "antd/locale/zh_CN";
import {
  ShieldCheck,
  Folder,
  FolderSync,
  LogOut,
  Plus,
  ArrowDownToLine,
  CalendarDays,
  ChevronDown,
  Files,
  Landmark,
  BookUser,
  History,
  Settings,
  FileSpreadsheet,
  PanelTop,
  Scale,
  ScanLine,
  FolderOpen,
  SlidersHorizontal,
} from "lucide-react";
import {
  api,
  revision,
  Task,
  Doc,
  Row,
  View,
  done,
  candidates,
  pendingFiles,
  sourceStatus,
  file,
} from "./data";
import { initialSearch, SearchState, outstanding } from "./workspace";
import { useTask } from "./use-task";
import { Overview } from "./overview";
import { Records } from "./panels";
import { FileList } from "./files";
import { Archive, Setup } from "./management";
import { MatchMemory } from "./match-memory";
import { Checks } from "./checks";
import { ScopePanel } from "./scope";
import { PairingPanel } from "./pairing";
import { TrackingPanel } from "./tracking";
import { MonthEnd, Requests } from "./month-end";
import {
  ListChecks,
  Link2,
  CalendarCheck,
  ClipboardList,
  Mail,
} from "lucide-react";
import { Review } from "./review";
import { NewMonth, ImportDialog, AppendDialog, ExportDialog } from "./dialogs";
import {
  Projects,
  ProjectActions,
  Emblem,
  EmptyProject,
  EmptyMonth,
} from "./projects";
import "./style.css";
import "./theme.css";
import "./projects.css";

const menu = [
  ["home", "月度工作台", PanelTop],
  ["checks", "账户核对", Scale],
  ["review", "原件复核", ScanLine],
  ["tracking", "未达跟踪", ListChecks],
  ["scope", "应对账清单", ClipboardList],
  ["pairing", "核对长短账号", Link2],
  ["requests", "补件清单", Mail],
  ["closing", "月结与版本", CalendarCheck],
  ["files", "文件清单", Files],
  ["bank", "银行对账单", Landmark],
  ["form", "余额调节表", FileSpreadsheet],
  ["accounts", "账户档案", BookUser],
  ["memory", "匹配记忆", Link2],
  ["history", "月份记录", History],
  ["settings", "系统设置", Settings],
] as const;
const title = (v: View) => menu.find((m) => m[0] === v)?.[1];
function Desk({
  project,
  switching,
  switchProject,
  closeProject,
  reload,
}: ProjectActions) {
  const { message: toast } = AntApp.useApp();
  const desk = useTask();
  const { task, setTask, run, problem } = desk;
  const busy = switching ? "正在切换项目…" : desk.busy;
  const [view, navigate] = useState<View>("home");
  const [origin, rememberOrigin] = useState<View>("home");
  const [selection, select] = useState<string>();
  const [popup, setPopup] = useState<"project" | "files" | "settings">();
  const [editing, setEditing] = useState(false);
  const adding = useRef(false);
  const [creating, create] = useState(false);
  const [exporting, showExport] = useState(false);
  const [search, change] = useState(initialSearch);
  const [fileCompany, filterFiles] = useState("");
  const summary = desk.snapshot?.value;
  const issues = summary ? outstanding(summary.checks) : 0;
  const queue = task ? candidates(task) : [];
  const active = task?.rows.find((r) => r.id === selection) ?? queue[0];
  const complete = task && done(task);
  const alerts =
    task?.docs.flatMap((d, index) => {
      if (!d.selected) return [];
      const issue = sourceStatus(task, index);
      return issue ? [d.company + " · " + file(d) + " · " + issue.message] : [];
    }) ?? [];
  const waiting = task ? pendingFiles(task) : [];
  const { refreshSources } = desk;
  useEffect(() => {
    if (view === "files") void refreshSources();
  }, [view, task?.id, refreshSources]);
  useEffect(() => {
    if (busy || exporting || desk.preview || desk.choosing) return;
    const focus = () => void refreshSources();
    window.addEventListener("focus", focus);
    return () => window.removeEventListener("focus", focus);
  }, [busy, exporting, desk.preview, desk.choosing, refreshSources]);
  function guard(fn: () => void) {
    if (busy) return;
    if (editing) toast.warning("请先保存修改，或在当前页面撤销修改");
    else {
      setPopup(undefined);
      fn();
    }
  }
  function go(target: View) {
    setPopup(undefined);
    filterFiles("");
    select(undefined);
    if (target === "review") rememberOrigin("home");
    if (["history", "accounts", "settings"].includes(target))
      desk.refresh().catch(problem);
    if (target === "checks") change(initialSearch);
    navigate(target);
  }
  function inspect(values: Partial<SearchState> = {}) {
    change({ ...initialSearch, ...values });
    navigate("checks");
  }
  function switchTask(t: Task) {
    desk.activate(t);
    change(initialSearch);
    rememberOrigin("home");
    go("home");
  }
  const load = (id: string) =>
    run(async () => switchTask(await api<Task>("get_task", { id })));
  const newMonth = (month: string) =>
    run(async () => {
      const t = await api<Task>("new_month", { month });
      create(false);
      switchTask(t);
      await desk.refresh();
    }, "正在打开月份…");
  const identify = (incoming?: Doc[], reopen = false) =>
    run(
      async () => {
        if (!task) return;
        const t = incoming
          ? await api<Task>("commit_import", {
              ...revision(task),
              docs: incoming,
              reopen,
            })
          : task;
        if (incoming) desk.activate(t);
        change(initialSearch);
        go("home");
        await desk.identify(t);
      },
      incoming ? "正在归档原件…" : "正在准备识别…",
    );
  const folder = (kind: "project" | "month") =>
    guard(() => {
      void api<void>(
        "open_location",
        kind === "month" ? { kind, month: task?.month } : { kind },
      ).catch(problem);
    });
  const scan = () => guard(() => desk.previewImport("scan", () => go("files")));
  const append = () => guard(desk.append);
  const open = (row: Row) => {
    if (view !== "review") rememberOrigin(view);
    else if (origin === "checks")
      change({
        ...search,
        focus: [row.id, ...search.focus.filter((x) => x !== row.id)],
      });
    select(row.id);
    navigate("review");
  };
  const back = () => {
    select(undefined);
    navigate(origin);
  };
  function advance(t: Task, row: Row) {
    const todo = candidates(t).filter((r) => r.id !== row.id);
    const pos = t.rows.findIndex((r) => r.id === row.id);
    const next =
      todo.find((r) => row.conflict?.includes(r.id)) ??
      todo.find((r) => t.rows.indexOf(r) > pos) ??
      todo[0];
    if (origin === "checks") {
      // Account corrections may split or merge a group. Prefer the edited row.
      change({
        ...search,
        focus: [row.id, ...search.focus.filter((id) => id !== row.id)],
      });
      back();
    } else if (origin === "pairing" || origin === "scope") back();
    else if (next) select(next.id);
    else back();
  }
  async function confirmIntraday(bankIds: string[]) {
    if (!task || !active || !bankIds.includes(active.id))
      throw Error("当前记录已变化，请重新打开原件");
    const t = await api<Task>("confirm_intraday", {
      ...revision(task),
      bankIds,
    });
    setTask(t);
    advance(t, active);
    toast.success(`已确认本页 ${bankIds.length} 户的期末余额并重新对账`);
  }
  async function save(row: Row, action: string, remember = false) {
    const t = await desk.review(row, action, remember);
    if (action === "add") open(t.rows.at(-1)!);
    else if (action !== "draft") {
      advance(t, row);
      const removed = t.rows.filter(
        (r) =>
          r.duplicate_of &&
          !task?.rows.some((old) => old.id === r.id && old.duplicate_of),
      ).length;
      toast.success(
        removed
          ? `同页去重 ${removed} 条，已保留原记录，可在已排除中恢复`
          : action === "choose"
            ? row.conflict_kind === "duplicate"
              ? "已合并重复记录，其他来源可在已排除中恢复"
              : "已选用当前记录，其他记录已排除"
            : action === "exclude"
              ? "已排除，可在记录表中恢复"
              : action === "restore"
                ? "已恢复到待复核清单"
                : "确认已保存",
      );
    }
    return t;
  }
  const add = async (source: number, page = 1) => {
    if (adding.current || !task) return;
    adding.current = true;
    try {
      const blank = desk.blankRecord(source, page);
      if (blank) {
        open(blank);
        toast.info("已打开本页未填写的新增记录");
        return;
      }
      await save(
        { id: "", source, page, end_page: page, state: "draft" } as Row,
        "add",
      );
    } catch (e) {
      problem(e);
    } finally {
      adding.current = false;
    }
  };
  const showRecords =
    view === "bank" || view === "form"
      ? view
      : view === "review" && (origin === "bank" || origin === "form")
        ? origin
        : undefined;

  function content() {
    if (view === "memory")
      return <MatchMemory onChanged={desk.refreshSnapshot} />;
    if (view === "history") return <Archive items={desk.history} load={load} />;
    if (view === "settings" || view === "accounts")
      return (
        <Setup
          settings={view === "settings"}
          project={project}
          run={run}
          reload={reload}
          folder={() => folder("project")}
          config={desk.config}
          refresh={desk.refresh}
        />
      );
    if (!task)
      return busy ? (
        <section className="empty">
          <Spin />
        </section>
      ) : desk.startupError ? (
        <section className="empty">
          <h1>项目读取失败</h1>
          <p>{desk.startupError}</p>
          <Button onClick={reload}>重新读取</Button>
        </section>
      ) : (
        <EmptyProject
          name={project.name}
          busy={!!busy}
          start={() => create(true)}
        />
      );
    if (
      !task.docs.some((d) => d.selected) &&
      view === "home" &&
      !summary?.tracking.changed?.length &&
      !task.scope?.confirmed
    ) {
      return (
        <EmptyMonth
          task={task}
          busy={!!busy}
          append={append}
          scan={scan}
          scope={() => go("scope")}
          files={() => go("files")}
          folder={() => folder("month")}
        />
      );
    }
    if (view === "files" || (view === "home" && !complete))
      return (
        <FileList
          task={task}
          run={run}
          refreshSources={refreshSources}
          changed={(next) => {
            setTask(next);
            navigate("files");
          }}
          company={fileCompany}
          filterFiles={filterFiles}
          busy={!!busy}
          scan={scan}
          folder={() => folder("month")}
          open={open}
          add={add}
          start={() => identify()}
          retry={desk.retry}
          relink={desk.relink}
          append={append}
        />
      );
    if (view === "review")
      return active ? (
        <Review
          key={task.id + "-" + active.id}
          task={task}
          row={active}
          checks={summary?.checks}
          confirmIntraday={confirmIntraday}
          setEditing={setEditing}
          open={open}
          save={save}
          add={add}
          back={back}
          returnLabel={
            origin === "checks" ? "返回对账明细" : "返回" + title(origin)
          }
        />
      ) : (
        <section className="empty">
          <ShieldCheck size={46} />
          <h1>当前没有待复核记录</h1>
          <Button onClick={() => go("home")}>返回工作台</Button>
        </section>
      );
    if (showRecords) return null;
    if (!complete)
      return (
        <section className="empty">
          <Files size={36} />
          <h1>请先完成单据识别</h1>
          <Button onClick={() => go("home")}>核对文件清单</Button>
        </section>
      );
    if (desk.snapshot?.error)
      return (
        <section className="empty">
          <p className="notice danger">{desk.snapshot.error}</p>
          <Button onClick={() => load(task.id)}>重新加载任务</Button>
        </section>
      );
    if (!summary)
      return (
        <section className="empty">
          <Spin />
          <p>正在核对月末余额…</p>
        </section>
      );
    const shared = { task, setTask, back: () => go("home"), setEditing };
    if (view === "scope")
      return (
        <ScopePanel
          {...shared}
          summary={summary.scope}
          reviewRecord={(id) => {
            const row = task.rows.find((r) => r.id === id);
            if (row) open(row);
            else toast.warning("原件记录已更新，请重新打开本月清单");
          }}
        />
      );
    if (view === "pairing")
      return <PairingPanel {...shared} pairs={summary.pairs} open={open} />;
    if (view === "tracking")
      return (
        <TrackingPanel
          {...shared}
          summary={summary.tracking}
          checks={summary.checks}
        />
      );
    if (view === "closing")
      return (
        <MonthEnd {...shared} snapshot={summary} go={go} inspect={inspect} />
      );
    if (view === "requests")
      return (
        <Requests {...shared} snapshot={summary} go={go} append={append} />
      );
    if (view === "checks")
      return (
        <Checks
          editing={editing}
          setEditing={setEditing}
          items={summary.checks}
          manual={summary.manual}
          combined={summary.combined}
          search={search}
          change={change}
          task={task}
          setTask={setTask}
          open={open}
          append={append}
        />
      );
    return (
      <Overview
        task={task}
        snapshot={summary}
        go={go}
        inspect={inspect}
        append={append}
        scan={scan}
        companyFiles={(key) => {
          go("files");
          filterFiles(key);
        }}
      />
    );
  }
  return (
    <div className="shell">
      <header
        className="topbar"
        onKeyDown={(e) => {
          if (e.key === "Escape") setPopup(undefined);
        }}
        onBlur={(e) => {
          if (!e.currentTarget.contains(e.relatedTarget)) setPopup(undefined);
        }}
      >
        <div className="navDropdown projectDrop">
          <button
            className="brand"
            aria-label="返回月度工作台"
            disabled={!!busy}
            onClick={() => guard(() => go("home"))}
          >
            <Emblem />
          </button>
          <button
            className="projectTrigger"
            aria-label="项目菜单"
            disabled={!!busy}
            aria-expanded={popup === "project"}
            title={project.name}
            onClick={() =>
              setPopup(popup === "project" ? undefined : "project")
            }
          >
            <strong>{project.name}</strong>
            <ChevronDown size={14} />
          </button>
          <button
            className="projectFolder"
            disabled={!!busy}
            title="打开项目目录"
            aria-label="打开项目目录"
            onClick={() => folder("project")}
          >
            <Folder size={17} />
          </button>
          {popup === "project" && (
            <div className="navMenu projectMenu">
              <div>
                <b>{project.name}</b>
                <small>{project.root}</small>
              </div>
              {task && (
                <button onClick={() => folder("month")}>
                  <CalendarDays size={16} />
                  打开当月目录
                </button>
              )}
              <button onClick={() => folder("project")}>
                <FolderOpen size={16} />
                打开项目目录
              </button>
              <button onClick={() => guard(() => go("settings"))}>
                <Settings size={16} />
                备份与迁移
              </button>
              <hr />
              <button onClick={() => guard(switchProject)}>
                <FolderSync size={16} />
                切换项目
              </button>
              <button onClick={() => guard(closeProject)}>
                <LogOut size={16} />
                关闭项目
              </button>
            </div>
          )}
        </div>
        <nav aria-label="主菜单">
          {menu.slice(0, 4).map(([v, label, Icon]) => {
            const count = v === "checks" ? issues : 0;
            return (
              <button
                className="navItem"
                key={v}
                disabled={!!busy || (!task && v !== "home")}
                aria-current={v === view ? "page" : undefined}
                onClick={() => guard(() => go(v))}
              >
                <Icon size={17} />
                {label}
                {count > 0 && (
                  <b title={v === "checks" ? "异常组数" : "待复核条数"}>
                    {count}
                    {v === "checks" ? "组" : "条"}
                  </b>
                )}
              </button>
            );
          })}
          {(["files", "settings"] as const).map((name) => {
            const files = name === "files";
            const list = files ? menu.slice(4, 11) : menu.slice(11);
            const selected = list.some(([v]) => v === view);
            return (
              <div key={name} className="navDropdown">
                <button
                  className="navItem"
                  aria-current={selected ? "page" : undefined}
                  disabled={!!busy || (!task && files)}
                  aria-expanded={popup === name}
                  onClick={() => setPopup(popup === name ? undefined : name)}
                >
                  {files ? (
                    <FolderOpen size={17} />
                  ) : (
                    <SlidersHorizontal size={16} />
                  )}
                  {files ? "单据与档案" : "管理"}
                  <ChevronDown size={14} />
                </button>
                {popup === name && (
                  <div className="navMenu">
                    {list.map(([v, label, Icon]) => (
                      <button
                        key={v}
                        aria-current={v === view ? "page" : undefined}
                        onClick={() => guard(() => go(v))}
                      >
                        <Icon size={16} />
                        {label}
                      </button>
                    ))}
                  </div>
                )}
              </div>
            );
          })}
        </nav>
        <div className="grow" />
        {task && (
          <button
            className="period"
            title="切换月份"
            disabled={!!busy}
            onClick={() => guard(() => go("history"))}
          >
            <CalendarDays size={16} />
            {task.month.replace("-", " 年 ")} 月<ChevronDown size={14} />
          </button>
        )}
        {(task || view !== "home") && (
          <Button
            disabled={!!busy}
            icon={<Plus size={17} />}
            onClick={() =>
              guard(() => {
                void desk.refresh().catch(problem);
                create(true);
              })
            }
          >
            新建月份
          </Button>
        )}
        {task && (
          <Button
            type="primary"
            disabled={!!busy || !summary}
            icon={<ArrowDownToLine size={16} />}
            onClick={() => guard(() => showExport(true))}
          >
            导出 Excel
          </Button>
        )}
      </header>
      <main>
        {busy && (
          <div className="running" role="status">
            <span>{busy}</span>
            {busy.startsWith("正在识别") && (
              <Button
                size="small"
                disabled={desk.paused}
                onClick={desk.requestPause}
              >
                {desk.paused ? "本文件结束后暂停" : "暂停"}
              </Button>
            )}
          </div>
        )}
        {!!task?.retention_warnings?.length && (
          <div className="sourceIssue">
            <details>
              <summary>
                {task.retention_warnings.length}{" "}
                份原件未能留存副本，请保留外部原件，检查磁盘空间和权限后重新打开本月
              </summary>
              {task.retention_warnings.map((warning, index) => (
                <p key={index}>{warning}</p>
              ))}
            </details>
          </div>
        )}
        {!!(alerts.length || waiting.length) && (
          <div className="sourceIssue">
            <details>
              <summary>
                {[
                  alerts.length && alerts.length + " 份原件无法验证",
                  waiting.length && waiting.length + " 份原件待换新",
                ]
                  .filter(Boolean)
                  .join(" · ")}
                ，请在文件清单中处理
              </summary>
              {alerts.map((v, i) => (
                <p key={i}>{v}</p>
              ))}
              {waiting.map((d) => (
                <p key={d.path}>
                  {d.company} · {file(d)} · 待换新
                </p>
              ))}
            </details>
            <button disabled={!!busy} onClick={() => guard(() => go("files"))}>
              文件清单
            </button>
          </div>
        )}
        {task && showRecords && (
          <div className={view === "review" ? "storedTable" : "activeTable"}>
            <Records
              key={task.id + showRecords}
              task={task}
              kind={showRecords}
              open={open}
              add={add}
              lookup={summary ? (r) => inspect({ focus: [r.id] }) : undefined}
            />
          </div>
        )}
        {content()}
      </main>
      {creating && (
        <NewMonth
          busy={!!busy}
          close={() => create(false)}
          create={newMonth}
          existing={desk.history.map((h) => h.month)}
        />
      )}
      {desk.choosing && (
        <ImportDialog
          busy={!!busy}
          close={() => desk.choose(false)}
          choose={desk.previewImport}
        />
      )}
      {desk.preview && task && (
        <AppendDialog
          task={task}
          initial={desk.preview}
          busy={!!busy}
          close={() => desk.stage(undefined)}
          submit={identify}
        />
      )}
      {exporting && task && summary && (
        <ExportDialog
          task={task}
          snapshot={summary}
          files={() => {
            showExport(false);
            go("files");
          }}
          close={() => showExport(false)}
        />
      )}
    </div>
  );
}

createRoot(document.getElementById("root")!).render(
  <ConfigProvider
    locale={zhCN}
    theme={{
      token: {
        colorPrimary: "#106552",
        colorLink: "#106552",
        colorText: "#172e29",
        colorBorder: "#d5dfd9",
        controlOutline: "rgba(16,101,82,.14)",
        borderRadius: 6,
        fontFamily: '"Microsoft YaHei UI", "Segoe UI",sans-serif',
        controlHeight: 36,
      },
    }}
  >
    <AntApp>
      <Projects Desk={Desk} />
    </AntApp>
  </ConfigProvider>,
);
