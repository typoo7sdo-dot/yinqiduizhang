import React, { useState, useEffect, useRef, useLayoutEffect } from "react";
import { App, Spin, Tooltip } from "antd";
import {
  ChevronLeft,
  ChevronRight,
  Minus,
  Plus,
  Maximize,
  RotateCw,
  Scan,
  FileText,
  Sheet,
  Crosshair,
} from "lucide-react";
import { Row, Task, api, message, file } from "../data";
type Box = [number, number, number, number];
type Preview = {
  image?: string;
  text?: string;
  snippet?: string;
  marks?: Box[];
};

function rect(b: Box) {
  return {
    left: b[0] * 100 + "%",
    top: b[1] * 100 + "%",
    width: b[2] * 100 + "%",
    height: b[3] * 100 + "%",
  };
}
export function Source({
  task,
  row,
  term,
  page,
  setPage,
  comparison = false,
}: {
  task: Task;
  row: Row;
  term: string;
  page: number;
  setPage: (i: number) => void;
  comparison?: boolean;
}) {
  const d = task.docs[row.source],
    [data, setData] = useState<Preview>(),
    [error, setError] = useState(""),
    [zoom, setZoom] = useState(100),
    [ratio, setRatio] = useState(1),
    [rotate, setRotate] = useState(0);
  const sideways = rotate === 90 || rotate === 270;
  const [scan, setScan] = useState(false),
    [box, setBox] = useState<Box>(),
    [snippet, setSnippet] = useState(""),
    cropId = useRef(0),
    start = useRef<number[] | undefined>(undefined),
    wrap = useRef<HTMLDivElement>(null);
  function clearCrop() {
    cropId.current++;
    start.current = undefined;
    setBox(undefined);
    setSnippet("");
  }
  const req = { id: task.id, index: row.source, page, term };
  const { message: toast } = App.useApp();
  useLayoutEffect(() => {
    let active = true;
    setError("");
    clearCrop();
    setScan(false);
    setData(undefined);
    const timer = setTimeout(
      () =>
        api<Preview>("preview", { ...req, crop: null })
          .then((s) => {
            if (active) setData(s);
          })
          .catch((e) => {
            if (active) setError(message(e));
          }),
      80,
    );
    return () => {
      active = false;
      cropId.current++;
      clearTimeout(timer);
    };
  }, [task.id, row.source, page, term]);
  const center = () => {
    const w = wrap.current;
    if (!w) return;
    const mark = w.querySelector("mark");
    if (mark) mark.scrollIntoView({ block: "center", inline: "center" });
    else w.scrollTo(0, 0);
  };
  useLayoutEffect(() => {
    if (data) center();
  }, [data, ratio, rotate]);
  const point = (e: React.PointerEvent<HTMLDivElement>) => {
    const b = e.currentTarget.getBoundingClientRect();
    return [
      Math.min(1, Math.max(0, (e.clientX - b.left) / b.width)),
      Math.min(1, Math.max(0, (e.clientY - b.top) / b.height)),
    ];
  };
  const scale = (step: number) =>
    setZoom((z) => Math.min(360, Math.max(50, z + step)));
  useEffect(() => {
    const el = wrap.current!;
    const wheel = (e: WheelEvent) => {
      if (!e.ctrlKey) return;
      e.preventDefault();
      scale(e.deltaY < 0 ? 20 : -20);
    };
    el.addEventListener("wheel", wheel, { passive: false });
    return () => el.removeEventListener("wheel", wheel);
  }, []);
  const tools = (
    label: string,
    icon: React.ReactNode,
    fn: () => void,
    disabled = false,
  ) => (
    <Tooltip title={label}>
      <button aria-label={label} onClick={fn} disabled={disabled}>
        {icon}
      </button>
    </Tooltip>
  );
  return (
    <div className="source" aria-label={comparison ? "对照原件" : "当前原件"}>
      <div className="sourceName" title={d.path}>
        {d.sheets.length ? <Sheet size={16} /> : <FileText size={16} />}
        <div>
          {file(d)} {d.sheets[page - 1]}
        </div>
        <span className={comparison ? "contrastLabel" : ""}>
          {comparison ? "对照原件" : "当前原件"}
        </span>
      </div>
      <div className="tools">
        {tools("上一页", <ChevronLeft />, () => setPage(page - 1), page <= 1)}
        <select
          aria-label={comparison ? "对照页码" : "页码"}
          value={page}
          onChange={(e) => setPage(+e.target.value)}
        >
          {Array.from({ length: d.count || 1 }, (_, i) => (
            <option key={i} value={i + 1}>
              {i + 1} / {d.count || 1}
            </option>
          ))}
        </select>
        {tools(
          "下一页",
          <ChevronRight />,
          () => setPage(page + 1),
          page >= d.count,
        )}
        <span className="grow" />
        {tools("缩小", <Minus />, () => scale(-20), zoom <= 50)}
        <span className="rvZoom">{zoom}%</span>
        {tools("放大", <Plus />, () => scale(20), zoom >= 360)}
        {tools("适合宽度", <Maximize />, () => {
          setZoom(100);
          setRotate(0);
        })}
        {data?.image && (
          <>
            {tools("旋转", <RotateCw />, () => {
              setScan(false);
              clearCrop();
              setRotate((rotate + 90) % 360);
            })}
            <button
              aria-label="框选识别"
              aria-pressed={scan}
              title="框选识别"
              className={scan ? "rvCrop selected" : "rvCrop"}
              onClick={() => {
                setScan(!scan);
                setRotate(0);
                clearCrop();
              }}
            >
              <Scan />
              <span>框选识别</span>
            </button>
          </>
        )}
      </div>
      {scan && <div className="help">拖动框选金额或账号，结果可复制。</div>}
      <div className="viewer" ref={wrap}>
        {error ? (
          <div className="notice">{error}</div>
        ) : !data ? (
          <Spin />
        ) : data.image ? (
          <div
            className="pageFrame"
            style={{
              width: zoom + "%",
              aspectRatio: sideways ? 1 / ratio : ratio,
            }}
          >
            <div
              className="imgWrap"
              style={{
                width: sideways ? ratio * 100 + "%" : "100%",
                transform: "translate(-50%, -50%) rotate(" + rotate + "deg)",
                cursor: scan ? "crosshair" : "default",
              }}
              onPointerDown={(e) => {
                if (!scan || !e.isPrimary || e.button !== 0) return;
                clearCrop();
                start.current = point(e);
                e.currentTarget.setPointerCapture(e.pointerId);
              }}
              onPointerMove={(e) => {
                if (!scan || !start.current || !e.isPrimary) return;
                const [x, y] = start.current,
                  [a, b] = point(e);
                setBox([
                  Math.min(x, a),
                  Math.min(y, b),
                  Math.abs(x - a),
                  Math.abs(y - b),
                ]);
              }}
              onPointerCancel={clearCrop}
              onPointerUp={async (e) => {
                if (!start.current || !e.isPrimary) return;
                start.current = undefined;
                if (!box) return;
                const token = ++cropId.current;
                setSnippet("识别中…");
                try {
                  const out = await api<Preview>("preview", {
                    ...req,
                    crop: box,
                  });
                  if (token === cropId.current)
                    setSnippet(out.snippet || "没有识别到文字，请扩大选区");
                } catch (e) {
                  if (token !== cropId.current) return;
                  setSnippet("");
                  toast.error(message(e));
                }
              }}
            >
              <img
                src={data.image}
                alt="银行单据原件"
                draggable={false}
                onLoad={(e) => {
                  const img = e.currentTarget;
                  setRatio(img.naturalWidth / img.naturalHeight);
                  center();
                }}
              />
              {data.marks?.map((b, i) => (
                <mark key={i} style={rect(b)} />
              ))}
              {box && <span className="box" style={rect(box)} />}
            </div>
          </div>
        ) : (
          <table className="grid" style={{ fontSize: zoom * 0.14 }}>
            <tbody>
              {data.text
                ?.trimEnd()
                .split("\n")
                .map((line, i) => (
                  <tr key={i}>
                    <td>{i + 1}</td>
                    {line.split("\t").map((x, j) => (
                      <td key={j}>
                        {term && x.includes(term) ? <mark>{x}</mark> : x}
                      </td>
                    ))}
                  </tr>
                ))}
            </tbody>
          </table>
        )}
      </div>
      {data && !snippet && (
        <div className="rvReaderStatus">
          <Crosshair size={13} />
          <span>
            {term
              ? data.image
                ? data.marks?.length
                  ? "已定位 " + data.marks.length + " 处匹配"
                  : "本页未定位，请核对原件"
                : data.text?.includes(term)
                  ? "已定位匹配单元格"
                  : "本表未定位，请核对原件"
              : d.scanned.includes(page)
                ? "扫描原件 · 可框选识别"
                : "点击右侧账号或余额定位原文"}
          </span>
          <small>
            {d.sheets.length ? "XLSX" : "PDF"}　{page} / {d.count || 1}
          </small>
        </div>
      )}
      {snippet && (
        <div className="snippet" role="status">
          {snippet}
        </div>
      )}
    </div>
  );
}
