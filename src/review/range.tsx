import { Row, Task } from "../data";
import { pageRange, sameOrigin, validPages } from "./model";

type Props = {
  task: Task;
  row: Row;
  edited: Row;
  page: number;
  edit: (change: Partial<Row>) => void;
  compareEnds: () => void;
};

export function PageRange({
  task,
  row,
  edited: r,
  page,
  edit,
  compareEnds,
}: Props) {
  const d = task.docs[row.source];
  if (d.count <= 1) return null;
  const valid = validPages(r, d.count);
  const overlaps = task.rows.filter(
    (x) =>
      x.id !== row.id &&
      x.source === row.source &&
      x.state !== "excluded" &&
      x.page <= r.end_page &&
      x.end_page >= r.page,
  );
  const bank = d.kind === "bank";
  const multi = valid && r.end_page > r.page;
  return (
    <div className="rvPages">
      <div className="rvPagesTop">
        <strong>
          {d.sheets.length ? "工作表" : "原件"}{" "}
          {valid ? pageRange(r) : "页码待核实"} {d.sheets.length ? "" : "页"}
        </strong>
        {multi && (
          <button className="link" onClick={compareEnds}>
            并排核对首尾
          </button>
        )}
      </div>
      <details>
        <summary>{bank ? "设置同一账户的连续页" : "修改原件范围"}</summary>
        <div className="pair">
          <label>
            起始页
            <input
              type="number"
              min={1}
              max={d.count}
              step={1}
              value={r.page || ""}
              onChange={(e) => edit({ page: +e.target.value })}
            />
          </label>
          <label>
            结束页
            <input
              type="number"
              min={1}
              max={d.count}
              step={1}
              value={r.end_page || ""}
              onChange={(e) => edit({ end_page: +e.target.value })}
            />
          </label>
          <button className="link" onClick={() => edit({ page })}>
            从第 {page} 页开始
          </button>
          <button className="link" onClick={() => edit({ end_page: page })}>
            到第 {page} 页结束
          </button>
        </div>
        {bank ? (
          <p>
            将同一账户、同一账期的连续页记为一条。核实末笔交易、账号、币种及截止日期后再确认。其他记录不会自动合并。
          </p>
        ) : (
          <p>请仅关联同一张调节表的页面。更改页码后须重新核实调节项目。</p>
        )}
      </details>
      {!valid ? (
        <p className="warn">请输入 1 至 {d.count} 之间的连续页码。</p>
      ) : (
        <>
          {!sameOrigin(row, r) && (
            <p className="warn">
              页码已改，原候选值不会自动重算，请对照新范围修正。
            </p>
          )}
          {overlaps.length > 0 && (multi || !sameOrigin(row, r)) && (
            <p className="warn">
              此范围内另有 {overlaps.length}{" "}
              条记录，请检查是否重复或属于其他账户。
            </p>
          )}
        </>
      )}
    </div>
  );
}
