import { Row, Task, monthEnd } from "../data";

const norm = (s: string) => s.toUpperCase().replace(/\s/g, "");
export const pageRange = (r: Row) =>
  r.page === r.end_page ? String(r.page) : r.page + "–" + r.end_page;
export const sameOrigin = (a: Row, b: Row) =>
  a.page === b.page && a.end_page === b.end_page;

// Mirror storage::review: even a change to the bank spelling invalidates
// the prior manual supplement. Candidate peers use normalized keys.
export function sameIdentity(edited: Row, original: Row) {
  return (
    edited.account.trim() === original.account &&
    edited.bank === original.bank &&
    norm(edited.currency) === original.currency &&
    edited.date === original.date
  );
}

export function canChoose(task: Task, current: Row, edited: Row, peers: Row[]) {
  const doc = task.docs[current.source];
  return (
    !!norm(doc.company) &&
    !!norm(edited.bank) &&
    !!norm(edited.account) &&
    // The backend only supplies these two classifications after validating
    // the month-end or a registered closure date. The date must stay unchanged.
    (edited.date === monthEnd(task.month) ||
      current.conflict_kind === "duplicate" ||
      current.conflict_kind === "balance") &&
    sameIdentity(edited, current) &&
    sameOrigin(edited, current) &&
    peers.length > 0 &&
    peers.every((peer) => {
      const other = task.docs[peer.source];
      return (
        doc.kind === other.kind &&
        norm(doc.company) === norm(other.company) &&
        peer.date === current.date &&
        (["account", "bank", "currency"] as const).every(
          (key) => norm(current[key]) === norm(peer[key]),
        )
      );
    })
  );
}

export function validPages(r: Row, count: number) {
  return (
    Number.isInteger(r.page) &&
    Number.isInteger(r.end_page) &&
    r.page >= 1 &&
    r.page <= r.end_page &&
    r.end_page <= (count || 1)
  );
}
