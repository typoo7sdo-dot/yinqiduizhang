import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { App, Select } from "antd";
import { FileRead, type ImportProgress } from "./file-read";
import {
  errorText,
  monthLabel,
  ocrProfiles,
  recognition,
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
  type OcrProfile,
  type PickMode,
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
  const [progress, setProgress] = useState<ImportProgress>();
  const [result, setResult] = useState<ImportSummary>();
  const [showResult, setShowResult] = useState(false);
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
    setShowResult(false);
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

  async function reparse(source: string, file: string) {
    if (!data || !scope || locked.current) return;
    const sameFile = data.rows.filter((row) => row.source === source);
    if (!sameFile.length) return;
    // A single protected row blocks replacement of the whole file.
    // Rust repeats this check against the saved entries and revision.
    if (
      sameFile.some(
        (row) =>
          row.status === "confirmed" ||
          row.status === "excluded" ||
          row.id.startsWith("manual:"),
      )
    ) {
      modal.info({
        title: "已保留人工处理结果",
        content: (
          <>
            <p className="break">{file}</p>
            <p>这份原件含已确认、手工补录或已排除的记录，不能整份重新识别。</p>
          </>
        ),
        okText: "知道了",
      });
      return;
    }
    const pdf = /\.pdf$/i.test(file);
    const prior = recognition(sameFile);
    let ocrProfile: OcrProfile = "auto";
    const proceed = await modal.confirm({
      title: "重新识别整份原件",
      width: 504,
      content: (
        <>
          <p className="break">
            <bdi>{file}</bdi> · 共 {sameFile.length} 条记录
          </p>
          {prior && <p className="small">原识别结果　{prior}</p>}
          {pdf && (
            <div className="ocr-choice">
              <label htmlFor="ocr-profile">扫描页文字类型</label>
              <Select<OcrProfile>
                id="ocr-profile"
                defaultValue="auto"
                options={[...ocrProfiles]}
                onChange={(value) => {
                  ocrProfile = value;
                }}
              />
              <small>
                仅用于扫描页，文字层仍按原文读取。部分特殊字符可能识别不准，请核对账号、金额和负号。
              </small>
            </div>
          )}
          <p>
            本机离线处理，成功后替换整份文件中未确认的结果。有人工处理记录时会保留原结果。
          </p>
        </>
      ),
      okText: "确认重新识别",
      cancelText: "取消",
    });
    if (proceed)
      return run("正在重新识别", async () => {
        const next = await invoke<Snapshot>("lite_reparse", {
          ...scope,
          rev: data.rev,
          source,
          ...(pdf && { ocrProfile }),
        });
        update(next);
        const method = recognition(
          next.rows.filter((r) => r.source === source),
        );
        void message.success(
          ["已重新识别", method, "请核对最新结果"].filter(Boolean).join(" · "),
        );
      });
  }

  const pick = (mode: PickMode) =>
    run(mode === "scan" ? "正在扫描" : "正在选择", async () => {
      if (!scope || !project || !data) return;
      const files = await invoke<
        { token: string; file: string; skip?: string }[]
      >("lite_pick", { ...scope, mode });
      if (!files.length) {
        if (mode === "scan") void message.info("当月原件目录没有新增对账单");
        return;
      }
      stop.current = false;
      const startedAt = performance.now();
      const report: ImportSummary = {
        done: 0,
        total: files.length,
        added: 0,
        notes: [],
      };
      try {
        for (const { token, file, skip } of files) {
          if (stop.current) break;
          const current = new FileRead(file, { ...scope, token });
          setProgress({
            current,
            startedAt,
            done: report.done,
            total: report.total,
            added: report.added,
            pausing: false,
          });
          try {
            const note = skip
              ? { added: 0, message: skip, source: "" }
              : await current.read();
            report.added += note.added;
            report.notes.push({
              file,
              added: note.added,
              source: note.source,
              kind: note.added ? "added" : "skipped",
              message: note.message || (note.added ? "" : "未提取到新记录"),
            });
          } catch (e) {
            report.notes.push({
              file,
              kind: "failed",
              added: 0,
              message: errorText(e),
            });
          }
          report.done++;
        }
        for (const { file } of files.slice(report.done))
          report.notes.push({
            file,
            kind: "stopped",
            added: 0,
            message: "已停止导入，可重新选择",
          });
        setProgress({
          startedAt,
          done: report.done,
          total: report.total,
          added: report.added,
          pausing: stop.current,
        });
        const next = await snapshot(project);
        if (next) {
          update(next);
          const prior = new Set(data.rows.map((r) => r.id));
          const added = next.rows.filter((r) => !prior.has(r.id));
          report.counts = summary(added);
          const groups = new Map<string, Snapshot["rows"]>();
          for (const row of added) {
            const group = groups.get(row.source) || [];
            group.push(row);
            groups.set(row.source, group);
          }
          for (const note of report.notes) {
            if (note.kind !== "added" || !note.source) continue;
            const rows = groups.get(note.source) || [];
            const byFile = summary(rows);
            note.message = [
              recognition(rows),
              byFile.ready && "已完成 " + byFile.ready + " 条",
              byFile.pending && "待复核 " + byFile.pending + " 条",
              byFile.history && "历史日结 " + byFile.history + " 条",
              note.message,
            ]
              .filter(Boolean)
              .join(" · ");
          }
        }
      } finally {
        setProgress(undefined);
      }
      setResult(report);
      if (report.total > 1 || !report.added) setShowResult(true);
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
    reparse,
    progress,
    result: showResult ? result : undefined,
    hasResult: !!result,
    openResult: () => setShowResult(true),
    receipt,
    saveExcel,
    previewRegister,
    commitRegister,
    open,
    closeResult: () => setShowResult(false),
    closeReceipt: () => setReceipt(undefined),
  };
}
export type Desk = ReturnType<typeof useDesk>;
