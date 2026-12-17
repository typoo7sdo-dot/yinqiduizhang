# 对账单助手 · 轻量版维护指南

适用于轻量版 0.3.1 的 React 界面、Rust 业务模块、Tauri 命令和构建脚本。程序在 Windows x64 本地离线处理银行对账单。所有命令从包含 `package.json` 的仓库根目录运行。

## 开发须知 ##

1.每次开发自动同步更新agent.md、技术文档、架构图等

## 从改动找到入口

前端文件位于 `lite/`，下表的 Rust 路径相对于 `src-tauri/src/`。

| 改动 | 先看这些文件 | 联动检查 |
|---|---|---|
| 项目首页与月份 | `main.tsx`、`project-home.tsx`、`project-bar.tsx` | 首页保留新建、打开和最近项目。先选月份再导入。 |
| 桌面命令 | `model.ts`、`use-desk.tsx`、`desktop/lite_app.rs` | 同步类型、请求参数、返回值、命令注册和 `scripts/lite-smoke.mjs` 的模拟响应。 |
| 项目和文件 | `lite/project.rs`、`lite/store.rs` | 检查目录锁、数据库标识、事务、档案指纹及扫描范围。 |
| 识别与匹配 | `lite/infer.rs`、`lite/infer/reading.rs`、`lite/infer/identity.rs` | 先检查 `--worker` 返回的页文本，再区分提取错误与账号归属错误。 |
| 复核与记忆 | `ledger.tsx`、`review.tsx`、`preview.tsx`、`accounts.tsx` | 以 `lite.rs` 的 `Book::apply` 和 `Book::view` 为准，检查新操作对已确认记录的影响。 |
| 账户与收件 | `account-editor.tsx`、`account-table.tsx`、`checklist.tsx` | 检查 `lite/identity_register.rs` 的归属与建档规则，`lite/collection.rs` 的清单继承、收件派生与销户历史保护。 |
| 台账导入 | `register-preview.tsx`、`lite/register_excel.rs`、`lite/collection.rs` | 预览不落库，提交只接受 Rust 缓存中的合法行号。失效令牌、跨月、原表或修订号变化都要拒绝。 |
| 导出 | `lite/store.rs`、`lite/output.rs` | 先验证导出范围和原件，再回读生成的工作簿检查列序、类型及精度。 |

## 必须守住的业务规则

- **项目隔离**　打开时核对 `.bankdesk/lite-project.json` 和 `.bankdesk/lite.db` 的项目标识。库缺失或校验失败时报告错误，避免创建空库覆盖现场。持久化字段变动要验证已有项目可重开。本机最近项目列表只保存路径。
- **并发与路径**　月度命令校验 `session`、`month`，编辑和导出还要检查 `rev`。切换项目或月份后作废旧文件令牌和导出路径。原件存项目相对路径和 BLAKE3 指纹。沿用 Rust 的路径校验、临时写入与校验发布流程。
- **原件与月份**　仅扫描当月 `01_银行对账单`。同内容按指纹去重，同名不同内容保留版本。移除、清空和转月后保留原件副本，用 `lite_skipped` 防止扫描误加。转月按整份原件处理，日期与目标月不同需重新确认，不能把日期改成月末来消除提示。
- **账户身份**　同项目跨月共享账号簿、格式记忆与设置。区分原件银行、账号簿中的银行标识与显示名。改显示名保留有效规则，改账号或币种撤销相关规则。仅凭相同版式不得确定账号。余额、日期和复核结论逐条核实。修改记忆时检查 `taught`，保留其他原件仍支持的规则。
- **导出条件**　开户行默认必填，项目可允许留空。冲突仍需复核。同一银行、账号和日期的多条记录需处理，空白银行不能用于区分同号记录。仅导出当月无冲突的 `auto` 和 `confirmed` 记录，界面筛选不改变导出范围。部分导出须确认。
- **台账与收件**　完整、唯一的银行、账号、币种可以建档。单位缺失可匹配和导出，禁止将文件夹名写成正式户名。手动选择账户与学习规则分别处理。已销户账户保留历史，新月份默认不选。优先继承最近更早月份的清单，显式空清单必须保留。收件按已归属、已核实原件且归月有效的账户去重，余额待复核与收件分别判定。
- **兼容性**　项目清单版本 2。读取版本 1 时先备份原数据库及说明文件，历史行建档需预览确认。空月份仅开放项目级操作。用临时项目验证旧项目升级、跨年、倒序建月、销户及恢复、缺件、同一账号多币种、撤件与转月。
- **Excel**　日常工作簿仅一张「银行对账单」工作表，严格按「开户行、账号、余额、日期」排列。明细另加开户单位、币种。账号按文本保留前导零，余额区分空值、零和负数，超过 Excel 精度时保留原值文本，日期写入日期单元格。两类对账单与月度收件清单输出到当月 `02_导出结果`，台账原表与导出归档到项目级 `账户台账`。重复导出保留历史版本。

## 开发与验证

使用 Rust stable MSVC、Visual Studio C++ 工具、Node.js 22、npm 和 WebView2。首次安装前端依赖执行 `npm ci`，桌面调试执行 `npm run dev:lite`。按改动选择检查。

```powershell
# 轻量版业务、项目存储与 Excel 回读
cargo fmt --manifest-path src-tauri/Cargo.toml --check
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features --features lite lite::

# 界面测试使用本机 Edge、模拟 IPC 和刚构建的页面
npm run build:lite
node scripts/lite-smoke.mjs

# 修改共享解析器、OCR、路径或写入逻辑时，同时回归完整版
cargo test --locked --manifest-path src-tauri/Cargo.toml --no-default-features
```

业务测试关闭了桌面特性，模拟 IPC 也无法验证实际 Rust 命令。涉及桌面交互时，用临时项目实测新建、切月、重复扫描、复核、关闭重开及导出。涉及匹配时覆盖同页多户、同号不同银行、缺失字段、先后两种月份导入顺序和项目隔离。修改 OCR 引擎时另跑 `cargo test --locked --release --manifest-path ocr-engine/Cargo.toml`。

修改手动关联时，核对「选台账账户」、建议账号和选中结果中的开户单位全称与币种。用同银行多账户、同号不同币种、长单位名称和资料待补的样本测试。切换候选后，确认单位与币种随账户更新，本条余额和日期保持原值。

默认使用虚构样本。仅在获准使用专用的 31 份对账单隔离副本时，将 `BANKDESK_LITE_SAMPLE` 指向该副本，运行以下单项测试。确认样本实际加载，报告汇总数量，不披露原文。

```powershell
cargo test --locked --release --manifest-path src-tauri/Cargo.toml --no-default-features --features lite lite::tests::local_statements_only -- --ignored --exact
```

真实原件、数据库、账号、导出、用户路径和含业务数据的日志或截图不得进入源码、测试夹具或发布包。数据库备份只含记录，完整备份需关闭程序后复制整个项目目录，包括隐藏的 `.bankdesk`。

## 发布检查

1. 保持 `lite` Cargo 特性和桌面命令独立。仅发布轻量版时，同步 `src-tauri/tauri.lite.conf.json`、界面显示版本及文档，保留完整版包版本和应用标识。
2. 在 Windows 串行打包。`npm run dist:lite` 生成免安装版，`npm run dist:lite -- --installer` 同时生成 NSIS 安装包。构建入口为 `scripts/build-lite.mjs`。
3. 检查 `.build/lite-portable/` 下的程序、同级 `resources`、许可证和使用说明。核对 `.build/lite-target/release/bundle/nsis/` 的安装包版本及离线 WebView2。试读文字 PDF、扫描 PDF 与 XLSX，分开记录实际启动、安装和未验证的项目。
