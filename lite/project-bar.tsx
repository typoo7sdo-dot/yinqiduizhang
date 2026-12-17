import { useState } from "react";
import { App, Button, Dropdown, Input, Modal, Switch } from "antd";
import {
  Archive,
  BookUser,
  CalendarDays,
  CalendarPlus,
  Check,
  ChevronDown,
  FolderOpen,
  LogOut,
  Plus,
  RefreshCw,
  Settings,
} from "lucide-react";
import { monthLabel, type Project, type Snapshot } from "./model";
import type { Desk } from "./use-desk";

type Props = { desk: Desk; project: Project };

export function ProjectBar({
  desk,
  project,
  manage,
}: Props & { manage: () => void }) {
  const [settings, show] = useState(false);
  const disabled = !!desk.busy;
  return (
    <>
      <div className="project-bar line">
        <Dropdown
          trigger={["click"]}
          disabled={disabled}
          menu={{
            items: [
              {
                key: "root",
                icon: <FolderOpen size={16} />,
                label: "打开项目文件夹",
              },
              {
                key: "backup",
                icon: <Archive size={16} />,
                label: "备份项目数据库",
              },
              { type: "divider" },
              {
                key: "close",
                icon: <LogOut size={16} />,
                label: "关闭并切换项目",
              },
            ],
            onClick: ({ key }) => {
              if (key === "close") void desk.closeProject();
              else if (key === "root") void desk.open("root");
              else if (key === "backup") void desk.backup();
            },
          }}
        >
          <button
            type="button"
            className="project-toggle line"
            title={project.root}
            aria-label={"项目菜单 " + project.name}
            disabled={disabled}
          >
            <span className="truncate">{project.name}</span>
            <ChevronDown size={15} />
          </button>
        </Dropdown>
        {!!project.last && <MonthMenu desk={desk} project={project} />}
      </div>
      <div className="actions project-tools">
        <Button
          icon={<BookUser size={17} />}
          disabled={disabled || !desk.data}
          onClick={manage}
        >
          账户台账
        </Button>
        <Button
          type="text"
          icon={<FolderOpen size={17} />}
          disabled={disabled}
          title={project.root}
          onClick={() => desk.open("root")}
        >
          项目文件夹
        </Button>
        <Button
          type="text"
          icon={<Settings size={17} />}
          title="项目设置"
          aria-label="项目设置"
          disabled={disabled || !desk.data}
          onClick={() => show(true)}
        />
        <Button
          type="text"
          icon={<RefreshCw size={16} />}
          title="刷新记录"
          aria-label="刷新记录"
          disabled={disabled}
          onClick={desk.reload}
        />
      </div>
      {settings && desk.data && (
        <Preferences desk={desk} data={desk.data} close={() => show(false)} />
      )}
    </>
  );
}

export function MonthMenu({ desk, project }: Props) {
  const [adding, show] = useState(false);
  const current = project.last;
  const disabled = !!desk.busy;
  return (
    <>
      {current ? (
        <Dropdown
          trigger={["click"]}
          disabled={disabled}
          menu={{
            selectedKeys: [current],
            className: "months-list",
            items: [
              { key: "new", label: "新建月份", icon: <Plus size={15} /> },
              { type: "divider" },
              ...[...project.months]
                .sort()
                .reverse()
                .map((m) => ({
                  key: m,
                  label: monthLabel(m),
                  icon:
                    m === current ? (
                      <Check size={15} />
                    ) : (
                      <CalendarDays size={15} />
                    ),
                })),
            ],
            onClick: ({ key }) => {
              if (key === "new") show(true);
              else if (key !== current) void desk.chooseMonth(key);
            },
          }}
        >
          <button
            className="month-toggle line"
            disabled={disabled}
            type="button"
          >
            <CalendarDays size={16} />
            {monthLabel(current)}
            <ChevronDown size={15} />
          </button>
        </Dropdown>
      ) : (
        <Button
          type="primary"
          size="large"
          icon={<CalendarPlus size={18} />}
          onClick={() => show(true)}
          disabled={disabled}
        >
          新建月份
        </Button>
      )}
      {adding && (
        <AddMonth project={project} desk={desk} close={() => show(false)} />
      )}
    </>
  );
}

function AddMonth({ project, desk, close }: Props & { close: () => void }) {
  const today = new Date();
  const initial = project.last
    ? new Date(
        Number(project.last.slice(0, 4)),
        Number(project.last.slice(5)),
        1,
      )
    : today;
  const [month, setMonth] = useState(
    initial.getFullYear() +
      "-" +
      String(initial.getMonth() + 1).padStart(2, "0"),
  );
  const exists = project.months.includes(month);
  const busy = !!desk.busy;
  const ready = /^\d{4}-(0[1-9]|1[0-2])$/.test(month) && month >= "1900-01";
  return (
    <Modal
      open
      centered
      title="新建月份"
      width={414}
      maskClosable={false}
      keyboard={!busy}
      closable={!busy}
      cancelButtonProps={{ disabled: busy }}
      confirmLoading={busy}
      okButtonProps={{ disabled: !ready }}
      okText={exists ? "打开月份" : "创建月份"}
      onOk={async () => {
        if (ready && (await desk.chooseMonth(month))) close();
      }}
      onCancel={close}
    >
      <label className="field-head" htmlFor="month">
        对账单所属月份
      </label>
      <Input
        autoFocus
        id="month"
        type="month"
        min="1900-01"
        max="9999-12"
        required
        value={month}
        disabled={busy}
        onChange={(e) => setMonth(e.target.value)}
      />
      <p className="small">
        {exists
          ? "项目内已有该月份，可直接打开。"
          : "应收清单沿用之前最近一个月的选择，首次默认勾选全部正常账户。可在当月单独调整。"}
      </p>
    </Modal>
  );
}

function Preferences({
  desk,
  data,
  close,
}: {
  desk: Desk;
  data: Snapshot;
  close: () => void;
}) {
  const { message } = App.useApp();
  const [allow, setAllow] = useState(data.allow_missing_bank);
  const busy = !!desk.busy;
  return (
    <Modal
      open
      centered
      title="项目设置"
      width={460}
      maskClosable={false}
      keyboard={!busy}
      closable={!busy}
      cancelButtonProps={{ disabled: busy }}
      confirmLoading={busy}
      okText="保存设置"
      onCancel={close}
      onOk={async () => {
        if (allow !== data.allow_missing_bank) {
          if (
            !(await desk.apply({
              action: "settings",
              allow_missing_bank: allow,
            }))
          )
            return;
          void message.success("本项目的导出设置已更新");
        }
        close();
      }}
    >
      <div className="split preference">
        <label htmlFor="allow-missing">允许开户行留空导出</label>
        <Switch
          id="allow-missing"
          checked={allow}
          onChange={setAllow}
          disabled={busy}
        />
      </div>
      <p className="small">
        {allow
          ? "开户行缺失时，其他三项完整且无冲突的记录可导出。"
          : "开户行缺失的记录需先补全并复核，才能导出。"}
        此设置适用于项目内所有月份。开户行冲突始终需要复核。
      </p>
    </Modal>
  );
}
