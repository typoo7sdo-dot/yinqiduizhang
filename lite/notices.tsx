import { useEffect, useState, useSyncExternalStore } from "react";
import {
  canSkip,
  elapsed,
  remaining,
  type FileRead,
  type ImportProgress,
} from "./file-read";
import { Button, Input, Modal, Progress } from "antd";
import {
  FileCheck2,
  FolderOpen,
  FileSpreadsheet,
  Search,
  FileText,
  LoaderCircle,
  SkipForward,
} from "lucide-react";
import {
  includesQuery,
  type ImportLineResult,
  type ImportSummary,
} from "./model";
import type { Desk } from "./use-desk";

const kinds = {
  all: "全部",
  failed: "读取失败",
  skipped: "已跳过",
  added: "已导入",
  stopped: "未处理",
};

function Result({
  result,
  close,
}: {
  result: ImportSummary;
  close: () => void;
}) {
  const [query, setQuery] = useState("");
  const [filter, setFilter] = useState<ImportLineResult["kind"] | "all">("all");
  const counts = {
    all: result.total,
    added: 0,
    skipped: 0,
    failed: 0,
    stopped: 0,
  };
  for (const note of result.notes) counts[note.kind]++;
  const visible = result.notes.filter(
    (n) =>
      (filter === "all" || n.kind === filter) &&
      includesQuery(query, n.file, n.message),
  );
  return (
    <Modal
      open
      centered
      width={730}
      title={result.done < result.total ? "已停止导入" : "导入结果"}
      onCancel={close}
      footer={
        <Button type="primary" onClick={close}>
          完成
        </Button>
      }
    >
      <p>
        已处理 {result.done} / {result.total} 份文件，新增 {result.added}{" "}
        条记录。
      </p>
      {result.counts && result.added > 0 && (
        <div className="import-summary">
          <span>
            已完成 <b>{result.counts.ready}</b> 条
          </span>
          <span className={result.counts.pending ? "missing" : ""}>
            待复核 <b>{result.counts.pending}</b> 条
          </span>
          {!!result.counts.history && (
            <span>
              历史日结 <b>{result.counts.history}</b> 条
            </span>
          )}
        </div>
      )}
      {result.done < result.total && (
        <p className="muted">
          可重新选择文件夹继续导入，已读取的文件将自动跳过。
        </p>
      )}
      <div className="split result-tools">
        <div className="list-tabs" role="group" aria-label="按文件结果筛选">
          {(Object.keys(kinds) as (keyof typeof kinds)[])
            .filter((k) => counts[k] > 0)
            .map((k) => (
              <button
                key={k}
                aria-pressed={filter === k}
                onClick={() => setFilter(k)}
              >
                {kinds[k]}
                <span>{counts[k]}</span>
              </button>
            ))}
        </div>
        <Input
          size="small"
          placeholder="文件、语种或原因"
          prefix={<Search size={14} />}
          value={query}
          allowClear
          aria-label="搜索导入结果"
          onChange={(e) => setQuery(e.target.value)}
        />
      </div>
      <div className="note-list" tabIndex={0} key={filter + query}>
        {visible.map((item, i) => (
          <div key={i} className="split">
            <div className="break">
              <b>{item.file}</b>
              {item.message && <div className="muted">{item.message}</div>}
            </div>
            <span
              className={
                "status " +
                (item.kind === "failed"
                  ? "negative"
                  : item.kind === "added"
                    ? "ready"
                    : "muted")
              }
            >
              {item.added ? "新增 " + item.added + " 条" : kinds[item.kind]}
            </span>
          </div>
        ))}
        {!visible.length && <div className="muted">没有匹配的文件</div>}
      </div>
    </Modal>
  );
}

function ImportDialog({
  progress,
  pause,
}: {
  progress: ImportProgress;
  pause: () => void;
}) {
  const { current, done, total, pausing, added, startedAt } = progress;
  const [now, setNow] = useState(() => performance.now());
  useEffect(() => {
    const timer = window.setInterval(() => setNow(performance.now()), 1000);
    return () => window.clearInterval(timer);
  }, []);
  return (
    <Modal
      open
      centered
      width={508}
      closable={false}
      keyboard={false}
      maskClosable={false}
      title={pausing ? "完成当前文件后停止" : "正在读取对账单"}
      footer={null}
      className="import-dialog"
    >
      <div className="split small batch-progress">
        <span>
          已处理 {done} / {total} 份 · 新增 {added} 条记录
        </span>
        <span>本次已用 {elapsed(now - startedAt)}</span>
      </div>
      <Progress
        percent={(100 * done) / total}
        showInfo={false}
        strokeColor="#106552"
        aria-label="批次进度"
      />
      {current ? (
        <CurrentFile
          current={current}
          now={now}
          pausing={pausing}
          last={done + 1 === total}
          pause={pause}
        />
      ) : (
        <div role="status" className="line file-status">
          <LoaderCircle size={18} /> 正在汇总导入结果
        </div>
      )}
    </Modal>
  );
}

function CurrentFile({
  current,
  now,
  pausing,
  last,
  pause,
}: {
  current: FileRead;
  now: number;
  pausing: boolean;
  last: boolean;
  pause: () => void;
}) {
  const state = useSyncExternalStore(current.subscribe, current.snapshot);
  const { page, total, stage, skipping, error } = state;
  const saving = stage === "saving" || stage === "done";
  const action = stage === "ocr" ? "正在识别" : "正在读取";
  const label = skipping
    ? "正在跳过当前文件"
    : saving
      ? "正在保存结果"
      : page > 0
        ? `${action}第 ${page} / ${total} 页`
        : stage === "opening"
          ? "正在打开文件"
          : "正在读取文件";
  return (
    <>
      <section className="current-file" aria-label="当前文件进度">
        <div className="line file-name">
          <FileText size={16} />
          <bdi className="break">{current.file}</bdi>
        </div>
        <div className="line file-status" role="status">
          <LoaderCircle size={18} />
          {label}
        </div>
        {total > 0 && (
          <Progress
            aria-label="已完成的页数"
            percent={saving ? 100 : (100 * (page - 1)) / total}
            showInfo={false}
            size="small"
            strokeColor="#13836a"
            trailColor="#d9e8e0"
          />
        )}
        <div className="split small file-times">
          <span>
            本文件已用 <b>{elapsed(now - current.startedAt)}</b>
          </span>
          <span>
            预计剩余 <b>{remaining(state, now)}</b>
          </span>
        </div>
      </section>
      {error && (
        <p role="alert" className="negative">
          跳过失败，{error}
        </p>
      )}
      <div className="split import-controls">
        <Button
          type="text"
          onClick={pause}
          disabled={pausing || last}
          title="完成当前文件后，不再读取后面的文件"
        >
          停止后续导入
        </Button>
        <Button
          onClick={() => current.skip()}
          loading={skipping}
          disabled={!canSkip(state)}
          title={
            pausing || last
              ? "跳过本份并结束导入"
              : "跳过本份，继续处理下一份文件"
          }
          icon={<SkipForward size={15} />}
        >
          跳过当前文件
        </Button>
      </div>
    </>
  );
}

export function Notices({ desk }: { desk: Desk }) {
  const { progress: p, result, receipt } = desk;
  return (
    <>
      {p && <ImportDialog progress={p} pause={desk.pause} />}
      {result && <Result result={result} close={desk.closeResult} />}
      {receipt && (
        <Modal
          open
          centered
          title={
            <span className="line">
              <FileCheck2 size={20} color="#106552" />
              {receipt.kind === "template"
                ? "账户台账模板已就绪"
                : "已导出 " + receipt.count + " 条记录"}
            </span>
          }
          onCancel={desk.closeReceipt}
          footer={
            <div className="split">
              <Button type="text" onClick={desk.closeReceipt}>
                完成
              </Button>
              <div className="actions">
                <Button
                  icon={<FolderOpen size={16} />}
                  onClick={() => desk.open("folder")}
                  disabled={!!desk.busy}
                >
                  打开所在文件夹
                </Button>
                <Button
                  type="primary"
                  icon={<FileSpreadsheet size={16} />}
                  onClick={() => desk.open("export")}
                  disabled={!!desk.busy}
                >
                  打开文件
                </Button>
              </div>
            </div>
          }
        >
          <p className="receipt break">{receipt.path}</p>
        </Modal>
      )}
    </>
  );
}
