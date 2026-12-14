# 连接配置切换：剩余验收

状态：源码已实现，尚未发行。工作分支 `codex/connection-config-apply`，实现基线 `cb9e12b4995e92f26b9f6c49d4e89f219956c8a7`。本次交付为提交并推送分支，不创建 PR，不发布 Release，不修改组件发行版本。

## 已落地与正式归属

用户修改 IP 后，原会话继续操作旧地址，是本轮整改的起点。原有 `target_facts_follow_authenticated_context_without_catalog_fallback` 集成测试在基线通过，确认了旧行为；整改保留真实身份断言，将无交互活跃参数写入改为拒绝，桌面显式执行保存并重连。

当前用户行为统一维护在[服务器与连接](../features/connections.md#修改资料后生效)，草稿与关闭保护见[生命周期](../features/lifecycle.md)，旧内容保留见[终端](../features/terminal.md)和[文件编辑器](../features/file-editor.md)。本计划不另行定义第二套产品规则。

实现复用现有目录原子写入、生命周期 Operation、真实 Context/Owner 和正常建连服务：先预览及保护，再保存，保存后停止旧业务，核对清理，再连接新目标。失败与取消保留新配置，不回退、不重放。核心和六个插件使用 [API 2.4](../plugin-api.md#连接结束与页面保留)；旧插件缺少连接切换声明时先关闭相关页面。架构边界见[连接与资源归属](../architecture.md#连接与资源归属)。没有新增生产依赖。

重要实现及回归入口：

- [配置影响与应用](../../src-tauri/src/connections/apply.rs)、[目录准备与提交](../../src-tauri/src/servers/change.rs)、[统一生命周期](../../src-tauri/src/lifecycle.rs)。
- [真实 SSH 配置切换回归](../../src-tauri/tests/fixtures/connection_configuration.rs)：A→B 真实副作用、保存失败、取消、凭据语义、共享中转、多窗口、部分失败、请求去重、未知输入及关闭不复活。
- [终端原输出](../../src-tauri/tests/fixtures/terminal_flow.rs)与[真实文件内容、同路径新页、原文导出](../../src-tauri/tests/fixtures/files_flow.rs)。
- [保存 UI 与丢失响应恢复](../../scripts/test-connection-configuration-ui.mjs)、[编辑器只读与取消交接](../../scripts/test-file-editor-ui.mjs)。

## 当前验证与剩余步骤

2026-12-14 本机 Windows x86_64 已通过类型与核心/六插件格式检查、310 项工程脚本、核心完整测试，以及六插件 Rust 检查与测试。新增配置切换 12 项集成测试通过；目录测试 20 项通过，包含 SOCKS5 改地址沿用兼容凭据、改账号不沿用的回归。

真实 OpenSSH 文件集成及完整文件 UI、终端输入/启动、编辑器 UI、连接/目录/工作区 UI 和本机 MSI/NSIS 构建已通过。最终完整 UI、正式前端及 MSI/NSIS 打包复验也已通过。初次完整 UI 在剪贴板测试遇到普通页面被不必要地读取工作区身份，已收紧为仅历史页处理并完整复验。终端 UI 新增历史重挂载与连续新建测试，修复原输出被拒绝读取，确认新终端不重放原命令；文件 UI 验证取消交接后历史仍只读。Windows 下并行重新链接正在运行的夹具会被系统拒绝；相关核心/夹具测试串行执行，编译中断不计为通过。

仍须完成：

1. 推送同一源码后运行现有 `Check` 的 `suite=all`，覆盖五平台源码及实际业务流程；失败按实际原因修复或明确保留环境限制。
2. 核心与六插件分别运行现有打包工作流，`publish=false`；保留五平台原生构建及实际包启动/退出结果。ARM64 使用原生 ARM64 runner，不以交叉编译替代。
3. 对明确来源的核心、终端、文件及网络候选包运行原生远程组合验收，核对 WebView、PTY、文件、网络及关闭链路。源包缺失或 runner 无容量时保留待验收，不能记为通过。

本次不执行生产服务器、真实 VPN/休眠、所有外部 SSH 实现、正式版本升级、netem 或实体 IME/DPI/读屏专项。历史内容仅本次运行有界保留；不新增永久会话档案或通用任务编排系统。

## 收束

源码已推送：[39e7d5c](https://github.com/BgaSol/soDeck/commit/39e7d5c65074ac4f7cfa4b3cf9dcdb69d4284ff1)。原始远端运行如下，尚在进行，不能作为已通过结果：

| 范围 | 原始运行 |
| --- | --- |
| 完整源码与业务 | [Check](https://github.com/BgaSol/soDeck/actions/runs/49223960672) |
| 核心五平台包 | [Package SoDeck](https://github.com/BgaSol/soDeck/actions/runs/49223969758) |
| 终端 | [Package plugin](https://github.com/BgaSol/soDeck/actions/runs/49223978331) |
| 文件 | [Package plugin](https://github.com/BgaSol/soDeck/actions/runs/49223985080) |
| 网络 | [Package plugin](https://github.com/BgaSol/soDeck/actions/runs/49223992461) |
| 系统状态 | [Package plugin](https://github.com/BgaSol/soDeck/actions/runs/49223998024) |
| Docker | [Package plugin](https://github.com/BgaSol/soDeck/actions/runs/49224005203) |
| MCP | [Package plugin](https://github.com/BgaSol/soDeck/actions/runs/49224010673) |

首轮远端 Linux 两架构在共享协议测试中失败：旧测试仍将 2.4 当作超前版本。运行时版本检查正确，测试改为接纳 2.4、拒绝 2.5，并补齐新旧核心兼容边界；另行复验，不将首轮失败记为通过。普通测试成为回归，不将日志复制到多份文档。源码验收与发行分开陈述；没有完成的原生/设备验收继续明确保留。

正式发行时由核心版本记录和各插件 CHANGELOG 接收对应组件的包来源提交、原始打包 run、Release 与实际验证/跳过范围。约定验收完成并安置有效信息后，修复正式文档引用并删除本计划，不另建完成计划归档。
