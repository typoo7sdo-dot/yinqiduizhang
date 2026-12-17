import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { App } from "antd";
import {
  errorText,
  monthLabel,
  summary,
  type Change,
  type Home,
  type NewProject,
  type Project,
  type ExportResult,
  type ExportKind,
  type RegisterPreview,
  type ImportSummary,
  type OpenTarget,
  type PickMode,
  type Progress,
  type Snapshot,
} from "./model";

export function useDesk() {
  const { message, modal } = App.useApp();
  const [home, setHome] = useState<Home>();
  const project = home?.active ?? null;
  const scope = project && { session: project.session, month: project.last };
  const [data, setData] = useState<Snapshot>();
  const [error, setError] = useState("");
  const [busy, setBusy] = useState("");
  const [progress, setProgress] = useState<Progress>();
  const [result, setResult] = useState<ImportSummary>();
  const [receipt, setReceipt] = useState<ExportResult>();
  const stop = useRef(false);
  const locked = useRef(false);
  async function run<T>(label: string, work: () => Promise<T>) {
    if (locked.current) return;
    locked.current = true;
    setBusy(label);
    try {
      return await work();
    } catch (e) {
      void message.error({ content: errorText(e), duration: 6 });
    } finally {
      setBusy("");
      locked.current = false;
    }
  }
  async function snapshot(selected: Project) {
    try {
      const next = await invoke<Snapshot>("lite_snapshot", {
        session: selected.session,
        month: selected.last,
      });
      if (next.month !== selected.last) throw Error("月份已切换，请重新载入");
      setData(next);
      setError("");
      return next;
    } catch (e) {
      setError(errorText(e));
      setData(undefined);
    }
  }
  async function activate(next: Home) {
    setData(undefined);
    setResult(undefined);
    setReceipt(undefined);
    setError("");
    setHome(next);
    if (next.active) await snapshot(next.active);
  }
  async function refreshHome() {
    try {
      await activate(await invoke<Home>("lite_home"));
    } catch (e) {
      setError(errorText(e));
      setHome(undefined);
      setData(undefined);
    }
  }
  const reload = () => run("正在载入", refreshHome);
  useEffect(() => {
    void reload();
  }, []);
  async function switchTo(selected: Project | null) {
    if (!selected || !home) return false;
    await activate({ ...home, active: selected });
    return true;
  }
  const openProject = (options: NewProject) =>
    run("正在打开项目", async () =>
      switchTo(
        await invoke<Project | null>("lite_project", {
          session: project?.session ?? null,
          ...options,
        }),
      ),
    );
  const closeProject = () =>
    run("正在关闭项目", async () => {
      if (!project) return;
      await invoke("lite_close", { session: project.session });
      await refreshHome();
    });
  const chooseMonth = (month: string) =>
    run("正在载入月份", async () => {
      if (!project) return;
      return switchTo(
        await invoke<Project>("lite_month", {
          session: project.session,
          month,
        }),
      );
    });
  const backup = () =>
    run("正在备份", async () => {
      if (!project) return;
      const path = await invoke<string>("lite_backup", {
        session: project.session,
      });
      modal.success({
        title: "已备份项目数据库",
        content: (
          <>
            <p className="break">{path}</p>
            <p>如需备份原件和导出文件，请关闭项目后复制整个项目文件夹。</p>
          </>
        ),
        okText: "完成",
      });
    });
  function update(next: Snapshot) {
    if (data && next.month) {
      const known = new Set(data.accounts.map((a) => a.id));
      for (const a of next.accounts) if (a.closed) known.add(a.id);
      const additions = next.receipts.filter(
        (r) => !r.expected && !known.has(r.account_id),
      );
      if (additions.length)
        void message.info({
          content:
            "有 " +
            additions.length +
            " 个新账户未列入本月应收，请在「应收清单」中勾选。",
          duration: 6,
        });
    }
    setData(next);
    return next;
  }
  const previewRegister = (kind: "excel" | "history") =>
    run("正在核对台账", async () => {
      if (!scope || !data) return;
      return invoke<RegisterPreview | null>("lite_register_preview", {
        ...scope,
        rev: data.rev,
        kind,
      });
    });
  const commitRegister = (token: string, lines: number[]) =>
    run("正在导入台账", async () => {
      if (!scope || !data) return;
      return update(
        await invoke<Snapshot>("lite_register_commit", {
          ...scope,
          rev: data.rev,
          token,
          lines,
        }),
      );
    });
  const apply = (payload: Change) =>
    run("正在保存", async () => {
      if (!data || !scope) return;
      const next = await invoke<Snapshot>("lite_action", {
        ...scope,
        rev: data.rev,
        payload,
      });
      return update(next);
    });

  const pick = (mode: PickMode) =>
    run(mode === "scan" ? "正在扫描" : "正在选择", async () => {
      if (!scope || !project || !data) return;
      const files = await invoke<{ token: string; file: string }[]>(
        "lite_pick",
        { ...scope, mode },
      );
      if (!files.length) {
        if (mode === "scan") void message.info("当月原件目录没有新增对账单");
        return;
      }
      stop.current = false;
      const report: ImportSummary = {
        done: 0,
        total: files.length,
        added: 0,
        notes: [],
      };
      try {
        for (const { token, file } of files) {
          if (stop.current) break;
          setProgress({
            file,
            done: report.done,
            total: report.total,
            added: report.added,
            pausing: false,
          });
          try {
            const note = await invoke<{ added: number; message: string }>(
              "lite_read",
              { ...scope, token },
            );
            report.added += note.added;
            if (note.message || !note.added)
              report.notes.push({
                file,
                message: note.message || "未提取到新记录",
              });
          } catch (e) {
            report.notes.push({ file, message: errorText(e) });
          }
          report.done++;
        }
        const next = await snapshot(project);
        if (next) update(next);
      } finally {
        setProgress(undefined);
      }
      if (report.notes.length || report.done < report.total) setResult(report);
      else
        void message.success(
          "已读取 " + report.done + " 份文件，新增 " + report.added + " 条记录",
        );
    });
  function pause() {
    stop.current = true;
    setProgress((p) => p && { ...p, pausing: true });
  }
  async function saveExcel(filtered = false, kind: ExportKind = "standard") {
    if (!data || !scope || locked.current) return;
    const { ready, pending, excluded } = summary(data.rows);
    const statements = kind === "standard" || kind === "details";
    if (statements && !ready) return;
    if (statements && (pending || excluded || filtered)) {
      const yes = await modal.confirm({
        title: "导出 " + ready + " 条可用记录？",
        content: (
          <>
            {filtered && (
              <p>
                导出范围是{monthLabel(data.month)}
                全部可用记录，不受当前搜索和筛选影响。
              </p>
            )}
            {!!(pending + excluded) && (
              <p>
                跳过{pending ? "待复核 " + pending + " 条" : ""}
                {pending && excluded ? "、" : ""}
                {excluded ? "已排除 " + excluded + " 条" : ""}
                。有冲突的整组记录均不导出。
              </p>
            )}
            <p>
              {kind === "standard"
                ? "Excel 仅含开户行、账号、余额、日期四列。"
                : "明细另含开户单位和币种，未补全的信息留空。"}
            </p>
          </>
        ),
        okText: pending || excluded ? "确认部分导出" : "确认导出",
        cancelText: "返回",
      });
      if (!yes) return;
    }
    return run("正在导出", async () => {
      const receipt = await invoke<ExportResult>("lite_export", {
        ...scope,
        rev: data.rev,
        kind,
        partial: statements && (pending > 0 || excluded > 0),
      });
      setReceipt({ ...receipt, kind });
    });
  }
  const open = (kind: OpenTarget) =>
    run("正在打开", () => invoke("lite_open", { ...scope, kind }));
  return {
    home,
    project,
    scope,
    openProject,
    closeProject,
    chooseMonth,
    backup,
    data,
    error,
    reload,
    busy,
    pick,
    pause,
    apply,
    progress,
    result,
    receipt,
    saveExcel,
    previewRegister,
    commitRegister,
    open,
    closeResult: () => setResult(undefined),
    closeReceipt: () => setReceipt(undefined),
  };
}
export type Desk = ReturnType<typeof useDesk>;
