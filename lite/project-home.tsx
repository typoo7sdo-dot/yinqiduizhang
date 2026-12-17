import { useState } from "react";
import { Button, Input, Modal } from "antd";
import {
  ChevronRight,
  FolderClosed,
  FolderOpen,
  FolderPlus,
  History,
  Import,
} from "lucide-react";
import { StatementArt } from "./brand";
import { monthLabel, type Home, type Legacy } from "./model";
import type { Desk } from "./use-desk";

type StartProps = { home: Home; desk: Desk };

export function ProjectHome({ desk, home }: StartProps) {
  const [dialog, show] = useState<"new" | Legacy>();
  const busy = !!desk.busy;
  const recents = home.recent.length > 0;
  return (
    <div className="start-wrap">
      <section className={recents ? "start with-history" : "start"}>
        <div className="start-actions">
          <StatementArt />
          <h1>对账单项目</h1>
          <p>按月整理银行对账单，在项目中保留账号和格式记忆。</p>
          <div className="actions">
            <Button
              size="large"
              type="primary"
              disabled={busy}
              icon={<FolderPlus size={18} />}
              onClick={() => show("new")}
            >
              新建项目
            </Button>
            <Button
              size="large"
              disabled={busy}
              icon={<FolderOpen size={18} />}
              onClick={() => desk.openProject({ mode: "open" })}
            >
              打开项目
            </Button>
          </div>
          {home.legacy && (
            <Button
              type="link"
              icon={<Import size={16} />}
              disabled={busy}
              loading={desk.busy === "正在读取旧版资料"}
              onClick={async () => {
                const data = await desk.prepare();
                if (data) show(data);
              }}
            >
              迁移旧版资料
            </Button>
          )}
        </div>
        {recents && (
          <div className="history">
            <h2 className="line">
              <History size={18} />
              最近项目
            </h2>
            <div className="recent-list">
              {home.recent.map((path) => (
                <button
                  className="recent-row"
                  key={path}
                  title={path}
                  disabled={busy}
                  onClick={() => desk.openProject({ mode: "recent", path })}
                >
                  <FolderClosed size={21} />
                  <span>
                    <strong className="truncate">
                      {path.split(/[\\/]/).at(-1)}
                    </strong>
                    <small className="truncate muted">{path}</small>
                  </span>
                  <ChevronRight size={16} />
                </button>
              ))}
            </div>
          </div>
        )}
      </section>
      {dialog && (
        <Create
          legacy={dialog === "new" ? undefined : dialog}
          desk={desk}
          close={() => show(undefined)}
        />
      )}
    </div>
  );
}

function Create({
  legacy,
  desk,
  close,
}: {
  legacy?: Legacy;
  desk: Desk;
  close: () => void;
}) {
  const [name, setName] = useState(legacy ? "银行对账单" : "");
  const [months, setMonths] = useState<Record<string, string>>(() =>
    Object.fromEntries(legacy?.files.map((f) => [f.source, f.month]) ?? []),
  );
  const counts = new Map<string, number>();
  let unassigned = 0;
  for (const file of legacy?.files ?? []) {
    const month = months[file.source];
    if (month && month >= "1900-01" && month <= "9999-12" && month.length === 7)
      counts.set(month, (counts.get(month) || 0) + file.rows);
    else unassigned++;
  }
  const busy = !!desk.busy;
  const ready = !!name.trim() && !unassigned;
  async function create() {
    if (!ready || busy) return;
    if (legacy) await desk.migrate(legacy.token, name.trim(), months);
    else await desk.openProject({ mode: "create", name: name.trim() });
  }
  return (
    <Modal
      title={legacy ? "将旧版资料复制到新项目" : "新建项目"}
      open
      centered
      width={legacy ? 700 : 460}
      maskClosable={false}
      onCancel={close}
      keyboard={!busy}
      closable={!busy}
      cancelButtonProps={{ disabled: busy }}
      confirmLoading={busy}
      okButtonProps={{ disabled: !ready }}
      okText={legacy ? "选择位置并复制" : "选择位置并创建"}
      onOk={create}
    >
      <label className="field-head" htmlFor="project-name">
        项目名称
      </label>
      <Input
        id="project-name"
        autoFocus
        value={name}
        disabled={busy}
        placeholder="如 西非大区银行对账单"
        maxLength={100}
        onChange={(e) => setName(e.target.value)}
        onPressEnter={legacy ? undefined : create}
      />
      {!legacy ? (
        <p className="small">下一步选择保存位置，程序会新建同名文件夹。</p>
      ) : (
        <>
          <p>
            {legacy.files.length} 份原件 · {legacy.accounts} 个账号 ·{" "}
            {legacy.rules} 条格式记忆 · {legacy.exports} 份历史导出
          </p>
          {!!legacy.files.length && (
            <div className="migration-list">
              <table>
                <thead>
                  <tr>
                    <th>原件</th>
                    <th>记录数</th>
                    <th>归档月份</th>
                  </tr>
                </thead>
                <tbody>
                  {legacy.files.map((f) => (
                    <tr key={f.source}>
                      <td className="break">{f.file}</td>
                      <td>{f.rows}</td>
                      <td>
                        <input
                          aria-label={f.file + " 归档月份"}
                          type="month"
                          min="1900-01"
                          max="9999-12"
                          disabled={busy}
                          value={months[f.source]}
                          onChange={(e) =>
                            setMonths({ ...months, [f.source]: e.target.value })
                          }
                          required
                        />
                      </td>
                    </tr>
                  ))}
                </tbody>
              </table>
            </div>
          )}
          {counts.size > 0 && (
            <div className="month-totals" role="status">
              {[...counts.keys()]
                .sort()
                .map((m) => monthLabel(m) + " " + counts.get(m) + " 条")
                .join("　·　")}
            </div>
          )}
          {unassigned > 0 && (
            <p className="attention">请为 {unassigned} 份原件指定归档月份。</p>
          )}
          <p className="small">
            请核对归档月份。旧版文件保持原样。
            {(legacy.extra > 0 || legacy.exports > 0) && (
              <>
                历史导出
                {legacy.extra > 0 && "及 " + legacy.extra + " 份未关联原件"}
                保存在新项目的「旧版资料归档」中。
              </>
            )}
          </p>
        </>
      )}
    </Modal>
  );
}
