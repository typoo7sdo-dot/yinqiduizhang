import { useState, useEffect, useRef } from "react";
import { App, Button, Tooltip } from "antd";
import {
  Columns2,
  Check,
  ArrowLeft,
  FilePlus2,
  Keyboard,
  ListChecks,
  TriangleAlert,
  FileSearch,
  ScanText,
  ChevronLeft,
  ChevronRight,
} from "lucide-react";
import { Row, Task, message, candidates, titles, originLabel } from "./data";
import { Tag } from "./panels";
import { Source } from "./review/source";
import { Conflict } from "./review/conflict";
import { sameIdentity, sameOrigin, validPages } from "./review/model";
import { PageRange } from "./review/range";
import { Fields, evidencePage } from "./review/fields";
import { useEditBuffer } from "./review/edit-buffer";
import { Intraday } from "./review/intraday";
import type { Check as AccountCheck } from "./workspace";
import "./review.css";

type Props = {
  setEditing: (value: boolean) => void;
  task: Task;
  row: Row;
  checks?: AccountCheck[];
  confirmIntraday: (bankIds: string[]) => Promise<void>;
  open: (r: Row) => void;
  save: (r: Row, action: string, remember?: boolean) => Promise<unknown>;
  back: () => void;
  add: (source: number, page: number) => void;
  returnLabel?: string;
};

export function Review({
  task,
  row,
  checks,
  confirmIntraday,
  open,
  save,
  back,
  add,
  setEditing,
  returnLabel = "记录表",
}: Props) {
  const { message: toast, modal } = App.useApp();
  const {
    current: r,
    edit,
    reset,
    restored,
    dirty,
    cannotCache,
    loaded,
  } = useEditBuffer(task.id, row);
  const [term, setTerm] = useState("");
  const [page, setPage] = useState(
    validPages(r, task.docs[r.source].count) ? r.page : row.page,
  );
  const [busy, working] = useState(false);
  const saving = useRef(false);
  const promptingAdd = useRef(false);
  const inspector = useRef<HTMLFieldSetElement>(null);
  function jump(target: string) {
    const part = inspector.current?.querySelector<HTMLElement>(target);
    if (part instanceof HTMLDetailsElement) part.open = true;
    part?.scrollIntoView({ block: "start" });
  }
  const [remember, rememberRule] = useState(false);
  const peers = row.conflict
    .map((id) => task.rows.find((x) => x.id === id))
    .filter((x): x is Row => !!x);
  const [compareId, setCompare] = useState(
    peers[0]?.id ?? (row.issues.some((x) => x.includes("跨页")) ? row.id : ""),
  );
  const [second, setSecond] = useState(peers[0]?.page ?? r.end_page);
  const other =
    compareId === row.id ? row : peers.find((x) => x.id === compareId);
  const queue = candidates(task);
  const list = queue.some((x) => x.id === row.id)
    ? queue
    : task.rows.filter((x) => x.source === row.source);
  const index = list.findIndex((x) => x.id === row.id);
  const d = task.docs[row.source];
  const paired = checks?.some((c) => c.intraday && c.banks[0] === row.id);
  const excluded = row.state === "excluded";
  const retained =
    excluded && row.duplicate_of
      ? task.rows.find(
          (x) => x.id === row.duplicate_of && x.state !== "excluded",
        )
      : undefined;
  const copies = task.rows.filter(
    (x) => x.duplicate_of === row.id && x.state === "excluded",
  );
  const rangeValid = validPages(r, d.count);

  useEffect(() => {
    if (restored && rangeValid) setPage(r.page);
  }, [restored, rangeValid, r.page]);

  useEffect(() => {
    setEditing(dirty || busy);
    return () => setEditing(false);
  }, [setEditing, dirty, busy]);
  function show(peer: Row, end = peer.page) {
    setCompare(peer.id);
    setSecond(end);
  }
  function locate(n: number) {
    setTerm("");
    setPage(n);
  }
  function focus(value: string) {
    setTerm(value === "-" ? "" : value);
    const n = evidencePage(r, value);
    if (n && n >= r.page && n <= r.end_page && n <= d.count) setPage(n);
  }

  async function confirmPage(ids: string[]) {
    if (saving.current || dirty || cannotCache || !loaded) return;
    saving.current = true;
    working(true);
    try {
      await confirmIntraday(ids);
    } catch (e) {
      toast.error(message(e));
    } finally {
      saving.current = false;
      working(false);
    }
  }

  async function saveNow(action: string) {
    if (saving.current || (excluded && action !== "restore")) return false;
    if (action === "draft" && !dirty) {
      toast.info("当前没有需要保存的修改");
      return true;
    }
    if (!rangeValid) {
      toast.warning("请检查原件页码范围");
      return false;
    }
    saving.current = true;
    working(true);
    try {
      const updated = (await save(
        r,
        action,
        remember && ["confirm", "choose"].includes(action),
      )) as Task | undefined;
      reset(updated?.rows.find((x) => x.id === r.id) ?? r);
      if (action === "draft") toast.success("草稿已保存");
      return true;
    } catch (e) {
      toast.error(message(e));
      return false;
    } finally {
      saving.current = false;
      working(false);
    }
  }
  function leave(fn: () => void) {
    if (saving.current) return;
    if (!dirty) return fn();
    modal.confirm({
      title: "保存本次修改后离开？",
      content: "草稿需要重新确认才能用于对账或导出。记忆规则仅在确认时生效。",
      okText: "存草稿并离开",
      cancelText: "继续复核",
      onOk: async () => {
        if (await saveNow("draft")) fn();
      },
    });
  }
  function newRecord() {
    if (saving.current || promptingAdd.current) return;
    const count = task.rows.filter(
      (x) =>
        x.source === r.source &&
        x.state !== "excluded" &&
        x.page <= page &&
        page <= x.end_page,
    ).length;
    if (!count) return leave(() => add(r.source, page));
    promptingAdd.current = true;
    modal.confirm({
      title: "本页已有记录，仍要新增吗？",
      content: (
        <>
          <p>
            {d.sheets[page - 1] || "第 " + page + " 页"}已有 {count}{" "}
            条记录。如需更正账号或余额，请返回复核，直接修改现有记录。
          </p>
          <p>
            仅当这一页还有漏识别的账户或币种时才需要新增。
            {dirty && "当前修改会先保存为草稿。"}
          </p>
        </>
      ),
      okText: "继续新增",
      cancelText: "返回复核",
      autoFocusButton: "cancel",
      afterClose: () => {
        promptingAdd.current = false;
      },
      onOk: async () => {
        if (!dirty || (await saveNow("draft"))) add(r.source, page);
      },
    });
  }
  function discard() {
    if (!dirty || saving.current) return;
    modal.confirm({
      title: "撤销未保存的修改？",
      content: "将恢复到上次保存的记录。",
      okText: "撤销修改",
      cancelText: "继续复核",
      autoFocusButton: "cancel",
      onOk: () => {
        reset();
        rememberRule(false);
        locate(row.page);
      },
    });
  }
  function move(offset: number) {
    const item = list[index + offset];
    if (item) leave(() => open(item));
  }
  useEffect(() => {
    function onKey(e: KeyboardEvent) {
      if (
        e.isComposing ||
        e.defaultPrevented ||
        busy ||
        document.querySelector(
          '.ant-modal-root .ant-modal-wrap:not([style*="display: none"])',
        )
      )
        return;
      if (e.key === "Escape") {
        if (!e.repeat) discard();
      } else if (e.ctrlKey && e.key === "Enter") {
        e.preventDefault();
        if (!e.repeat) void saveNow("confirm");
      } else if (e.ctrlKey && e.key.toLowerCase() === "s") {
        e.preventDefault();
        if (!e.repeat) void saveNow("draft");
      } else if (e.altKey && ["ArrowLeft", "ArrowRight"].includes(e.key)) {
        e.preventDefault();
        if (!e.repeat) move(e.key === "ArrowLeft" ? -1 : 1);
      } else if (e.key === "PageDown" || e.key === "PageUp") {
        e.preventDefault();
        setPage((p) =>
          Math.max(1, Math.min(d.count, p + (e.key === "PageUp" ? -1 : 1))),
        );
      }
    }
    window.addEventListener("keydown", onKey);
    return () => window.removeEventListener("keydown", onKey);
  });

  return (
    <section className="review">
      <div className="bar">
        <Button
          type="text"
          disabled={busy}
          onClick={() => leave(back)}
          icon={<ArrowLeft size={16} />}
        >
          {returnLabel}
        </Button>
        <b title={d.company + " · " + titles[d.kind]}>
          {d.company} · {titles[d.kind]}
        </b>
        {dirty && (
          <Button size="small" disabled={busy} onClick={discard}>
            撤销修改
          </Button>
        )}
        <div className="grow" />
        <Tooltip
          title={
            <div>
              Ctrl + Enter　确认
              <br />
              Ctrl + S　存草稿
              <br />
              Alt + ← / →　切换记录
              <br />
              Page Up / Down　翻页
              <br />
              Ctrl + 滚轮　缩放
              <br />
              Esc　撤销修改
            </div>
          }
        >
          <button className="rvKeyboard" aria-label="复核快捷键">
            <Keyboard size={18} />
          </button>
        </Tooltip>
        <Button
          size="small"
          icon={<Columns2 size={15} />}
          onClick={() => {
            if (other) setCompare("");
            else if (peers.length) show(peers[0]);
            else show(row, rangeValid ? r.end_page : row.end_page);
          }}
        >
          {other ? "单页" : "并排"}
        </Button>
        <Button
          size="small"
          title="为本页漏识别的账户或币种新增记录。更正信息可直接修改现有字段。"
          disabled={busy}
          icon={<FilePlus2 size={15} />}
          onClick={newRecord}
        >
          新增记录
        </Button>
        <Button
          size="small"
          className="rvPrev"
          icon={<ChevronLeft size={14} />}
          disabled={busy || index <= 0}
          onClick={() => move(-1)}
        >
          上一条
        </Button>
        <span className="rvPosition">
          <strong>{index + 1}</strong> / {list.length}
          <i>
            <em style={{ width: (100 * (index + 1)) / list.length + "%" }} />
          </i>
        </span>
        <Button
          size="small"
          icon={<ChevronRight size={14} />}
          iconPosition="end"
          disabled={busy || index === list.length - 1}
          onClick={() => move(1)}
        >
          下一条
        </Button>
      </div>
      <div className="work">
        <Source {...{ task, row, term, page, setPage }} />
        {other && (
          <Source
            comparison
            key={other.id}
            task={task}
            row={other}
            page={second}
            term={term}
            setPage={setSecond}
          />
        )}
        <div className="edit">
          <div className="rvInspectorTitle">
            <ListChecks size={21} />
            <h2>核实提取结果</h2>
            <div className="grow" />
            {dirty && <small>未保存</small>}
            <Tag row={row} />
          </div>
          <div className="rvJump">
            <button onClick={() => inspector.current?.scrollTo(0, 0)}>
              <ScanText size={15} />
              核对字段
            </button>
            <button onClick={() => jump(".rvAmounts")}>
              余额{d.kind === "form" ? " · 4 项" : ""}
            </button>
            <button
              onClick={() => jump(".rvEvidence")}
              disabled={!r.evidence.length}
            >
              <FileSearch size={14} />
              原文依据 {r.evidence.length}
            </button>
          </div>
          <fieldset
            className="fields"
            ref={inspector}
            disabled={busy || excluded}
          >
            {excluded && (
              <div className="notice">
                {row.duplicate_of
                  ? "这条记录已按同页重复自动排除。恢复后会保留此条记录供你单独核实。"
                  : "当前记录已排除，恢复后可继续复核。"}
              </div>
            )}
            {!!copies.length && (
              <details className="rvCopies">
                <summary>已自动去重 {copies.length} 条同页记录</summary>
                <p>以下记录已排除。点击可查看或恢复。</p>
                {copies.map((copy, i) => (
                  <button
                    key={copy.id}
                    className="inlineLink"
                    onClick={() => leave(() => open(copy))}
                  >
                    {i + 1} · {originLabel(copy)}
                    {copy.note && " · " + copy.note}
                  </button>
                ))}
              </details>
            )}
            {cannotCache && (
              <div className="notice danger">
                项目草稿读写失败，请核实目录权限并在关闭前保存修改。
              </div>
            )}
            {restored && dirty && (
              <div className="notice">
                已恢复上次未保存的修改，请对照原件核实。
              </div>
            )}
            {!!peers.length && (
              <Conflict
                task={task}
                current={row}
                edited={r}
                peers={peers}
                compared={other}
                show={show}
                open={(peer) => leave(() => open(peer))}
                choose={() => saveNow("choose")}
              />
            )}
            {paired && checks && (
              <Intraday
                task={task}
                row={row}
                checks={checks}
                disabled={!loaded || cannotCache || dirty || restored}
                busy={busy}
                compare={show}
                fill={(values) => {
                  edit(values);
                  focus(values.amounts[0]);
                  jump(".rvIdentity");
                }}
                confirm={confirmPage}
              />
            )}
            {paired && !!r.issues.length && (
              <details className="rvMatchIssues">
                <summary>查看原始识别提示（{r.issues.length}）</summary>
                {r.issues.map((issue, i) => (
                  <p key={i}>{issue}</p>
                ))}
              </details>
            )}
            {!paired && !!r.issues.length && (
              <div className="notice rvIssues">
                <div>
                  <TriangleAlert size={15} />
                  请对照原件确认
                </div>
                {r.issues.map((x, i) => (
                  <div key={i}>{x}</div>
                ))}
              </div>
            )}
            {(row.journal || row.adjustments_confirmed) &&
              (!sameIdentity(r, row) || !sameOrigin(r, row)) && (
                <div className="notice">
                  变更账户或页码后，
                  {row.journal ? "需重新补录日记账余额" : "需重新核实调节项目"}
                  。
                </div>
              )}
            <PageRange
              task={task}
              row={row}
              edited={r}
              page={page}
              edit={edit}
              compareEnds={() => {
                locate(r.page);
                show(row, r.end_page);
              }}
            />
            <Fields
              row={r}
              intraday={paired}
              task={task}
              edit={edit}
              focus={focus}
              locate={locate}
              remember={remember}
              rememberRule={rememberRule}
            />
          </fieldset>
          <footer>
            {excluded ? (
              <>
                <Button disabled={busy} onClick={() => saveNow("restore")}>
                  恢复
                </Button>
                {retained && (
                  <Button disabled={busy} onClick={() => open(retained)}>
                    查看保留记录
                  </Button>
                )}
              </>
            ) : (
              <>
                <Button
                  disabled={busy}
                  onClick={() =>
                    modal.confirm({
                      title: "排除此条记录？",
                      content:
                        "记录将从对账与余额导出中移除，可在记录表中恢复。" +
                        (dirty ? "本次修改会随记录一同保存。" : ""),
                      okText: "排除",
                      cancelText: "继续复核",
                      autoFocusButton: "cancel",
                      onOk: () => saveNow("exclude"),
                    })
                  }
                >
                  排除
                </Button>
                <Button
                  disabled={busy || !dirty}
                  onClick={() => saveNow("draft")}
                >
                  存草稿
                </Button>
                <Button
                  disabled={busy}
                  type="primary"
                  onClick={() => saveNow("confirm")}
                  icon={<Check size={16} />}
                >
                  确认并继续
                </Button>
              </>
            )}
          </footer>
        </div>
      </div>
    </section>
  );
}
