import { useEffect, useRef, useState } from "react";
import { Button, Input, Skeleton } from "antd";
import {
  ChevronLeft,
  ChevronRight,
  FileSearch,
  Languages,
  Minus,
  Plus,
  RotateCw,
} from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { errorText, includesQuery, recognition, type Entry } from "./model";

type PageContents = { image: string; text: string; error?: string };
type PreviewProps = {
  row: Entry;
  page: number;
  go: (p: number) => void;
  session: string;
  month: string;
  selecting: string;
  pickLabel: (value: string) => void;
};

// Offer only text prefixes for learning, without storing the adjacent number.
// Users can select a more precise label if the PDF merged multiple columns.
function Labels({
  text,
  selecting,
  pickLabel,
  zoom,
}: Pick<PreviewProps, "selecting" | "pickLabel"> & {
  text: string;
  zoom: number;
}) {
  const [query, search] = useState("");
  const [limit, more] = useState(200);
  const lines = text
    .split(/\r?\n/)
    .map((line, index) => ({ line, index }))
    .filter(
      ({ line, index }, _, all) =>
        (index < 50 || index >= all.length - 20) &&
        /^\p{L}/u.test(line.trim()) &&
        includesQuery(query, line),
    );
  const [selected, setSelected] = useState(-1);
  const [warning, warn] = useState("");
  return (
    <div className="label-lines">
      <div className="line-search">
        <div className="line">
          <b>选取{selecting}标签</b>
          <Input
            size="small"
            value={query}
            onChange={(e) => {
              search(e.target.value);
              more(200);
            }}
            aria-label="搜索原文行"
            placeholder="搜索本页原文"
            allowClear
          />
        </div>
        <small className={warning ? "missing" : "muted"}>
          {warning || "显示页首、页尾的候选行。可点击整行，或从行首拖选标签。"}
        </small>
      </div>
      {!lines.length && <p className="muted">本页未找到匹配的原文。</p>}
      {lines.slice(0, limit).map(({ line, index }) => (
        <button
          key={index}
          type="button"
          aria-pressed={selected === index}
          onClick={(e) => {
            const selectedText = window.getSelection();
            const precise =
              selectedText?.anchorNode &&
              e.currentTarget.contains(selectedText.anchorNode) &&
              selectedText.focusNode &&
              e.currentTarget.contains(selectedText.focusNode) &&
              selectedText.toString().trim();
            const label = (
              precise ||
              line.trim().split(/[:：=]|\s{2,}|\t|(?=\s*[-+−]?\p{Nd})/u, 1)[0]
            )
              .trim()
              .replace(/[：:\s]+$/, "");
            if (
              !/\p{L}/u.test(label) ||
              /\p{Nd}/u.test(label) ||
              label.length > 80
            ) {
              warn("请只选标签文字，也可在右侧手动填写。");
              return;
            }
            setSelected(index);
            warn("");
            pickLabel(label);
          }}
        >
          <span aria-hidden>{index + 1}</span>
          <span dir="auto" style={{ fontSize: (14 * zoom) / 100 }}>
            {line}
          </span>
        </button>
      ))}
      {limit < lines.length && (
        <Button type="link" onClick={() => more(limit + 200)}>
          再显示 200 行
        </Button>
      )}
    </div>
  );
}

export function Preview({
  row,
  page,
  go,
  month,
  session,
  selecting,
  pickLabel,
}: PreviewProps) {
  const [zoom, setZoom] = useState(100);
  const [attempt, retry] = useState(0);
  const [original, showOriginal] = useState(false);
  const [preview, setPreview] = useState<{
    key: string;
    contents: PageContents;
  }>();
  const box = useRef<HTMLDivElement>(null);
  const excel = /\.xlsx$/i.test(row.file);
  const maximum = row.pages || 1;
  const source = row.source;
  const method = recognition([row]);
  const key = JSON.stringify([session, month, source, page, attempt]);
  const pageData = preview?.key === key ? preview.contents : undefined;
  useEffect(() => {
    let active = true;
    box.current?.scrollTo(0, 0);
    void invoke<PageContents>("lite_preview", {
      session,
      month,
      source,
      page,
    }).then(
      (contents) => {
        if (active) setPreview({ key, contents });
      },
      (e) => {
        if (active)
          setPreview({
            key,
            contents: { error: errorText(e), image: "", text: "" },
          });
      },
    );
    return () => {
      active = false;
    };
  }, [source, page, key, month, session]);
  const word = excel ? "工作表" : "页";
  const choose = !!selecting && !original;
  const supported =
    page >= row.page &&
    page <= row.end_page &&
    (page <= row.page + 1 || page >= row.end_page - 1);
  const useImage = pageData?.image && !/\.html?$/i.test(row.file);
  useEffect(() => {
    showOriginal(false);
  }, [selecting]);
  return (
    <div className="preview">
      <div className="preview-file line">
        <FileSearch size={17} />
        <span className="truncate" title={row.file} dir="auto">
          {row.file}
        </span>
        {method && (
          <span
            className="recognition-method line"
            title={
              row.ocr_profile
                ? "离线识别。扫描文字不准确时，可在列表的「更多操作」中重新选择文字类型。"
                : "原件在本机离线读取"
            }
          >
            <Languages size={15} aria-hidden />
            {method}
          </span>
        )}
      </div>
      <div className="preview-tools split">
        <div className="line">
          {selecting && (
            <Button
              type="text"
              size="small"
              onClick={() => showOriginal(!original)}
            >
              {original ? "选原文" : "看原件"}
            </Button>
          )}
          <Button
            type="text"
            size="small"
            icon={<ChevronLeft size={17} />}
            aria-label={"上一" + word}
            onClick={() => go(page - 1)}
            disabled={page <= 1}
          />
          <select
            value={page}
            aria-label={excel ? "工作表序号" : "页码"}
            onChange={(e) => go(Number(e.target.value))}
          >
            {Array.from({ length: maximum }, (_, i) => (
              <option key={i} value={i + 1}>
                {excel ? "工作表 " : ""}
                {i + 1} / {maximum}
              </option>
            ))}
          </select>
          <Button
            type="text"
            size="small"
            icon={<ChevronRight size={17} />}
            aria-label={"下一" + word}
            onClick={() => go(page + 1)}
            disabled={page >= maximum}
          />
        </div>
        <div className="line">
          <Button
            type="text"
            size="small"
            icon={<Minus size={16} />}
            aria-label="缩小原件"
            disabled={zoom <= 50}
            onClick={() => setZoom(zoom - 25)}
          />
          <Button
            type="text"
            size="small"
            title="恢复默认缩放"
            onClick={() => setZoom(100)}
          >
            {zoom}%
          </Button>
          <Button
            type="text"
            size="small"
            icon={<Plus size={16} />}
            aria-label="放大原件"
            disabled={zoom >= 300}
            onClick={() => setZoom(zoom + 25)}
          />
        </div>
      </div>
      <div
        className="paper-view"
        ref={box}
        tabIndex={0}
        aria-label="原件内容"
        aria-busy={!pageData}
      >
        {!pageData ? (
          <div className="paper-loader">
            <Skeleton active paragraph={{ rows: 6 }} />
          </div>
        ) : choose && !supported ? (
          <div className="paper-error">
            请选择该记录的前两页或最后两页。
            <Button type="link" onClick={() => go(row.page)}>
              返回起始页
            </Button>
          </div>
        ) : choose && pageData.text ? (
          <Labels
            key={key}
            text={pageData.text}
            selecting={selecting}
            pickLabel={pickLabel}
            zoom={zoom}
          />
        ) : choose && useImage ? (
          <div className="paper-error">
            本页暂时没有可选文字。可对照原件手动填写标签。
            <Button type="link" onClick={() => showOriginal(true)}>
              看原件
            </Button>
          </div>
        ) : useImage ? (
          <img
            src={pageData.image}
            alt={row.file + " · " + word + " " + page}
            style={{ width: zoom + "%" }}
          />
        ) : pageData.text ? (
          <pre dir="auto" style={{ fontSize: (14 * zoom) / 100 + "px" }}>
            {pageData.text}
          </pre>
        ) : (
          <div className="paper-error" role="alert">
            <p>{pageData.error || "没有读取到原件内容"}</p>
            <Button
              onClick={() => retry(attempt + 1)}
              icon={<RotateCw size={15} />}
            >
              重试
            </Button>
          </div>
        )}
      </div>
    </div>
  );
}
