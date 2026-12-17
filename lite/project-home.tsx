import { useState } from "react";
import { Button, Input, Modal } from "antd";
import {
  ChevronRight,
  FolderClosed,
  FolderOpen,
  FolderPlus,
  History,
} from "lucide-react";
import { StatementArt } from "./brand";
import type { Home } from "./model";
import type { Desk } from "./use-desk";

type StartProps = { home: Home; desk: Desk };

export function ProjectHome({ desk, home }: StartProps) {
  const [creating, setCreating] = useState(false);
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
              onClick={() => setCreating(true)}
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
      {creating && <Create desk={desk} close={() => setCreating(false)} />}
    </div>
  );
}

function Create({ desk, close }: { desk: Desk; close: () => void }) {
  const [name, setName] = useState("");
  const busy = !!desk.busy;
  const ready = !!name.trim();
  async function create() {
    if (!ready || busy) return;
    await desk.openProject({ mode: "create", name: name.trim() });
  }
  return (
    <Modal
      title="新建项目"
      open
      centered
      width={460}
      maskClosable={false}
      onCancel={close}
      keyboard={!busy}
      closable={!busy}
      cancelButtonProps={{ disabled: busy }}
      confirmLoading={busy}
      okButtonProps={{ disabled: !ready }}
      okText="选择位置并创建"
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
        onPressEnter={create}
      />
      <p className="small">下一步选择保存位置，程序会新建同名文件夹。</p>
    </Modal>
  );
}
