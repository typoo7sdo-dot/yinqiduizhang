import { ComponentType, FormEvent, useEffect, useRef, useState } from "react";
import { App, Button, Input, Modal, Spin } from "antd";
import {
  ArrowUpRight,
  ChevronRight,
  Folder,
  FolderOpen,
  FolderPlus,
  Files,
  ClipboardList,
  ScanSearch,
  FolderClock,
  Plus,
  CalendarPlus,
} from "lucide-react";
import { api, bindProject, ProjectInfo, message, Task } from "./data";

export type ProjectActions = {
  project: ProjectInfo;
  switching: boolean;
  switchProject: () => void;
  closeProject: () => void;
  reload: () => void;
};

export function Emblem() {
  return (
    <svg width="35" height="35" viewBox="0 0 36 36" aria-hidden="true">
      <rect width="36" height="36" rx="10" fill="#0e5c4a" />
      <path d="M7 11.5L18 6l11 5.5-11 5.6z" fill="#d0f59a" />
      <path
        d="M7 18l11 5.5L29 18M7 24.5L18 30l11-5.5"
        fill="none"
        stroke="#fff"
        strokeWidth="2.8"
        strokeLinejoin="round"
      />
    </svg>
  );
}

function ProjectArt() {
  return (
    <svg className="projectArt" viewBox="0 0 322 178" aria-hidden="true">
      <defs>
        <linearGradient id="projectPaper" x1="0" x2=".8" y1="0" y2="1">
          <stop stopColor="#f7ffed" />
          <stop offset="1" stopColor="#c8e8d9" />
        </linearGradient>
        <linearGradient id="projectFolder" x1=".1" x2=".2" y1="0" y2="1">
          <stop stopColor="#67b695" />
          <stop offset="1" stopColor="#328064" />
        </linearGradient>
      </defs>
      <g fill="none" stroke="#9cf1bd" strokeWidth=".8" opacity=".28">
        <path d="M12 135H305M32 148H222M230 148h48M42 122H6M250 105H315" />
        <circle cx="260" cy="39" r="2" fill="#9cf1bd" />
        <path d="M57 62h10m-5-5v10m191 8h14m-7-7v14" />
      </g>
      <g transform="translate(76 25) rotate(-6 86 75)">
        <path
          d="M9 14H60l12 11h88a9 9 0 0 1 9 9v83H9a9 9 0 0 1-9-9V23a9 9 0 0 1 9-9"
          fill="#98d3a0"
        />
        <rect
          x="15"
          y="16"
          width="128"
          height="94"
          rx="6"
          fill="#419173"
          transform="rotate(12 79 63)"
        />
        <g transform="rotate(-4 85 62)">
          <rect
            x="21"
            y="1"
            width="124"
            height="110"
            rx="6"
            fill="url(#projectPaper)"
          />
          <path
            d="M35 19h38"
            stroke="#1a7157"
            strokeWidth="5"
            strokeLinecap="round"
          />
          <path
            d="M36 32H126M36 43H126M36 54H126M36 65H126"
            stroke="#a4c5af"
            strokeWidth="2"
          />
          <path
            d="M91 23h31"
            stroke="#1a7157"
            strokeWidth="3"
            strokeLinecap="round"
          />
        </g>
        <path
          d="M5 114l12-53a10 10 0 0 1 10-8h64l13-11h74a8 8 0 0 1 8 10l-13 58a12 12 0 0 1-12 10H10q-7 0-5-6"
          fill="url(#projectFolder)"
          stroke="#9bd5aa"
        />
        <path
          d="M32 72H79m-50 10h34"
          stroke="#d2f7c5"
          strokeWidth="3.6"
          strokeLinecap="round"
        />
        <circle
          cx="151"
          cy="110"
          r="26"
          fill="#c5ef88"
          stroke="#205d45"
          strokeWidth="2"
        />
        <path
          d="m140 110 7 7 15-16"
          fill="none"
          stroke="#114a36"
          strokeWidth="4"
          strokeLinecap="round"
          strokeLinejoin="round"
        />
      </g>
    </svg>
  );
}

function Recent({
  paths,
  choose,
  busy,
}: {
  paths?: string[];
  choose: (path: string) => void;
  busy: boolean;
}) {
  return (
    <div className="recentProjects">
      <h2>
        <FolderClock size={18} />
        最近项目
      </h2>
      {paths === undefined ? (
        <Spin />
      ) : paths.length ? (
        <div className="recentList">
          {paths.map((path) => (
            <button
              disabled={busy}
              key={path}
              title={path}
              onClick={() => choose(path)}
            >
              <span className="projectGlyph">
                <Folder size={20} />
              </span>
              <span className="recentName">
                <strong>
                  {path.split(/[\\/]/).filter(Boolean).at(-1) || path}
                </strong>
                <small>{path}</small>
              </span>
              <ChevronRight size={16} />
            </button>
          ))}
        </div>
      ) : (
        <div className="recentBlank">
          <FolderOpen size={37} strokeWidth={1.3} />
          <p>暂无最近项目</p>
        </div>
      )}
    </div>
  );
}

type OpenArgs =
  | { mode: "create"; name: string }
  | { mode: "open" }
  | { mode: "recent"; path: string };

export function Projects({ Desk }: { Desk: ComponentType<ProjectActions> }) {
  const { message: toast } = App.useApp();
  const [project, select] = useState<ProjectInfo>();
  const [recent, showRecent] = useState<string[]>();
  const [busy, setBusy] = useState(false);
  const [generation, restart] = useState(0);
  const [picker, switcher] = useState(false);
  const [creating, create] = useState(false);
  const [name, update] = useState("");
  const active = useRef(false);
  const request = useRef(0);
  async function refreshRecent() {
    const id = ++request.current;
    try {
      const list = await api<string[]>("recent_projects");
      if (request.current === id) showRecent([...new Set(list)]);
    } catch (e) {
      if (request.current === id) {
        showRecent([]);
        toast.error(message(e));
      }
    }
  }
  useEffect(() => {
    let live = true;
    // When the WebView reloads, the native window may still own the lock.
    void api<ProjectInfo | null>("active_project")
      .then((p) => {
        if (live && p && !active.current) {
          bindProject(p);
          select(p);
        }
      })
      .catch((e) => {
        if (live) toast.error(message(e));
      });
    void refreshRecent();
    return () => {
      live = false;
    };
  }, []);
  async function transition(args?: OpenArgs) {
    if (active.current) return;
    active.current = true;
    setBusy(true);
    try {
      let next: ProjectInfo | undefined;
      if (args) {
        const p = await api<ProjectInfo | null>("open_project", args);
        if (!p) return;
        next = p;
      } else await api<void>("close_project");
      // Only bind a workspace that the native layer has successfully opened.
      bindProject(next);
      select(next);
      switcher(false);
      create(false);
      update("");
      restart((g) => g + 1);
      void refreshRecent();
    } catch (e) {
      toast.error({ content: message(e), duration: 7 });
    } finally {
      setBusy(false);
      active.current = false;
    }
  }
  const actions = (
    <div className="projectActions">
      <Button
        size="large"
        type="primary"
        disabled={busy}
        icon={<FolderPlus size={19} />}
        onClick={() => create(true)}
      >
        新建项目
      </Button>
      <Button
        size="large"
        disabled={busy}
        icon={<FolderOpen size={19} />}
        onClick={() => transition({ mode: "open" })}
      >
        打开项目
      </Button>
    </div>
  );
  const recentList = (
    <Recent
      paths={recent?.filter((path) => path !== project?.root)}
      busy={busy}
      choose={(path) => transition({ mode: "recent", path })}
    />
  );
  function submit(e?: FormEvent) {
    e?.preventDefault();
    if (!busy && name.trim())
      void transition({ mode: "create", name: name.trim() });
  }
  return (
    <>
      {project ? (
        <Desk
          key={project.session + "-" + generation}
          project={project}
          switching={busy}
          reload={() => restart((g) => g + 1)}
          switchProject={() => {
            switcher(true);
            void refreshRecent();
          }}
          closeProject={() => void transition()}
        />
      ) : (
        <div className="projectStart">
          <div className="projectLanding">
            <div className="projectLead">
              <div>
                <Emblem />
                <h1>银企对账助手</h1>
              </div>
              <ProjectArt />
              {actions}
            </div>
            {recentList}
          </div>
        </div>
      )}
      <Modal
        open={picker && !creating}
        title="切换项目"
        width={510}
        footer={null}
        onCancel={() => !busy && switcher(false)}
        destroyOnHidden
      >
        <div className="projectSwitcher">
          {actions}
          {recentList}
        </div>
      </Modal>
      <Modal
        open={creating}
        title="新建项目"
        width={465}
        okText="选择保存位置"
        cancelText="取消"
        okButtonProps={{ disabled: !name.trim() }}
        confirmLoading={busy}
        onCancel={() => {
          if (!busy) {
            create(false);
            update("");
          }
        }}
        onOk={() => submit()}
        destroyOnHidden
      >
        <form className="projectForm" onSubmit={submit}>
          <label>
            项目名称
            <Input
              autoFocus
              aria-label="项目名称"
              value={name}
              placeholder="例如，海外子公司对账"
              onChange={(e) => update(e.target.value)}
            />
          </label>
          <p>选择保存位置后，将在其中创建同名项目文件夹。</p>
        </form>
      </Modal>
    </>
  );
}

export function EmptyProject({
  name,
  start,
  busy,
}: {
  name: string;
  start: () => void;
  busy: boolean;
}) {
  return (
    <section className="projectFirst">
      <span className="monthGlyph">
        <CalendarPlus size={31} />
      </span>
      <h1>{name}</h1>
      <p>为第一个对账月份建立资料目录。</p>
      <Button
        type="primary"
        size="large"
        icon={<Plus size={17} />}
        disabled={busy}
        onClick={start}
      >
        新建月份
      </Button>
    </section>
  );
}

export function EmptyMonth({
  task,
  append,
  scan,
  scope,
  files,
  folder,
  busy,
}: {
  task: Task;
  append: () => void;
  scan: () => void;
  scope: () => void;
  files: () => void;
  folder: () => void;
  busy: boolean;
}) {
  return (
    <section className="monthStart">
      <div className="monthCanvas">
        <div className="monthTitle">
          <h1>{task.month.replace("-", " 年 ")} 月</h1>
          {!!task.docs.length && (
            <button disabled={busy} onClick={files} className="inlineLink">
              <Files size={17} />
              查看文件清单与历史版本
            </button>
          )}
          <button disabled={busy} onClick={folder} className="inlineLink">
            <FolderOpen size={17} />
            打开当月目录
            <ArrowUpRight size={15} />
          </button>
        </div>
        <div className="monthStartCard">
          <span className="monthGlyph">
            <Files size={33} strokeWidth={1.7} />
          </span>
          <h2>导入本月对账资料</h2>
          <p>导入银行对账单和余额调节表，识别后自动整理账户清单。</p>
          <Button
            type="primary"
            size="large"
            icon={<FolderPlus size={18} />}
            disabled={busy}
            onClick={append}
          >
            导入资料
          </Button>
        </div>
        <div className="monthTools">
          <button disabled={busy} onClick={scan}>
            <ScanSearch size={22} />
            <span>
              <strong>扫描新增</strong>
              <small>已将原件放入当月 01、02 目录</small>
            </span>
            <ChevronRight size={17} />
          </button>
          <button disabled={busy} onClick={scope}>
            <ClipboardList size={22} />
            <span>
              <strong>应对账清单</strong>
              <small>
                {task.scope?.accounts.length
                  ? (task.scope.from_month
                      ? "沿用 " + task.scope.from_month + " · "
                      : "已登记 ") +
                    task.scope.accounts.length +
                    " 户，查看清单"
                  : "可选，导入台账或手工添加账户"}
              </small>
            </span>
            <ChevronRight size={17} />
          </button>
        </div>
      </div>
    </section>
  );
}
