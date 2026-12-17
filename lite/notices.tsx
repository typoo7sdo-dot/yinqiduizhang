import { Button, Modal, Progress } from "antd";
import { FileCheck2, FolderOpen, FileSpreadsheet } from "lucide-react";
import type { Desk } from "./use-desk";

export function Notices({ desk }: { desk: Desk }) {
  const { progress: p, result, receipt } = desk;
  return (
    <>
      {p && (
        <Modal
          open
          centered
          width={472}
          closable={false}
          keyboard={false}
          maskClosable={false}
          title={p.pausing ? "完成当前文件后停止" : "正在读取对账单"}
          footer={
            <Button
              onClick={desk.pause}
              disabled={p.pausing || p.done + 1 === p.total}
            >
              停止后续导入
            </Button>
          }
        >
          <div role="status" className="import-progress">
            <div className="break">{p.file}</div>
            <Progress
              percent={Math.round((100 * p.done) / p.total)}
              showInfo={false}
              strokeColor="#106552"
            />
            <div className="split small">
              <span>
                已处理 {p.done} / {p.total} 份
              </span>
              <span>新增 {p.added} 条记录</span>
            </div>
          </div>
        </Modal>
      )}
      {result && (
        <Modal
          open
          centered
          title={result.done < result.total ? "已停止导入" : "导入结果"}
          onCancel={desk.closeResult}
          footer={
            <Button type="primary" onClick={desk.closeResult}>
              完成
            </Button>
          }
        >
          <p>
            已处理 {result.done} / {result.total} 份文件，新增 {result.added}{" "}
            条记录。
          </p>
          {result.done < result.total && (
            <p className="muted">
              再次选择文件或文件夹，即可继续导入。已读取的文件将自动跳过。
            </p>
          )}
          {result.notes.length > 0 && (
            <div className="note-list" tabIndex={0}>
              {result.notes.map((item, i) => (
                <div key={i} className="break">
                  <b>{item.file}</b>
                  <div className="muted">{item.message}</div>
                </div>
              ))}
            </div>
          )}
        </Modal>
      )}
      {receipt && (
        <Modal
          open
          centered
          title={
            <span className="line">
              <FileCheck2 size={20} color="#106552" />
              {receipt.kind === "template"
                ? "账户台账模板已就绪"
                : "已导出 " + receipt.count + " 条记录"}
            </span>
          }
          onCancel={desk.closeReceipt}
          footer={
            <div className="split">
              <Button type="text" onClick={desk.closeReceipt}>
                完成
              </Button>
              <div className="actions">
                <Button
                  icon={<FolderOpen size={16} />}
                  onClick={() => desk.open("folder")}
                  disabled={!!desk.busy}
                >
                  打开所在文件夹
                </Button>
                <Button
                  type="primary"
                  icon={<FileSpreadsheet size={16} />}
                  onClick={() => desk.open("export")}
                  disabled={!!desk.busy}
                >
                  打开文件
                </Button>
              </div>
            </div>
          }
        >
          <p className="receipt break">{receipt.path}</p>
        </Modal>
      )}
    </>
  );
}
