import { invoke } from "@tauri-apps/api/core";
export type Kind = "bank" | "form";
export type SourceStatus = {
  index: number;
  state: "changed" | "missing" | "unreadable";
  message: string;
};
export type Doc = {
  company: string;
  path: string;
  hash: string;
  kind: Kind;
  count: number;
  done: boolean;
  error: string;
  selected: boolean;
  pending_replace?: boolean;
  sheets: string[];
  scanned: number[];
};
export type Row = {
  id: string;
  source: number;
  page: number;
  end_page: number;
  state: string;
  account: string;
  currency: string;
  bank: string;
  date: string;
  amounts: string[];
  evidence: string[];
  issues: string[];
  conflict: string[];
  conflict_kind?: "duplicate" | "balance" | "verify";
  duplicate_of?: string;
  memory_note?: string;
  retain_separate?: boolean;
  aliases: string[];
  raw_account: string;
  blanks: boolean[];
  note: string;
  candidates: string[];
  dash: number[];
  layout: string;
  journal?: string | null;
  journal_evidence?: string;
  journal_note?: string;
  opening_balance?: string | null;
  adjustments?: (string | null)[];
  adjustments_confirmed?: boolean;
  adjustment_notes?: string[];
};
export type Task = {
  retention_warnings?: string[];
  source_status?: SourceStatus[];
  source_issues?: string[];
  scope?: import("./scope").ScopeData;
  tracking?: import("./tracking").TrackingData;
  closing?: import("./month-end").Closing;
  id: string;
  month: string;
  docs: Doc[];
  rows: Row[];
  updated: string;
};
export type Summary = {
  id: string;
  month: string;
  files: number;
  done: number;
  total: number;
  ready: number;
  updated: string;
};
export type Config = {
  db: string;
  ocr: boolean;
  pdf: boolean;
  rules: { accounts: Record<string, string>; dash: Record<string, string> };
};
export type View =
  | "scope"
  | "pairing"
  | "tracking"
  | "closing"
  | "requests"
  | "home"
  | "files"
  | "bank"
  | "form"
  | "review"
  | "checks"
  | "accounts"
  | "memory"
  | "history"
  | "settings";
export type ProjectInfo = { name: string; root: string; session: string };
let session: string | undefined;
export function bindProject(project?: ProjectInfo) {
  session = project?.session;
}
export const api = <T>(cmd: string, args?: Record<string, unknown>) =>
  invoke<T>(cmd, { ...args, session });
export const revision = ({ id, updated }: Task) => ({ id, updated });
export const file = (d: Doc) => d.path.split(/[\\/]/).pop();
export function state(r: Row) {
  if (r.state === "excluded" || !r.conflict.length) return r.state;
  return r.conflict_kind === "duplicate" || r.conflict_kind === "verify"
    ? r.conflict_kind
    : "conflict";
}
export const originLabel = (r: Row) =>
  r.id.startsWith("manual:")
    ? "手工新增"
    : r.evidence?.length
      ? "原文依据 " + r.evidence.length + " 条"
      : "系统识别";
export const ready = (r: Row) => ["auto", "confirmed"].includes(state(r));
export const pending = (r: Row) => !ready(r) && r.state !== "excluded";
export const labels: Record<string, string> = {
  auto: "自动通过",
  pending: "待复核",
  confirmed: "人工确认",
  duplicate: "重复记录",
  conflict: "余额冲突",
  verify: "待核实",
  draft: "草稿",
  excluded: "已排除",
};
export const titles: Record<Kind, string> = {
  bank: "银行对账单",
  form: "余额调节表",
};
export const amounts = ["企业账面", "银行对账单", "企业调节后", "银行调节后"];
export const money = (s: string) =>
  s
    ? s.replace(/\B(?=(?:\d{3})+(?!\d))/g, (v, i) =>
        s.slice(0, i).includes(".") ? v : ",",
      )
    : "—";
// Preserve the source precision in the preview. Rust independently recomputes
// the comparison from verified originals on confirmation.
export function compareAmounts(amounts: string[], target: string) {
  if (!amounts.length) return;
  const parts = [target, ...amounts].map((s) =>
    /^([+-]?(?:\d+|\d{1,3}(?:,\d{3})+))(?:\.(\d+))?$/.exec(s.trim()),
  );
  if (!parts.every((v): v is RegExpExecArray => !!v)) return;
  const precision = Math.max(...parts.map((v) => v[2]?.length ?? 0));
  const [other, ...values] = parts.map((v) =>
    BigInt(v[1].replaceAll(",", "") + (v[2] ?? "").padEnd(precision, "0")),
  );
  const format = (n: bigint) => {
    if (!n) return "0";
    const digits = (n < 0n ? -n : n).toString().padStart(precision + 1, "0");
    return (
      (n < 0n ? "-" : "") +
      (precision
        ? digits.slice(0, -precision) + "." + digits.slice(-precision)
        : digits)
    );
  };
  const total = values.reduce((a, b) => a + b, 0n);
  return { total: format(total), difference: format(total - other) };
}
export function monthEnd(m: string) {
  const [year, n] = m.split("-").map(Number);
  return m + "-" + new Date(year, n, 0).getDate();
}
export const previousMonth = () => {
  const d = new Date();
  d.setDate(0);
  return d.getFullYear() + "-" + String(d.getMonth() + 1).padStart(2, "0");
};
// Historical documents keep their index for archived rows and recovery.
export const done = (t: Task) => t.docs.every((d) => !d.selected || d.done);
export function sourceStatus(t: Task, index: number) {
  if (t.source_status) return t.source_status.find((s) => s.index === index);
  const prefix = t.docs[index].path + " · ";
  const issue = t.source_issues?.find((v) => v.startsWith(prefix));
  if (!issue) return;
  const message = issue.slice(prefix.length);
  return {
    index,
    state: message.includes("内容发生变化") ? "changed" : "missing",
    message,
  } satisfies SourceStatus;
}
export const pendingFiles = (t: Task) =>
  t.docs.filter((d) => d.selected && d.pending_replace);
export const hasSourceIssues = (t: Task) =>
  !!(t.source_status ?? t.source_issues)?.length;
export const candidates = (t: Task) => t.rows.filter(pending);
export const fields = (r: Row) =>
  r.amounts.length === 1 ? ["期末余额"] : amounts;
export const message = (e: unknown) =>
  e instanceof Error ? e.message : String(e);
