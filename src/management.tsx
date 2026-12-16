import { App, Button } from "antd";
import {
  DatabaseBackup,
  Trash2,
  PencilLine,
  FolderOpen,
  Copy,
  ArchiveRestore,
} from "lucide-react";
import { api, Config, Summary, message, ProjectInfo } from "./data";
export function Archive({
  items,
  load,
}: {
  items: Summary[];
  load: (id: string) => void;
}) {
  return (
    <section>
      <h1>月份记录</h1>
      <p>选择月份，继续该月的识别、对账和复核。</p>
      <div className="panel">
        <table>
          <thead>
            <tr>
              <th>月份</th>
              <th>已处理文件</th>
              <th>单据已通过</th>
              <th>最后更新</th>
              <th />
            </tr>
          </thead>
          <tbody>
            {items.map((h) => (
              <tr key={h.id}>
                <td>{h.month}</td>
                <td>
                  {h.done} / {h.files}
                </td>
                <td>
                  {h.ready} / {h.total}
                </td>
                <td>{h.updated}</td>
                <td>
                  <Button onClick={() => load(h.id)}>打开月份</Button>
                </td>
              </tr>
            ))}
          </tbody>
        </table>
        {!items.length && <p className="muted">尚未新建月份</p>}
      </div>
    </section>
  );
}
export function Setup({
  config: c,
  project,
  run,
  reload,
  folder,
  settings,
  refresh,
}: {
  config?: Config;
  project: ProjectInfo;
  run: (fn: () => Promise<void>, label?: string) => Promise<void>;
  reload: () => void;
  folder: () => void;
  settings: boolean;
  refresh: () => Promise<unknown>;
}) {
  const { message: toast, modal } = App.useApp();
  if (!c) return <section>正在读取本机配置…</section>;
  function maintain(backup: boolean) {
    return run(
      async () => {
        const result = await api<string>("maintenance", { backup });
        if (result)
          modal.success({
            title: backup ? "已备份到项目目录" : "缓存已清理",
            content: result,
          });
      },
      backup ? "正在备份数据库…" : "正在清理识别缓存…",
    );
  }
  function restore() {
    modal.confirm({
      title: "从备份恢复整个项目数据库？",
      content:
        "系统会先备份当前数据库，再用所选备份替换项目中的月份、复核记录和规则。恢复后请核对原件关联。",
      okText: "选择备份",
      cancelText: "取消",
      autoFocusButton: "cancel",
      onOk: () =>
        run(async () => {
          const result = await api<string>("restore_backup");
          if (result) {
            toast.success(result);
            reload();
          }
        }, "正在恢复项目备份…"),
    });
  }
  function migrate() {
    modal.confirm({
      title: "完整迁移项目",
      content:
        "选择新位置后，将完整复制数据库、原件与导出结果。原项目保留在当前位置。",
      okText: "选择新位置",
      onOk: () =>
        run(async () => {
          const dest = await api<string | null>("migrate_project");
          if (dest)
            modal.success({
              title: "已复制完整项目",
              content: (
                <div className="exportResult">
                  <p>{dest}</p>
                  <p>在「打开项目」中选择该目录即可使用副本。</p>
                </div>
              ),
            });
        }, "正在复制完整项目…"),
    });
  }
  function edit(kind: string, key: string, v: string | null) {
    let value = v;
    modal.confirm({
      title: v === null ? "移除此条规则？" : "修改规则",
      content: (
        <div>
          <p>{key}</p>
          {v !== null &&
            (kind === "accounts" ? (
              <input
                defaultValue={v}
                onChange={(e) => (value = e.target.value)}
              />
            ) : (
              <select
                defaultValue={v}
                onChange={(e) => (value = e.target.value)}
              >
                <option value="0">按零处理</option>
                <option value="blank">留空</option>
              </select>
            ))}
        </div>
      ),
      onOk: async () => {
        try {
          await api("change_rule", { kind, key, value });
          await refresh();
        } catch (e) {
          toast.error(message(e));
        }
      },
    });
  }
  return settings ? (
    <section>
      <h1>系统设置</h1>
      <p>项目数据和原件仅保存在本机。请妥善保管项目及备份。</p>
      <div className="panel padded projectSettings">
        <h2>{project.name}</h2>
        <p>{project.root}</p>
        <div className="actions">
          <Button onClick={folder} icon={<FolderOpen size={16} />}>
            打开项目目录
          </Button>
          <Button onClick={migrate} icon={<Copy size={16} />}>
            完整迁移项目
          </Button>
        </div>
      </div>
      <div className="panel padded projectSettings">
        <h2>备份与恢复</h2>
        <p>
          数据库备份自动保存到项目内，包含各月复核记录和规则。需要同时保留原件和导出文件时，请使用完整迁移。
        </p>
        <div className="actions">
          <Button
            onClick={() => maintain(true)}
            icon={<DatabaseBackup size={16} />}
          >
            备份数据库
          </Button>
          <Button onClick={restore} icon={<ArchiveRestore size={16} />}>
            从备份恢复
          </Button>
        </div>
      </div>
      <div className="panel padded projectSettings">
        <div className="actions">
          <h2>离线组件</h2>
          <div className="grow" />
          <Button onClick={() => maintain(false)}>清理识别缓存</Button>
        </div>
        <p>
          银企对账助手 0.10.0　 ·　 PDF {c.pdf ? "已就绪" : "未安装"}　 ·　 OCR{" "}
          {c.ocr ? "已就绪" : "未安装"}
        </p>
        <small>数据库　{c.db}</small>
      </div>
    </section>
  ) : (
    <section>
      <h1>账户档案与规则</h1>
      <p>
        只复用已确认的账号和横杠含义。规则修改用于后续识别，不改变历史金额。
      </p>
      {Object.entries(c.rules).map(([kind, map]) => (
        <div className="panel" key={kind}>
          <div className="bar">
            <h2>{kind === "accounts" ? "本地收付款账号" : "调节表横杠规则"}</h2>
          </div>
          {Object.keys(map).length ? (
            <table>
              <tbody>
                {Object.entries(map as Record<string, string>).map(([k, v]) => (
                  <tr key={k}>
                    <td>{k}</td>
                    <td>{v === "blank" ? "留空" : v}</td>
                    <td>
                      <Button
                        title="修改"
                        type="text"
                        onClick={() => edit(kind, k, v)}
                        icon={<PencilLine size={16} />}
                      />
                      <Button
                        title="移除"
                        type="text"
                        onClick={() => edit(kind, k, null)}
                        icon={<Trash2 size={16} />}
                      />
                    </td>
                  </tr>
                ))}
              </tbody>
            </table>
          ) : (
            <p className="muted">在复核时勾选记忆规则，确认后会显示在这里。</p>
          )}
        </div>
      ))}
    </section>
  );
}
