# 未发行源码：连接配置保存后重新连接

2026-12-14，源码已推送到 `codex/connection-config-apply`，未合并、未创建 PR 或 Release。工程版本没有变化，以下候选包仅用于验证，不能替代现有正式 2.17.0 或作为同版本更新发布。

修改活跃连接的地址、认证或实际中转后，保护草稿并保存，结束原资源，再按新配置重新连接。展示信息和仅凭据记住位置的修改不中断连接。旧终端/文件保留原目标的只读内容；失败或取消保留新配置，不回退或重放业务。完整行为及限制统一见[服务器与连接](../features/connections.md#修改资料后生效)、[生命周期](../features/lifecycle.md)、[终端](../features/terminal.md)、[文件编辑器](../features/file-editor.md)及 [API 2.4](../plugin-api.md#连接结束与页面保留)。没有新增生产依赖。

## 源码与验证

生产实现及原始包来源：[39e7d5c](https://github.com/BgaSol/soDeck/commit/39e7d5c65074ac4f7cfa4b3cf9dcdb69d4284ff1)。[8d181b9](https://github.com/BgaSol/soDeck/commit/8d181b904e383d78270b3cdfcfbb22cbd6680a05)仅更新协议兼容测试及验证说明，不改变生产实现或打包入口。

本机 Windows x86_64 通过类型、核心/六插件格式、310 项工程脚本、完整核心测试、六插件 Rust 检查与测试、协议 9 项和客户端 15 项测试、完整 UI、正式前端、真实 OpenSSH 文件及完整文件 UI、终端输入/启动、编辑器 UI 和 MSI/NSIS 构建。新增配置切换 12 项、目录 20 项回归覆盖保存失败不动旧连接、真实 A→B 副作用、兼容凭据、共享中转、多窗口、部分失败、旧输出重挂载、旧文件正文及导出、同路径新页、取消和关闭不复活。

[完整 Check](https://github.com/BgaSol/soDeck/actions/runs/49223960672)的浏览器、Windows 桌面/真实 SSH、Linux 两架构网络、文件/终端/状态/Docker/MCP/跨插件业务均通过。首轮 Unix 原生任务在共享协议测试失败：旧测试仍把新 API 2.4 当作超前版本。修正后以[原生源码 Check](https://github.com/BgaSol/soDeck/actions/runs/49224740668)复验五平台。该复验的 Linux x86_64 首次在未修改的 POSIX 解析器快速查询测试取得 Timeout；仅重跑该失败 job，保留原断言和失败证据，不改产品超时。

原生源码 Check 五平台最终全部通过；Linux x86_64 在相同提交上仅复跑[失败 job](https://github.com/BgaSol/soDeck/actions/runs/49224740668/job/151438132196)后成功，其首次超时仍保留在运行历史中。其他成功平台及业务没有重复运行。

## 核心与插件候选包

[核心原始打包](https://github.com/BgaSol/soDeck/actions/runs/49223969758)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、官方 updater 签名和实际包启动/退出全部通过；包含 Windows 两安装范围，Linux DEB/AppImage 与 Fedora RPM 安装/重装/卸载，macOS DMG/updater tar 与登录项验证。原始五份报告及文件大小/SHA-256 已迁入[永久验包证据](unreleased-connection-config-evidence.json)，不依赖会过期的 Artifact 作为唯一证据。

六插件的同源五平台原生打包、独立包内程序和生命周期验收全部通过，各自版本与原始运行如下；具体变化和插件验收事实维护在自身 CHANGELOG，不要求与核心联动发行。

| 组件 | 工程版本 | 原始打包 | 独立记录 |
| --- | --- | --- | --- |
| 终端 | 0.13.0 | [49223978331](https://github.com/BgaSol/soDeck/actions/runs/49223978331) | [CHANGELOG](../../plugins/terminal/CHANGELOG.md) |
| 文件 | 0.15.1 | [49223985080](https://github.com/BgaSol/soDeck/actions/runs/49223985080) | [CHANGELOG](../../plugins/files/CHANGELOG.md) |
| 网络 | 0.10.0 | [49223992461](https://github.com/BgaSol/soDeck/actions/runs/49223992461) | [CHANGELOG](../../plugins/network-proxy/CHANGELOG.md) |
| 系统状态 | 0.8.0 | [49223998024](https://github.com/BgaSol/soDeck/actions/runs/49223998024) | [CHANGELOG](../../plugins/system-status/CHANGELOG.md) |
| Docker | 0.15.0 | [49224005203](https://github.com/BgaSol/soDeck/actions/runs/49224005203) | [CHANGELOG](../../plugins/docker/CHANGELOG.md) |
| MCP | 0.15.0 | [49224010673](https://github.com/BgaSol/soDeck/actions/runs/49224010673) | [CHANGELOG](../../plugins/mcp/CHANGELOG.md) |

所有运行均为 `publish=false`；没有创建版本标签、草稿或公开 Release，没有覆盖现有附件。

## 原生远程组合与限制

[原始组合](https://github.com/BgaSol/soDeck/actions/runs/49225253541)固定以上核心/终端/文件/网络候选包，五平台基础流程均通过：原生 WebView、Channel、PTY、SFTP、SOCKS、移窗、资料重开和退出。Linux 两架构及 macOS ARM64 job 成功。Windows 两架构随后额外开启的编辑器 UI 专项均在 WebView2 调试端口拒绝连接处失败，尚未进入编辑断言，不能据此认定编辑流程通过。

使用同一输入快照、关闭该专项，单独复验 [Windows x86_64](https://github.com/BgaSol/soDeck/actions/runs/49225853685)和 [Windows ARM64](https://github.com/BgaSol/soDeck/actions/runs/49225859344)基础组合均成功。没有替换原包或重跑已成功的 Linux/macOS 组合。尚未完成的 Windows 深度编辑器验收见[剩余计划](../plans/connection-config-apply.md)；源码浏览器、真实 SFTP 和原生基础流程不能替代该专项。

本轮不执行 netem、生产服务器/真实 VPN/休眠、所有外部 SSH 实现、正式版本升级、系统文件剪贴板/默认应用、实体 IME/DPI/读屏/Touch Bar 或真实注销登录验证。ignored、skipped 和调试端口阻塞不计为通过；普通包验收也不等于新功能在所有真实设备上的完整人工验收。
