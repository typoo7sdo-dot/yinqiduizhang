# 对账单助手 · 轻量版维护指南

适用于轻量版 0.6.0 的 React 界面、Rust 业务模块、Tauri 命令和构建脚本。程序在 Windows x64 本地离线处理银行对账单。所有命令从包含 `package.json` 的仓库根目录运行。

## 开发须知 ##

1.每次开发自动同步更新agent.md、技术文档、架构图等

2.所有对话及子智能体均使用GPT-6.3 Astra Ultra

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

## 0.4.0 识别与回归

- 阅读 [识别技术文档](../docs/轻量版识别技术文档.md) 和 [识别架构图](../docs/轻量版识别架构图.svg)。多语解析在 infer/europe、infer/regional、infer/international 内维护。兼容原有非洲版式，不用文件名、客户名称或交易对手作为特殊匹配条件。
- 处理网页日结单时只使用纯文本，禁止执行 HTML、加载远程资源。保留原日期、账号前导零和负号。历史日结不重复导出，月末汇总需校验各来源指纹。新增测试覆盖缺页、逆序、转页结余、月末不足与零余额。
- 修改 learning.rs 时复测标题只读出新原件的值、同一版式多户不会串户、手工复核不被重算、别名冲突与遗忘规则。检查收件与导出的月末状态。
- 授权实测可通过 BANKDESK_TEST_INPUT 选择输入目录与 BANKDESK_TEST_PROFILE 指定 eu 或 af，单独执行 lite::field_test::local_batch。仅在临时隔离项目处理原件副本。使用同一测试二进制顺序运行两份样本，避免 Windows 在重链接时锁定运行中的测试程序。禁止把财务数据、缓存、哈希对照表、个人路径或真实样本写入仓库。
- 识别文档第 9 节附带 [A 组](../docs/轻量版识别示例/A_连续日结/43.htm) 和 [B 组](../docs/轻量版识别示例/B_相差一分/43.htm) 虚构日结。两组分别使用空项目，按第 43、42 号顺序导入。维护时核对源码定位、字段及断言，并同步离线 HTML 中的代码摘录。

## 0.5.0 多语言引擎与桌面端

- 先读[识别实现详解](../docs/轻量版识别技术文档.md)第 10 节、[识别架构图](../docs/轻量版识别架构图.svg)、[系统技术文档](../docs/轻量版技术文档.md)、[系统架构图](../docs/轻量版技术架构图.svg)和[回归报告](../docs/轻量版0.6.0识别回归报告.md)。与操作说明、源码链接、离线交付同步维护。
- 文字类型与语种分开。`lite/model.ts`、`lite/use-desk.tsx`、`src-tauri/src/desktop/lite_app.rs`、`src-tauri/src/lite/scripts.rs` 维护 `ocrProfile` 白名单。主进程经 `Doc.ocr_profile` 请求，`Pages.ocr_profiles` 记录实际页模型，`Row.language` 和 `Row.ocr_profile` 必须兼容旧 JSON。不要从文件名编造语言或模型。
- `ocr-engine/src/profiles.rs` 负责本地 ONNX。保留旧版基础模型和快速返回路径。自动模式先读基础结果，再以最多 8 框探测、整页复验，歧义回退。拉丁字符自动选模还要有葡、波或越语特征，德语 Saldo / Valuta 等共享词即使反复出现也不足以切换。手动指定失败不得覆盖已有结果。扫描页的复核依据为 `scanned`，不能仅靠有无模型标识判定。
- `src-tauri/src/lite/infer/polyglot.rs` 及同名子目录负责 14 种语言提示和新增六语摘要。修改 `lexicon.rs` 要提供误命中反例。`scalar.rs` 中账号保持文本，日期不猜测账期，先明确币种精度再解析金额。复算使用十进制检查溢出。可用余额、交易对手及跨户总计不得代替账户期末证据。不得覆盖旧的区域和欧洲专用路径。
- PDF 跨页表格必须包含表头证据页，Excel 按工作表隔离。账号、日期、余额与收支属于具体行。新摘要使用 `lite3` 版式键，不能借用之前月份的余额。任何影响账号归属的新规则均需验证同号不同银行、扫描件、空值和矛盾。
- 目标配置为 Windows x64、第 12 代 i5 和 16 GB。一次派发一份文件，逐页渲染，CPU 推理，算子内 2 线程、算子间 1 线程，禁止默认对整批文件并行跑全套模型。模型改动要同步 `resources/ocr/multilingual/models.json`、许可、构建校验与打包清单。离线运行时禁止获取网络模型。
- `src-tauri/src/lite/multilingual_tests.rs` 覆盖六语工作簿、导出回读、跨文字同号、OCR 拦截和数字型账号。可选变量 `BANKDESK_LITE_DEMO_OUTPUT` 仅用于生成虚构示例，需指定不存在的文件路径，测试后清除该变量。不得用客户项目做测试。
- 每次发布分别跑轻量版、完整版、OCR、前端构建及冒烟，按上节运行两区临时项目回归。按来源、页码及六字段比对，报告区分读入、自动、复核、历史、冲突和失败。只给出不含客户标识的汇总。硬件测试分别记录 CPU、可用逻辑处理器、RAM、内存统计口径和输入规模。

### 重建离线技术资料

从仓库根运行 `python -B scripts/render-lite-docs.py`，默认输出至 `.build/lite-manuals`。可用 `--dest` 指定本版交付目录。若需要交互式样例链接，先按上节生成 `技术资料/六语种账单示例.xlsx`。脚本仅使用 Python 3.10 及以上版本的标准库，客户端不依赖 Python。只从仓库 Markdown、两张架构图、虚构示例和源码引用生成离线文档。更新引用时检查行号是否仍定位到目标函数，检查目录导航、窄屏表格、弹窗和 Esc 关闭。发布目录的 AGENTS.md 仅调整了相对链接。

## 0.5.1 导入、进度与取消

- 查阅[识别实现详解](../docs/轻量版识别技术文档.md)第 11 节。`lite/file-read.ts` 每份文件创建一个 `onProgress` Channel。`lite/notices.tsx` 显示整批、当前文件用时和当前 PDF 剩余时间。reading 和 ocr 可对应同一页，不能重复计数。未完成首页时不提供数值预测。
- `src-tauri/src/desktop/lite_app.rs` 中的 `lite_read` 按原设计持有 Desk 锁。`lite_skip` 只操作独立的 `Imports`，校验 session、month、token。不得根据前端传入的 PID 或路径终止进程。`src-tauri/src/lite/import_progress.rs` 负责读管道、回收进程、仲裁取消和保存阶段。不要拿着控制锁做管道读写或等待退出。
- 导入使用 `--worker --progress`。每个事件一行，不含原文。仅最终结果不带换行。兼容不带进度的 `--worker`。不允许把截断的输出当作有效记录。取消和写入在同一把控制锁上仲裁，所有新增持久化路径都须通过 `before_write`。手动跳过不写 `lite_skipped`，原件可以重试。批次“停止后续导入”由队列控制。
- 验证实际子进程时，设置 `BANKDESK_LITE_EXE`、`BANKDESK_LITE_SCAN` 和 `BANKDESK_SKIP_AT`，运行 `lite::import_progress::tests::skip_live_worker_then_continue`。在隔离项目验证取消前后的原件、记录、修订号和下一份写入。前端冒烟覆盖慢页、旧消息、重复点击、停止、保存和切月。发版时核对 16 个命令、图、说明、版本及源码定位。

## 0.6.0 银行规则与原件证据

1. 先打开识别实现详解第 12 节与当前版回归报告。项目内 `Library::import_checked` 与 `reparse` 必须传相同的项目月给 `infer::extract_month`。月份仅用于限制跨期的候选范围，禁止将月份直接拼成原件日期。按工作表解析，禁止把其他页的不同账户或另一个文件的金额借来填空。
2. `infer/asia.rs` 依次询问 `thai`、`west`、`eastern`。要求标题、表头、字段位置等组合特征。未命中返回 `None` 继续原路线，已排除的非账单返回 `Some(Vec::new())` 防止回落。新规则最少提供一个正例与一个冲突或误命中反例。所有合成测试必须换用虚构户名、账号、日期和金额。
3. 在金额抉择位置填写 `Proof.balance_basis`、片段、候选及原因。可复算才给 `Proof::totals` 传真实值，支出以正数表示。缺失不是零，整数币种、借贷方向、冲突候选和负号须单独测试。流水、前后月份混排、OCR、缺号与跨期须保留复核。新增语种标签不等于增加 OCR 模型。
4. `proof::capture` 在解析阶段冻结证据，`proof::describe` 只从原始行取原值，按当前台账重新给关联说明。保持旧项目 serde 默认值。复核页 `lite/recognition-details.tsx` 默认收起，用纯文本渲染。不从已存金额、草稿或文件名反推识别期末。修改证据协议须同步 TypeScript 类型、模拟快照及缺证据测试。
5. 对已知受保护容器和 PDFium 密码或安全错误，整批继续，文件级结果标记「待解密重测」。不请求密码，不尝试解密，不把损坏、空白、非单据都当成加密。确保不建档、不生成金额、不留下占用指纹，用户提供可读副本后可重试。
6. `lite::acceptance::batch` 是显式启用的本机测试。输入为脱离正式项目的副本，输出目录须是仓库与输入树以外的全新私有目录。会写入敏感字段、逐页原文和指纹，禁止提交或放入安装包。清空 `BANKDESK_AUDIT_PAGES` 做独立提取，传入该变量时只允许用相同版本读取器生成且指纹匹配的受控页文本做规则复测。确认打包后运行真实 worker、跳过测试与界面回归。
7. 同步更新整体报告、系统图、识别图、离线说明、源码位置、匿名统计。仅允许发布人工构造的示例和匿名材料。本地程序、模型、依赖与客户文件继续分开管理。
