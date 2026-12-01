# SFTP 4.0 核心候选验收

2026-12-01：[PR #28](https://github.com/BgaSol/soDeck/pull/28) 完成 russh-sftp 4.0.0 适配和目录/文件资源整改。本文保留当时未升版、未发行的 2.12.1 测试候选，不覆盖已有 2.12.1 Release；后续正式交付与本次新包验收见[核心 2.12.2](v2.12.2.md)。行为和职责见[文件功能](../features/files.md)与[架构](../architecture.md)。

## 来源

- 核心包源码：[7e275247af6f6aea0215ef8e5310836426ed6f1a](https://github.com/BgaSol/soDeck/commit/7e275247af6f6aea0215ef8e5310836426ed6f1a)。后续收束提交仅整理本文、证据、导航与已完成计划，不改变包内源码。
- 原始打包与实际包验证：[Package SoDeck #46566202892](https://github.com/BgaSol/soDeck/actions/runs/46566202892)，publish=false，五目标原生构建、签名、独立 verify、metadata 均成功。核心候选沿用配置版本 2.12.1，仅用于测试，没有创建 Release。
- 对应源码检查：[Check #46566208371](https://github.com/BgaSol/soDeck/actions/runs/46566208371)，全部选中任务成功；netem 明确 skipped。
- 实际包远程组合：[Verify native remote plugins #46568271683](https://github.com/BgaSol/soDeck/actions/runs/46568271683)，五平台和汇总成功，使用上述固定原包。
- 配套正式插件：[终端 0.12.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.12.1)、[文件 0.14.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.14.1)、[网络隧道 0.8.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-network-proxy-v0.8.0)。终端/文件来源 a73a39d，网络来源 ec1b565；完整提交与各平台文件摘要保存在下述证据中。插件没有随本次核心重新发行。

[永久验证数据](sftp-4-validation.json)保存五份核心包报告、安装包文件名/大小/SHA-256，以及实际远程组合的平台结果、组件版本/来源/摘要和原生运行事实，不以短期 CI Artifact 为唯一证据。测试包 Artifact 仍遵守既有 30 天保留规则，过期后不能仅凭此报告恢复包字节。

## 五平台结果

| 平台 | 原生源码 Check | 核心包构建/实际启动退出 | 固定包远程组合 |
| --- | --- | --- | --- |
| Windows x86_64 | 通过 | 通过，NSIS 当前用户/所有用户安装 | 通过 |
| Windows ARM64 | 通过 | 通过，原生 ARM64 NSIS 两种安装范围 | 通过 |
| Linux x86_64 | 通过 | 通过，DEB 解包与 AppImage | 通过 |
| Linux ARM64 | 通过 | 通过，原生 ARM64 DEB 与 AppImage | 通过 |
| macOS ARM64 | 通过 | 通过，DMG/updater app、bundle 与登录项专项 | 通过 |

源码检查包含核心/共享客户端/六插件原生测试、类型/格式、工程脚本、UI、Windows SSH、Linux 两架构网络以及文件、终端、状态、Docker、MCP 和组件通信业务。实际包单独验证架构、资源/签名、启动、资料重开与退出；远程组合验证真实 SSH/PTY、SFTP 读写下载、网络、工作台移窗/重开和退出。三个层次分别记录，不互相替代。

本地 Windows x86_64 另通过 npm ci、类型/格式、正式前端构建、239 项工程脚本及完整核心测试（382 passed，19 个显式 ignored；需外部环境的相关用例由上述 CI 专项执行）。原 try_lock 清理策略在固定持有分页锁时稳定留下游标登记，回归失败；新实现在批次结束与 READDIR 在途/首屏迟到时退役登记，受控回归通过。

新回归同时覆盖不透明二进制句柄、小文件 EOF/失败关闭、保存 WRITE/FSETSTAT/CLOSE 失败、扩展属性多条分页、特殊文件类型、游标过期/批次隔离、取消后的双端关闭、断流/请求超时，以及既有提交成功/拒绝/丢回包边界。真实文件夹具增加批次遍历结束后另一个浏览通道继续分页的场景。

## 跳过与限制

- 未发布核心或插件 Release，核心候选包不代表已上线版本，也不执行已发布版本之间的 updater 升级专项。
- netem 未运行；本轮未开启原生文件剪贴板、默认应用交接和 Windows 编辑器调试端口专项。物理 IME、DPI、读屏、特殊文件系统和非 UTF-8 远端路径不由本轮常规包验收推定为通过。
- MCP 在源码业务和进程回归中验证；既有实际包组合入口覆盖终端、文件和网络，不据此宣称 MCP/Docker/系统状态完成此次实际包远程组合。
- 文件操作继续使用普通单写入者边界，不提供原子版本比较；未知提交不自动重放。其他长期故障/设备矩阵仍由[文件传输剩余验收](../plans/file-transfer-reliability.md)、[结果确认](../plans/operation-outcomes.md)及[原生设备专项](../plans/native-verification.md)维护。
