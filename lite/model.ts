// Values observed by the recognizer. Keep these separate from the saved
// accounting fields and from the user's unsaved review draft.
export type RecognitionProof = {
  route: string;
  balance_basis: string;
  identity: string;
  opening: string;
  credit: string;
  debit: string;
  closing: string;
  computed: string;
  verification: string;
  reviewed: boolean;
  source_date?: string;
  source_currency?: string;
  source_issues?: string[];
};

export type Entry = {
  proof?: RecognitionProof;
  language?: string;
  ocr_profile?: string;
  identifiers?: string[];
  daily?: boolean;
  sequence?: string;
  learnable?: boolean;
  opening?: string;
  month_end?: string;
  end_confirmed?: boolean;
  folder_hint?: string;
  period: string;
  account_issue: string;
  company: string;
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
  status: "auto" | "pending" | "confirmed" | "excluded" | "history";
  matched: string;
  suggested: string[];
  conflict: string;
  hint: string;
};

export type Account = {
  aliases?: string[];
  folder_hint?: string;
  used?: boolean;
  company: string;
  short_name: string;
  closed: boolean;
  source: string;
  first_month: string;
  last_month: string;
  id: string;
  account: string;
  bank: string;
  currency: string;
  note: string;
};

export type Rule = {
  labels?: FieldLabels;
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
  receipts: Collection[];
  pending: Entry[];
  root: string;
  month: string;
  allow_missing_bank: boolean;
  rev: number;
  rows: Entry[];
  accounts: Account[];
  rules: Rule[];
};

export type Collection = {
  month_end?: string;
  account_id: string;
  expected: boolean;
  received: boolean;
  pending: boolean;
  reason: string;
};
export type ImportLine = {
  line: number;
  kind: "new" | "duplicate" | "fill" | "conflict" | "invalid";
  reason: string;
  account: Account;
  current: Account | null;
};
export type RegisterPreview = {
  token: string;
  file: string;
  lines: ImportLine[];
};
export type ExportKind =
  "standard" | "details" | "ledger" | "checklist" | "template";

export type EditFields = Pick<
  Entry,
  "account" | "balance" | "date" | "bank" | "currency"
>;
export type FieldLabels = Partial<Record<keyof EditFields, string>>;
export const labelNames = {
  bank: "开户行",
  account: "账号",
  currency: "币种",
  balance: "期末余额",
  date: "截止日期",
} as const;
export type Change =
  | ({
      action: "review";
      account_id: string;
      id: string;
      remember: boolean;
      labels?: FieldLabels;
      apply_similar?: boolean;
      confirm_end: boolean;
      confirm_period: boolean;
    } & EditFields)
  | ({
      action: "append";
      account_id: string;
      id: string;
      page: number;
      confirm_end: boolean;
      confirm_period: boolean;
    } & EditFields)
  | { action: "exclude" | "restore" | "delete_account" | "forget"; id: string }
  | { action: "remove"; source: string }
  | { action: "move"; source: string; month: string }
  | { action: "clear" }
  | { action: "settings"; allow_missing_bank: boolean }
  | { action: "company"; ids: string[]; company: string; short_name: string }
  | { action: "scope"; ids: string[] }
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
  active: Project | null;
};
export type NewProject =
  | { mode: "create"; name: string }
  | { mode: "recent"; path: string }
  | { mode: "open" };
export const monthLabel = (month: string) =>
  month ? month.slice(0, 4) + "年" + Number(month.slice(5)) + "月" : "";
export type PickMode = "files" | "folder" | "scan";
export type OpenTarget = "root" | "export" | "folder" | "input" | "monthly";
export type ExportResult = { path: string; count: number; kind: ExportKind };
export type ImportLineResult = {
  file: string;
  source?: string;
  kind: "added" | "skipped" | "failed" | "stopped";
  message: string;
  added: number;
};
export type ImportSummary = {
  done: number;
  total: number;
  added: number;
  notes: ImportLineResult[];
  counts?: ReturnType<typeof summary>;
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
  /\.html?$/i.test(entry.file)
    ? "网页原件"
    : (/\.xlsx$/i.test(entry.file) ? "工作表 " : "第 ") +
      (entry.page > 0 ? entry.page : 1) +
      (entry.end_page > entry.page ? "–" + entry.end_page : "") +
      (/\.xlsx$/i.test(entry.file) ? "" : " 页");

const languageNames = new Map([
  ["zh", "中文"],
  ["en", "英语"],
  ["fr", "法语"],
  ["de", "德语"],
  ["es", "西班牙语"],
  ["it", "意大利语"],
  ["tr", "土耳其语"],
  ["sr", "塞尔维亚语"],
  ["pt", "葡萄牙语"],
  ["pl", "波兰语"],
  ["ru", "俄语"],
  ["ar", "阿拉伯语"],
  ["th", "泰语"],
  ["vi", "越南语"],
  ["ja", "日语"],
  ["ko", "韩语"],
  ["ms", "马来语"],
  ["id", "印度尼西亚语"],
  ["mixed", "多语种"],
]);

export const ocrProfiles = [
  { value: "auto", label: "自动选择（推荐）" },
  { value: "zh", label: "中文 / 英文" },
  { value: "latin", label: "拉丁字母（葡萄牙语、波兰语、越南语等）" },
  { value: "cyrillic", label: "西里尔字母（俄语等）" },
  { value: "arabic", label: "阿拉伯文" },
  { value: "thai", label: "泰文" },
] as const;
export type OcrProfile = (typeof ocrProfiles)[number]["value"];

export const languageName = (row: Entry) =>
  languageNames.get(row.language || "") ||
  (row.ocr_profile ? "语种未确定" : "");

// A reading model describes a script, not necessarily the document language.
// Older snapshots lack both fields. Never infer an OCR model from a filename.
function readingMethod(row: Entry) {
  if (row.ocr_profile === "mixed") return "混合 OCR";
  if (row.ocr_profile) {
    const label = ocrProfiles.find((o) => o.value === row.ocr_profile)?.label;
    return label ? label.split("（")[0] + " OCR" : "OCR";
  }
  if (/\.xlsx$/i.test(row.file)) return "Excel 原文";
  if (/\.html?$/i.test(row.file)) return "网页原文";
  return row.language ? "PDF 文字层" : "";
}

export function recognition(rows: Entry[]) {
  const distinct = (items: string[]) =>
    Array.from(new Set(items.filter(Boolean))).join("、");
  return [distinct(rows.map(languageName)), distinct(rows.map(readingMethod))]
    .filter(Boolean)
    .join(" · ");
}

export const sourceLabel = (row: Entry) =>
  [labelPage(row), languageName(row), row.ocr_profile && "OCR"]
    .filter(Boolean)
    .join(" · ");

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
  if (row.status === "history") return "history";
  if (row.status === "excluded") return "excluded";
  if (row.conflict || row.status === "pending") return "pending";
  return "ready";
}
export function summary(rows: Entry[]) {
  const count = { all: 0, pending: 0, ready: 0, excluded: 0, history: 0 };
  for (const row of rows) {
    if (row.status !== "history") count.all++;
    count[status(row)]++;
  }
  return count;
}
export function includesQuery(query: string, ...fields: string[]) {
  const flat = (v: string) => v.toUpperCase().replace(/\s/g, "");
  const q = flat(query);
  return !q || fields.some((v) => flat(v).includes(q));
}
