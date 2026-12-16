import { useEffect, useState } from "react";
import { Task, api, done, message } from "./data";
export const statuses = [
  "余额一致",
  "调节后相符",
  "调节不符",
  "待人工确认",
] as const;
type Result = (typeof statuses)[number];
export type Check = {
  company: string;
  bank: string;
  currency: string;
  date: string;
  account: string;
  status: Result;
  next_action: Action;
  reason: string;
  journal: string;
  statement: string;
  combined_accounts?: string[];
  intraday?: {
    available: string;
    report_date: string;
    agrees: boolean;
  } | null;
  form_bank: string;
  initial_diff: string;
  final_diff: string;
  adjusted_book: string;
  adjusted_bank: string;
  calc_book: string;
  calc_bank: string;
  adjustments: string[];
  journal_source: string;
  bank_source: string;
  form_source: string;
  note: string;
  forms: string[];
  banks: string[];
  evidence: string[];
  verified: boolean;
};
export const passed = (c: Check) => statuses.indexOf(c.status) < 2;
export const keyOf = (c: Check) =>
  c.banks.length || c.forms.length
    ? JSON.stringify([c.banks, c.forms])
    : "missing:" +
      JSON.stringify([c.company, c.bank, c.account, c.currency, c.date]);

export const operations = {
  conflict: "处理重复或冲突",
  review: "复核原件",
  journal: "补录日记账",
  adjust: "核实调节项目",
  investigate: "查明差异",
  statement: "补充对账单",
  form: "补充调节表",
  done: "已相符",
} as const;
export type Action = keyof typeof operations;
export const todoActions = (Object.keys(operations) as Action[]).filter(
  (a) => a !== "done",
);
export const countByStatus = (list: Check[]) =>
  statuses.map((s) => list.filter((c) => c.status === s).length);
export const outstanding = (list: Check[]) =>
  list.filter((c) => !passed(c)).length;
export const companyKey = (v: string) => v.replace(/\s/g, "").toUpperCase();
export const groupRows = (c: Check) =>
  c.banks.length || c.forms.length ? [...c.banks, ...c.forms] : [keyOf(c)];
export type SearchState = {
  company: string;
  status: string;
  action: string;
  source: string;
  text: string;
  focus: string[];
  scroll: number;
};
export const initialSearch: SearchState = {
  company: "",
  status: "",
  action: "",
  source: "",
  text: "",
  focus: [],
  scroll: 0,
};
export type Snapshot = {
  combined?: import("./combined").CombinedData;
  manual: import("./manual-match").ManualData;
  scope: import("./scope").ScopeSummary;
  tracking: import("./tracking").TrackingSummary;
  pairs: import("./pairing").Candidate[];
  gate: import("./month-end").Gate;
  checks: Check[];
  export: { bank: number; form: number; excluded: number; text: number };
};
type ResultSet = {
  id: string;
  updated: string;
  value?: Snapshot;
  error?: string;
};
// A changed task invalidates both the checklist and the export preview on the same render.
export function useSnapshot(task?: Task, memoryRevision = 0) {
  const [result, set] = useState<ResultSet>();
  const id = task?.id,
    updated = task?.updated,
    complete = task && done(task);
  useEffect(() => {
    if (!id || !updated || !complete) return;
    let valid = true;
    const key = { id, updated };
    api<Snapshot>("workspace_snapshot", key)
      .then((value) => {
        if (valid) set({ ...key, value });
      })
      .catch((e) => {
        if (valid) set({ ...key, error: message(e) });
      });
    return () => {
      valid = false;
    };
  }, [id, updated, complete, memoryRevision]);
  return complete && result?.id === id && result?.updated === updated
    ? result
    : undefined;
}
