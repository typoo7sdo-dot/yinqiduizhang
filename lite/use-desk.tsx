import { useEffect, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { App } from "antd";
import {
  errorText,
  summary,
  type Change,
  type ExportResult,
  type ImportSummary,
  type OpenTarget,
  type PickMode,
  type Progress,
  type Snapshot,
} from "./model";

export function useDesk() {
  const { message, modal } = App.useApp();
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
  async function snapshot() {
    try {
      const next = await invoke<Snapshot>("lite_snapshot");
      setData(next);
      setError("");
      return next;
    } catch (e) {
      setError(errorText(e));
      setData(undefined);
    }
  }
  const reload = () => run("正在载入", snapshot);
  useEffect(() => {
    void reload();
  }, []);
  const apply = (payload: Change) =>
    run("正在保存", async () => {
      if (!data) return;
      const next = await invoke<Snapshot>("lite_action", {
        rev: data.rev,
        payload,
      });
      setData(next);
      return next;
    });

  const pick = (mode: PickMode) =>
    run("正在选择", async () => {
      const files = await invoke<{ token: string; file: string }[]>(
        "lite_pick",
        { mode },
      );
      if (!files.length) return;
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
              { token },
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
        await snapshot();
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
  async function saveExcel(filtered: boolean) {
    if (!data || locked.current) return;
    const { ready, pending, excluded } = summary(data.rows);
    if (!ready) return;
    if (pending || excluded || filtered) {
      const yes = await modal.confirm({
        title: "导出 " + ready + " 条可用记录？",
        content: (
          <>
            {filtered && (
              <p>导出范围是本批全部可用记录，不受当前搜索和筛选影响。</p>
            )}
            {!!(pending + excluded) && (
              <p>
                跳过{pending ? "待复核 " + pending + " 条" : ""}
                {pending && excluded ? "、" : ""}
                {excluded ? "已排除 " + excluded + " 条" : ""}
                。有冲突的整组记录均不导出。
              </p>
            )}
            <p>Excel 只保留账号、余额和日期三列。</p>
          </>
        ),
        okText: pending || excluded ? "确认部分导出" : "确认导出",
        cancelText: "返回",
      });
      if (!yes) return;
    }
    return run("正在导出", async () => {
      const receipt = await invoke<ExportResult>("lite_export", {
        rev: data.rev,
        partial: pending > 0 || excluded > 0,
      });
      setReceipt(receipt);
    });
  }
  const open = (kind: OpenTarget) =>
    run("正在打开", () => invoke("lite_open", { kind }));
  return {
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
    open,
    closeResult: () => setResult(undefined),
    closeReceipt: () => setReceipt(undefined),
  };
}
export type Desk = ReturnType<typeof useDesk>;
