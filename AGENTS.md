# 银企对账助手维护指南

本指南适用于本仓库。程序在 Windows x64 本机离线运行。开发命令从含 `package.json` 的仓库根目录执行。用户创建的对账项目和发布目录可能与仓库相邻，注意区分操作范围。

先按任务查阅 [技术文档](docs/技术文档.md)、[系统架构图](docs/系统架构图.svg) 或 [项目管理使用说明](docs/项目管理使用说明.md)。开发与打包环境见 [README](README.md)。

## 按改动定位代码

下表中的 Rust 路径相对于 `src-tauri/src/`。同名子目录通常包含细分实现与测试。

| 改动 | 入口及联动位置 |
|---|---|
| 窗口、页面与命令 | React 入口 `src/main.tsx`。任务切换和识别在 `src/use-task.ts`。IPC 封装与类型在 `src/data.ts`、`src/workspace.ts`。Rust 命令在 `desktop.rs` 的 `generate_handler!` 注册。 |
| 项目、原件与版本 | `project.rs`、`projects.rs` 管目录、锁和会话，`intake.rs` 管扫描与导入，`changes/`、`withdraw.rs` 管原件变更与撤回。 |
| 新增银行版式 | `main.rs` 处理同一可执行文件的 `--worker` 模式，`engine.rs` 生成页文本及记录。先区分 `pdf/`、独立的 `ocr-engine/` 提取问题与 `bank/`、`forms/` 解析问题。 |
| 对账、复核与记忆 | `model.rs` 定义记录及状态，`matching/` 核对来源与余额。长短号看 `pairing.rs`，手工匹配看 `manual.rs`，跨月身份看 `memory/`，多户合计看 `combined/`。 |
| 月结、跟踪与导出 | `workspace.rs` 生成月度快照。对照 `scope/`、`monthly.rs`、`tracking.rs` 检查范围、月结和未达。两类工作簿由 `export.rs`、`report.rs` 生成，`workspace/output.rs` 负责写入。 |

## 对账单助手轻量版

修改轻量版前阅读 [轻量版维护指南](lite/AGENTS.md)。该指南也适用于 `src-tauri/src/lite.rs`、`src-tauri/src/lite/`、`src-tauri/src/desktop/lite_app.rs` 及轻量版脚本。可对照 [技术文档](docs/轻量版技术文档.md) 和 [技术架构图](docs/轻量版技术架构图.svg) 查找调用链。下文的对账任务、双表提取与版本同步约定适用于完整版。

轻量版 0.5.0 多语言识别修改也应遵循上述维护指南，涉及 `ocr-engine/src/profiles.rs`、`resources/ocr/multilingual` 及共用的 PDF 和读取模块时，先查阅[识别实现详解](docs/轻量版识别技术文档.md)第 10 节，保持本地 CPU 离线处理并执行两区样本回归。

轻量版 0.5.1 导入控制参阅[实现详解](docs/轻量版识别技术文档.md)第 11 节和 `lite/AGENTS.md`。保持独立取消锁与写入前检查，禁止跨文件、跨月或跨会话跳过。

轻量版使用独立项目清单与数据库。账号和规则由项目内各月共享，原件与复核记录按月隔离。导出单表「开户行、账号、余额、日期」四列。修改共用模块时同时验证完整版。

## 修改时要守住的边界

- **项目隔离**　使用现有 `api` 传递项目会话，用 `revision(task)` 传递任务 `id`、`updated`。Rust 重新检查会话、任务版本及必要的原件指纹。月度操作可沿 `desktop/incoming.rs::monthly_action` → `monthly::apply` 查看校验与事务。界面筛选与显示的合计不参与正式结论。
- **原件与恢复**　数据库保存项目相对路径及 BLAKE3 指纹。`Record.source` 是 `Task.docs` 的索引，撤件时保持其他文件索引稳定。重新关联只接受同一内容。替换时验证新版，备份并归档，撤回依赖旧件的关联和依据，保留其他文件的复核结果。仅扫描当月 01、02 目录，03 台账单独导入。
- **金额与身份**　账号按文本保留前导零。金额沿用 `matching/balances.rs` 的 `Decimal` 及精确运算，区分空白、横杠和零。企业日记账先与银行原件比较，有差异再按调节项目复算。不能以表列银行余额补造对账单，或从差额反推项目。证据不足时保留待复核和原因。
- **跨期与多户**　同一项目的有效账户身份可供其他月份双向参考，余额、截止日、复核结论和合并关系按月核实。清单继承取更早的最近核定月份，期初衔接与未达结转只看上月。区分同页多户逐户提取与多户共用一张调节表。备注和次月期初只产生候选，须核实后才能采用。合并和撤销应可追溯，换件应解除相关合并。
- **持久化兼容**　SQLite 中的任务使用 JSON 快照。新增字段须能读取旧数据，检查默认值和空值序列化对 `monthly::seal` 的影响。沿用 `Store::save` 的关联、冲突、月结校验。旧记录补全可参考 `combined/upgrade.rs` 的备份、指纹、草稿及已复核保护。改动页文本格式时检查 `storage/pages.rs` 的兼容版本，缓存不得带入其他月份的业务结论。
- **导出**　提取文件保留两张工作表，每表严格为账号、币种、日期、期末余额四列。银行记录逐户保留，调节表按四类余额分段。合并明细与结论进入独立对账报告。重复导出保留版本。

## 本地开发与验证

开发环境使用 Windows、MSVC C++ 工具、Rust stable MSVC、Node.js 22、npm 和 WebView2。首次安装前端依赖运行 `npm ci`。桌面联调用 `npm run tauri -- dev`，会自动启动 1420 端口的 Vite。

按改动选用下列检查。

```powershell
# 业务逻辑与存储。可在测试命令末尾加 combined:: 等过滤单个模块
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features

# 桌面命令、界面或 IPC 类型。界面冒烟测试读取刚生成的 dist
npm run build
cargo check --locked --manifest-path src-tauri/Cargo.toml --features custom-protocol
node scripts/ui-smoke.mjs

# OCR 模型、字典或识别引擎
cargo test --locked --release --manifest-path ocr-engine/Cargo.toml
```

- 业务测试关闭了桌面特性。界面测试使用本机 Edge 和模拟 IPC，可加 `--screenshots` 将演示截图保存到 `.build/`。涉及真实命令、文件或窗口的改动，另用临时项目核验端到端行为。
- 解析器回归用虚构的页文本、账号和金额，覆盖正常、歧义、缺失和重复。变更跨月或合并时，检查两种导入顺序、撤销、换件和月结前后。改导出时读取生成的工作簿核对列数、单元格类型与金额。
- 默认测试无需客户资料。`#[ignore]` 的本地回归依赖特定样本，见 `regression.rs`、`memory/tests.rs`。使用获准的隔离副本，核实样本实际加载后再报告结果。不要将真实单据、数据库、导出、用户路径或含业务信息的日志和截图写入源码、测试夹具或公开包。数据库备份只含记录，完整迁移还需各月原件及隐藏的 `.bankdesk`。

## 发布时

1. 同步 `package.json`、`package-lock.json`、`src-tauri/Cargo.toml`、`src-tauri/Cargo.lock` 和 `src-tauri/tauri.conf.json` 的应用版本。检查 `src/management.tsx`、`src/overview.tsx` 的显示版本及 README、RELEASE、使用说明。OCR crate 独立版本管理。
2. 在 Windows 运行 `npm run dist:win`。默认输出在 `src-tauri/target/release/bundle/nsis/`。如设置了 `CARGO_TARGET_DIR`，从对应目录查找。串行打包，避免安装器处理同一可执行文件时相互干扰。
3. 免安装版保留主程序和同级 `resources/` 的 PDFium、OCR 资源及许可证。核对安装包的离线 WebView2，抽测文字 PDF、扫描 PDF 和 Excel。交付时分清已运行的验证、尚未验证的步骤与生成文件的位置。

## 轻量版 0.6.0

进入轻量版代码前请读 [专项维护指南](lite/AGENTS.md)。新流程按导入月份识别亚洲账单、保存原件证据和复算过程。完整说明见[整体技术报告](docs/lite-0.6.0/README.md)和[三大区回归报告](docs/轻量版0.6.0识别回归报告.md)。仅在测试副本上执行真实批次，客户原件、逐笔对照表和识别缓存不得加入仓库。完整版的版本号与导出协议保持独立。
