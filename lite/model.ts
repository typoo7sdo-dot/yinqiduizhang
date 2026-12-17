export type Entry = {
  id: string;
  source: string;
  file: string;
  page: number;
  end_page: number;
  pages: number;
  bank: string;
  raw_bank: string;
  confirmed_month: string;
  currency: string;
  raw_account: string;
  account: string;
  date: string;
  balance: string;
  format: string;
  format_name: string;
  evidence: string[];
  candidates: string[];
  issues: string[];
  status: "auto" | "pending" | "confirmed" | "excluded";
  matched: string;
  suggested: string[];
  conflict: string;
  hint: string;
};

export type Account = {
  id: string;
  account: string;
  bank: string;
  currency: string;
  note: string;
};

export type Rule = {
  id: string;
  format: string;
  format_name: string;
  raw_account: string;
  bank: string;
  currency: string;
  account_id: string;
  hint: string;
};

export type Snapshot = {
  root: string;
  month: string;
  allow_missing_bank: boolean;
  rev: number;
  rows: Entry[];
  accounts: Account[];
  rules: Rule[];
};

export type EditFields = Pick<
  Entry,
  "account" | "balance" | "date" | "bank" | "currency"
>;
export type Change =
  | ({
      action: "review";
      id: string;
      remember: boolean;
      confirm_period: boolean;
    } & EditFields)
  | ({
      action: "append";
      id: string;
      page: number;
      confirm_period: boolean;
    } & EditFields)
  | { action: "exclude" | "restore" | "delete_account" | "forget"; id: string }
  | { action: "remove"; source: string }
  | { action: "move"; source: string; month: string }
  | { action: "clear" }
  | { action: "settings"; allow_missing_bank: boolean }
  | ({ action: "account" } & Account);
export type Apply = (change: Change) => Promise<Snapshot | undefined>;

export type Project = {
  name: string;
  root: string;
  session: string;
  months: string[];
  last: string;
};
export type Home = {
  recent: string[];
  legacy: boolean;
  active: Project | null;
};
export type NewProject =
  | { mode: "create"; name: string }
  | { mode: "recent"; path: string }
  | { mode: "open" };
export type Legacy = {
  token: string;
  files: { source: string; file: string; month: string; rows: number }[];
  accounts: number;
  rules: number;
  exports: number;
  extra: number;
};
export const monthLabel = (month: string) =>
  month ? month.slice(0, 4) + "年" + Number(month.slice(5)) + "月" : "";
export type PickMode = "files" | "folder" | "scan";
export type OpenTarget = "root" | "export" | "folder" | "input";
export type ExportResult = { path: string; count: number };
export type Progress = {
  file: string;
  done: number;
  total: number;
  added: number;
  pausing: boolean;
};
export type ImportSummary = {
  done: number;
  total: number;
  added: number;
  notes: { file: string; message: string }[];
};

export const errorText = (reason: unknown) =>
  reason instanceof Error
    ? reason.message
    : String(reason || "操作失败，请重试");

// Hints may carry opaque matching keys. Only describe their meaning to users.
export const hintText = (s: string) =>
  s.startsWith("mask:")
    ? "原件中的账号已遮挡"
    : s.startsWith("aliases:")
      ? "原件列出多种账号写法"
      : "";

export const labelPage = (entry: Entry) =>
  (/\.xlsx$/i.test(entry.file) ? "工作表 " : "第 ") +
  (entry.page > 0 ? entry.page : 1) +
  (entry.end_page > entry.page ? "–" + entry.end_page : "") +
  (/\.xlsx$/i.test(entry.file) ? "" : " 页");

// Keep amounts and account identifiers as text, including leading and trailing zeros.
export const balanceText = (value: string) =>
  value.replace(
    /^([+-]?)(\d+)/,
    (_, sign, digits) => sign + digits.replace(/\B(?=(\d{3})+(?!\d))/g, ","),
  );

export function readAmount(s: string) {
  const clean = s.trim().replace(/^−/, "-");
  return /^[+-]?(?:\d{1,3}(?:,\d{3})+|\d+)(?:\.\d+)?$/.test(clean)
    ? clean.replaceAll(",", "")
    : "";
}

export function status(row: Entry) {
  if (row.status === "excluded") return "excluded";
  if (row.conflict || row.status === "pending") return "pending";
  return "ready";
}
export function summary(rows: Entry[]) {
  const count = { all: 0, pending: 0, ready: 0, excluded: 0 };
  for (const row of rows) {
    count.all++;
    count[status(row)]++;
  }
  return count;
}
export function includesQuery(query: string, ...fields: string[]) {
  const flat = (v: string) => v.toUpperCase().replace(/\s/g, "");
  const q = flat(query);
  return !q || fields.some((v) => flat(v).includes(q));
}
