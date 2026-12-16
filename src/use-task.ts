import { useEffect, useRef, useState } from "react";
import { App } from "antd";
import {
  api,
  revision,
  Task,
  Row,
  Doc,
  Summary,
  Config,
  done,
  file,
  candidates,
  message,
} from "./data";
import { useSnapshot } from "./workspace";

export type ImportMode = "folder" | "files" | "scan";

export function useTask() {
  const { message: toast, modal } = App.useApp();
  const [history, setHistory] = useState<Summary[]>([]);
  const [config, setConfig] = useState<Config>();
  const [task, set] = useState<Task>();
  const [startupError, setStartupError] = useState("");
  const current = useRef<Task | undefined>(undefined);
  const setTask = (value: Task) => {
    const prior = current.current;
    if (
      value.source_issues === undefined &&
      prior?.id === value.id &&
      prior.source_issues?.length
    ) {
      value = { ...value, source_issues: prior.source_issues };
    }
    const folded = value.rows.filter(
      (r) => r.state === "excluded" && r.duplicate_of,
    ).length;
    if (folded && prior?.id !== value.id) {
      toast.info(`本月同页去重 ${folded} 条，可在已排除中查看和恢复`);
    }
    current.current = value;
    set(value);
  };
  const [memoryRevision, refreshMemory] = useState(0);
  const snapshot = useSnapshot(task, memoryRevision);
  const [busy, setBusy] = useState("正在打开项目…");
  const [paused, pause] = useState(false);
  const stop = useRef(false),
    lock = useRef(false);
  const [preview, stage] = useState<Doc[]>();
  const [choosing, choose] = useState(false);
  const problem = (e: unknown) =>
    toast.error({ content: message(e), duration: 6 });
  const refresh = async () => {
    const [cfg, rows] = await Promise.all([
      api<Config>("settings"),
      api<Summary[]>("history"),
    ]);
    setConfig(cfg);
    setHistory(rows);
    return rows;
  };
  async function run(f: () => Promise<void>, label = "正在读取…") {
    if (lock.current) return;
    lock.current = true;
    setBusy(label);
    try {
      await f();
    } catch (e) {
      problem(e);
    } finally {
      lock.current = false;
      setBusy("");
    }
  }
  useEffect(() => {
    void run(async () => {
      try {
        const rows = await refresh();
        if (rows.length)
          setTask(await api<Task>("get_task", { id: rows[0].id }));
      } catch (e) {
        setStartupError(message(e));
      }
    });
  }, []);
  async function identify(source: Task, forceIndex?: number) {
    stop.current = false;
    pause(false);
    let t = source;
    for (const [index, d] of t.docs.entries()) {
      if (stop.current) break;
      if (
        !d.selected ||
        (forceIndex === undefined ? d.done : forceIndex !== index)
      )
        continue;
      setBusy("正在识别 · " + d.company + " / " + file(d));
      t = await api<Task>("process_doc", {
        ...revision(t),
        index,
        force: forceIndex !== undefined,
      });
      setTask(t);
    }
    if (done(t))
      toast.success("识别完成，" + candidates(t).length + " 条单据待复核");
    else toast.info("进度已保存在本机，可继续识别");
    return t;
  }
  const retry = (index: number) =>
    modal.confirm({
      title: "重新识别整份原件？",
      content:
        "将替换该文件的全部提取结果、人工修改和补录。原记录保留在操作日志中。",
      okText: "重新识别",
      cancelText: "取消",
      onOk: () =>
        run(async () => {
          if (task) await identify(task, index);
        }),
    });
  const relink = (index: number) =>
    run(async () => {
      if (!task) return;
      const t = await api<Task | null>("relocate", {
        ...revision(task),
        index,
      });
      if (t) {
        setTask(t);
        toast.success("已验证原件指纹并恢复关联");
      }
    });
  const append = () => choose(true);
  const previewImport = (mode: ImportMode) =>
    run(
      async () => {
        if (!task) return;
        const docs = await api<Doc[] | null>("preview_import", {
          ...revision(task),
          mode,
        });
        if (!docs) return;
        choose(false);
        if (!docs.length) {
          toast.info(
            mode === "scan"
              ? "当月目录中没有新增单据"
              : "没有找到可导入的 PDF 或 Excel 单据",
          );
          return;
        }
        if (
          mode === "scan" &&
          docs.every((d) => !d.selected && d.error?.includes("重复"))
        ) {
          toast.info(
            "当月目录中没有新增单据，已跳过 " + docs.length + " 份重复原件",
          );
          return;
        }
        stage(docs);
      },
      mode === "scan" ? "正在扫描当月目录…" : "正在检查文件及重复原件…",
    );
  // A draft can be committed just before "add". Use the returned revision even
  // when both operations belong to the same React event.
  async function review(row: Row, action: string, remember = false) {
    const t = current.current;
    if (!t || t.id !== task?.id) throw Error("当前任务已改变，请重新打开原件");
    const result = await api<Task>("review", {
      ...revision(t),
      row,
      action,
      remember,
    });
    setTask(result);
    return result;
  }
  const activate = (t: Task) => {
    setTask(t);
    stage(undefined);
    choose(false);
    pause(false);
  };
  return {
    task,
    blankRecord: (source: number, page: number) =>
      current.current?.rows.find(
        (r) =>
          r.source === source &&
          r.page === page &&
          r.state === "draft" &&
          r.id.startsWith("manual:") &&
          !r.account.trim() &&
          r.amounts.every((v) => !v.trim()),
      ),
    startupError,
    setTask,
    snapshot,
    refreshSnapshot: () => refreshMemory((n) => n + 1),
    activate,
    history,
    config,
    refresh,
    run,
    busy,
    preview,
    stage,
    choosing,
    choose,
    previewImport,
    append,
    retry,
    relink,
    paused,
    requestPause: () => {
      stop.current = true;
      pause(true);
    },
    review,
    identify,
    problem,
  };
}
