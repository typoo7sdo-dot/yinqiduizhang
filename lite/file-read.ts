import { Channel, invoke } from "@tauri-apps/api/core";
import { errorText } from "./model";

type PageUpdate = {
  stage: "reading" | "ocr" | "saving";
  page: number;
  total: number;
};

type FileStatus = {
  stage: PageUpdate["stage"] | "opening" | "done";
  page: number;
  total: number;
  firstPageAt: number;
  pageAt: number;
  skipping: boolean;
  error?: string;
};

type ReadResult = { added: number; message: string; source?: string };

export type ImportProgress = {
  done: number;
  total: number;
  added: number;
  startedAt: number;
  pausing: boolean;
  current?: FileRead;
};

export function canSkip(s: FileStatus) {
  return !s.skipping && (s.stage === "reading" || s.stage === "ocr");
}

// Each import owns one channel per file. Notify just the progress dialog on
// page events, so that a long PDF does not keep rerendering the whole ledger.
export class FileRead {
  readonly startedAt = performance.now();
  private state: FileStatus = {
    stage: "opening",
    page: 0,
    total: 0,
    firstPageAt: 0,
    pageAt: 0,
    skipping: false,
  };
  private listeners = new Set<() => void>();

  constructor(
    readonly file: string,
    private readonly request: { session: string; month: string; token: string },
  ) {}

  snapshot = () => this.state;
  subscribe = (fn: () => void) => {
    this.listeners.add(fn);
    return () => this.listeners.delete(fn);
  };

  private update(next: Partial<FileStatus>) {
    this.state = { ...this.state, ...next };
    this.listeners.forEach((notify) => notify());
  }

  async read() {
    const onProgress = new Channel<PageUpdate>(({ stage, page, total }) => {
      const s = this.state;
      if (s.stage === "done" || s.stage === "saving") return;
      if (stage === "saving") {
        this.update({ stage, skipping: false });
        return;
      }
      if (page < s.page || page > total) return;
      const now = performance.now();
      this.update({
        stage,
        page,
        total,
        firstPageAt: s.page === 0 && page > 0 ? now : s.firstPageAt,
        // reading and ocr can both be emitted for a single page.
        pageAt: page !== s.page ? now : s.pageAt,
      });
    });
    try {
      return await invoke<ReadResult>("lite_read", {
        ...this.request,
        onProgress,
      });
    } finally {
      this.update({ stage: "done", skipping: false });
    }
  }

  async skip() {
    // A second click or a delayed reply must never affect the next file.
    if (!canSkip(this.state)) return;
    this.update({ skipping: true, error: undefined });
    try {
      const accepted = await invoke<boolean>("lite_skip", this.request);
      if (this.state.stage === "done") return;
      if (!accepted) this.update({ stage: "saving", skipping: false });
    } catch (e) {
      if (this.state.stage !== "done")
        this.update({ skipping: false, error: errorText(e) });
    }
  }
}

const pad = (n: number) => String(n).padStart(2, "0");
export function elapsed(ms: number) {
  const seconds = Math.floor(Math.max(0, ms) / 1000);
  const hours = Math.floor(seconds / 3600);
  return (
    (hours ? pad(hours) + ":" : "") +
    pad(Math.floor(seconds / 60) % 60) +
    ":" +
    pad(seconds % 60)
  );
}

// Estimate just this file. Other files in the queue may use entirely
// different formats, page counts or OCR models.
export function remaining(s: FileStatus, now: number) {
  if (s.skipping || s.stage === "saving" || s.stage === "done") return "—";
  if (s.page < 2) return "估算中";
  const average = (s.pageAt - s.firstPageAt) / (s.page - 1);
  const spent = Math.max(0, now - s.pageAt);
  const left = (s.total - s.page + 1) * average - spent;
  if (average <= 0 || spent > average * 2 || left <= 0) return "重新估算中";
  if (left < 10000) return "不足 10 秒";
  const seconds = Math.ceil(left / 5000) * 5;
  return seconds < 60
    ? "约 " + seconds + " 秒"
    : "约 " + Math.round(seconds / 60) + " 分钟";
}
