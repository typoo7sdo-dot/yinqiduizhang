import { useState, useEffect, useRef } from "react";
import { api, Row } from "../data";

// Only editable fields are restored. The Rust store checks the original row
// before reading or writing, and removes the buffer on an explicit review.
export function useEditBuffer(taskId: string, row: Row) {
  const [current, set] = useState(row);
  const [restored, markRestored] = useState(false);
  const [loaded, markLoaded] = useState(false);
  const [cannotCache, setWarning] = useState(false);
  const touched = useRef(false);
  const dirty = JSON.stringify(current) !== JSON.stringify(row);

  useEffect(() => {
    let live = true;
    markLoaded(false);
    api<Row | null>("read_draft", { id: taskId, record: row.id })
      .then((r) => {
        if (
          !live ||
          touched.current ||
          !r ||
          r.id !== row.id ||
          r.source !== row.source ||
          !Array.isArray(r.amounts) ||
          !Array.isArray(r.blanks) ||
          r.amounts.length !== row.amounts.length ||
          row.state === "excluded"
        )
          return;
        set({
          ...row,
          account: r.account,
          bank: r.bank,
          currency: r.currency,
          date: r.date,
          page: r.page,
          end_page: r.end_page,
          amounts: r.amounts,
          blanks: r.blanks,
          note: r.note,
        });
        markRestored(true);
      })
      .catch(() => {
        if (live) setWarning(true);
      })
      .finally(() => {
        if (live) markLoaded(true);
      });
    return () => {
      live = false;
    };
  }, [taskId, row]);

  useEffect(() => {
    if (!touched.current) return;
    let live = true;
    api<void>("write_draft", {
      id: taskId,
      original: row,
      row: dirty ? current : null,
    })
      .then(() => {
        if (live) setWarning(false);
      })
      .catch(() => {
        if (live) setWarning(true);
      });
    return () => {
      live = false;
    };
  }, [current, row, taskId, dirty]);

  const edit = (patch: Partial<Row>) => {
    touched.current = true;
    set((prev) => ({ ...prev, ...patch }));
  };
  const reset = (saved?: Row) => {
    touched.current = false;
    if (!saved) {
      api<void>("write_draft", { id: taskId, original: row, row: null }).catch(
        () => setWarning(true),
      );
    }
    set(saved ?? row);
    markRestored(false);
    setWarning(false);
  };
  return { current, edit, reset, restored, dirty, cannotCache, loaded };
}
