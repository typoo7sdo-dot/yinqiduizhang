# 对账单助手轻量版 0.5.1

[发布页](https://github.com/typoo7sdo-dot/yinqiduizhang/releases/tag/lite-v0.5.1) · [Windows x64 离线安装包](https://github.com/typoo7sdo-dot/yinqiduizhang/releases/download/lite-v0.5.1/BankDesk-Lite-0.5.1-windows-x64-setup.exe) · [免安装 ZIP](https://github.com/typoo7sdo-dot/yinqiduizhang/releases/download/lite-v0.5.1/BankDesk-Lite-0.5.1-windows-x64-portable.zip) · [轻量版使用说明](../轻量版使用说明.md)

## 整体技术报告

[阅读 PDF](对账单助手轻量版0.5.1_整体技术报告.pdf) · [Word](https://github.com/typoo7sdo-dot/yinqiduizhang/releases/download/lite-v0.5.1/BankDesk-Lite-0.5.1-report.zh-CN.docx) · [离线网页](https://github.com/typoo7sdo-dot/yinqiduizhang/releases/download/lite-v0.5.1/BankDesk-Lite-0.5.1-report.zh-CN.html) · [整体技术报告与架构图合集](https://github.com/typoo7sdo-dot/yinqiduizhang/releases/download/lite-v0.5.1/BankDesk-Lite-0.5.1-report-and-diagrams.zh-CN.zip)

报告共 51 页，16 章，覆盖应用架构、文件和项目生命周期、SQLite 数据模型、16 个桌面命令、导入控制、多语种识别、台账、复核、导出、恢复、部署及测试。下载 HTML 后可在本机离线搜索小节，查看 261 处源码或文档依据，并操作第 2.2 节的三户收件示例。

报告第 1.3 节记录编写时的 Git 状态。复现本次发布请检出 [lite-v0.5.1](https://github.com/typoo7sdo-dot/yinqiduizhang/tree/lite-v0.5.1)，其中已包含报告编写时尚未提交的源码。报告中的 c4ddd02 只代表当时的旧提交。

## 系统架构

![对账单助手轻量版系统架构](02_系统架构.png)

| 图示 | 矢量图 | 位图 |
|---|---|---|
| 月度业务流程 | [SVG](01_月度业务流程.svg) | [PNG](01_月度业务流程.png) |
| 系统架构 | [SVG](02_系统架构.svg) | [PNG](02_系统架构.png) |
| 导入时序 | [SVG](03_导入时序.svg) | [PNG](03_导入时序.png) |
| 项目数据关系 | [SVG](04_项目数据关系.svg) | [PNG](04_项目数据关系.png) |
| 部署与迁移 | [SVG](05_部署与迁移.svg) | [PNG](05_部署与迁移.png) |

## 开发与验收

- [桌面端、存储与构建](../轻量版技术文档.md)
- [银行识别、多语言 OCR 和自动记忆实现](../轻量版识别技术文档.md)
- [识别架构图](../轻量版识别架构图.svg)
- [0.5.1 发布回归记录](../轻量版0.5.1识别回归报告.md)
- [轻量版维护指南](../../lite/AGENTS.md)
