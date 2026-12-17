import { useEffect, useRef, useState } from "react";
import { Button, Skeleton } from "antd";
import {
  ChevronLeft,
  ChevronRight,
  FileSearch,
  Minus,
  Plus,
  RotateCw,
} from "lucide-react";
import { invoke } from "@tauri-apps/api/core";
import { errorText, type Entry } from "./model";

type PageContents = { image: string; text: string; error?: string };
type PreviewProps = {
  row: Entry;
  page: number;
  go: (p: number) => void;
  session: string;
  month: string;
};

export function Preview({ row, page, go, month, session }: PreviewProps) {
  const [zoom, setZoom] = useState(100);
  const [attempt, retry] = useState(0);
  const [preview, setPreview] = useState<{
    key: string;
    contents: PageContents;
  }>();
  const box = useRef<HTMLDivElement>(null);
  const excel = /\.xlsx$/i.test(row.file);
  const maximum = row.pages || 1;
  const source = row.source;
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
  return (
    <div className="preview">
      <div className="preview-file line">
        <FileSearch size={17} />
        <span className="truncate" title={row.file}>
          {row.file}
        </span>
      </div>
      <div className="preview-tools split">
        <div className="line">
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
        ) : pageData.image ? (
          <img
            src={pageData.image}
            alt={row.file + " · " + word + " " + page}
            style={{ width: zoom + "%" }}
          />
        ) : pageData.text ? (
          <pre style={{ fontSize: (14 * zoom) / 100 + "px" }}>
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
