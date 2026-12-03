# SoDeck 接入 WinGet 社区源

状态：实施中。2026-12-03 已实现生成、隔离验证和投稿入口，本地验证通过；2.15.0 原生清单安装通过后复现静默卸载缺陷，候选调整为修复该缺陷的核心 2.15.1（待打包与发行），升级基线后续固定为 2.15.0。尚未完成新候选的两个 Windows 架构完整验收、上游收录及持续维护验收。

## 目标与完成条件

让 Windows 用户从默认 `winget` 社区源发现、安装、升级和卸载 SoDeck，并在后续正式核心发版后持续提交新版清单。包 ID 建议为 `BgaSol.SoDeck`，最终以收录结果为准。

1. 无需添加自建源，`winget search/show/install` 能使用 SoDeck 的官方项目、版本和下载地址。
2. Windows x64、ARM64 使用原生程序，两种安装范围及默认安装命令行为明确；静默安装无向导阻塞、不自动启动应用，系统提权按实际安装器行为处理。
3. 手工与 WinGet 安装均可原位升级，保留服务器、凭据、受管密钥、设置、插件、快捷方式和登录启动；不新增第二份同范围安装。
4. WinGet 和应用内更新识别同一安装与实际版本，源暂时落后不会导致降级、重复更新或应用过期准备包。
5. 卸载清理程序和登记，默认保留用户资料；重装能继续使用；`winget upgrade --all` 按常规规则包含 SoDeck。
6. 首次 PR 合并、默认源实际可用、两个架构的源安装，以及下一次正常核心发版的自动维护均有实际证据，才能宣布本主题全部完成。

范围是核心 Windows 分发，插件仍独立管理，Linux/macOS 沿用现有入口。不建设自有源、镜像或通用发布框架；不新增生产依赖，不为收录重建或覆盖现有正式包。

## 已实现与当前验证

实现及维护规则已归入[分发文档](../distribution.md#winget-社区源接入)，实际工程入口见[开发指南](../development.md#winget-清单与隔离验证)。本计划仅保留未完成验收和必要上下文。

- [生成/投稿脚本](../../scripts/winget-release.mjs)校验正式标签、标签源码版本、两个安装包来源/大小/摘要、原始五平台构建来源；直接生成四份清单，使用官方客户端验证。schema 为 1.28.0，实际安装发布者为 `bgasol`；四个安装项复用两份 EXE。
- [隔离安装专项](../../scripts/test-winget-package.mjs)拒绝在本机或存在既有 SoDeck/资料的环境运行；已接入默认安装、两种范围、手工/WinGet 旧安装升级、登录启动保留、程序启动/资料重开、重装和卸载断言。代码存在不代表实际专项已通过。
- [独立工作流](../../.github/workflows/winget.yml)准备候选及基线，分别在 `windows-2025`、`windows-11-arm` 验证，之后才允许投稿。PR 只验证，不取投稿 Secret；手动投稿需指定版本并开启 submit。首次收录及身份准备后才通过仓库变量 `WINGET_SUBMIT=true` 开启 Release 事件自动投稿。
- 工具和依赖的版本/摘要固定在[准备脚本](../../scripts/winget-tools.ps1)：WinGet 1.29.380、WingetCreate 1.28.1.0、后者所需 .NET Runtime 9.0.15。没有修改产品或安装器。
- 已实际下载两版两架构正式 EXE 并校验大小及 SHA-256，两套清单通过 `winget validate`。
- 本地完整 `npm run scripts:test`：296 项通过；新增清单、版本/来源检查、基线、报告绑定、拒绝本机安装和重复投稿的回归通过；actionlint、PowerShell 语法和文档检查通过。首次全量测试因当前进程 PATH 未包含已安装 Cargo 失败，补入既有工具路径后重跑全通过，未改测试规避失败。
- [实现 PR #35](https://github.com/BgaSol/soDeck/pull/35)保留实现和 CI 结果。常规 Check 已通过；首次及后续两架构本地清单测试停在 ShellExecute。[现场采样运行](https://github.com/BgaSol/soDeck/actions/runs/47078902397)确认 SmartScreen 等待系统确认，x64 同包直接 NSIS 静默安装通过；该对照不算 WinGet 成功。系统窗口自动化未能可靠识别确认控件，已移除；隔离助手改为仅对精确版本/架构、正式包 SHA-256 匹配的缓存 EXE 执行 `Unblock-File` 并记录，仍需重跑安装器行为验收；默认源信誉路径尚未验证。
- [实际安装与卸载复现](https://github.com/BgaSol/soDeck/actions/runs/47084173488)中，WinGet 安装成功，版本/范围/原生架构和不自动启动均通过；静默卸载失败。详细日志确认 WinGet 以空参数启动 `uninstall.exe`，因为 NSIS 未登记 `QuietUninstallString`。已在安装 hook 增加范围专属命令，核心升级为 2.15.1，并在标准实际包测试断言登记和真实静默卸载；新包五平台验证仍待执行，见[版本记录](../releases/v2.15.1.md)。

候选来源为 `e84bf6803d59e0c846285670cf97575caf33e935`，原始打包为 [47000237340](https://github.com/BgaSol/soDeck/actions/runs/47000237340)，Release 为 [2.15.0](https://github.com/BgaSol/soDeck/releases/tag/v2.15.0)，已有正式发行证据见[版本记录](../releases/v2.15.0.md)。升级基线来源为 `b089fa2fd0ea6ddaa2b9ed392c7bb33185746e5c`，原始打包为 [46950598716](https://github.com/BgaSol/soDeck/actions/runs/46950598716)，其最终包复验来自后续复用运行，不能替代原始包来源；见[2.14.0 记录](../releases/v2.14.0.md)。

上游代码和 PR 搜索尚未发现 SoDeck。本机 WinGet 为 1.29.380，已安装且正在运行机器级 SoDeck 2.15.0，安装登记显示 `DisplayName: SoDeck`、`Publisher: bgasol`；本机真实安装和资料不得用于破坏性测试。GitHub 登录为 BgaSol，具有项目权限；尚未配置投稿 Secret 或自动投稿开关。

## 剩余步骤与验收

### 1. 两个架构的实际清单安装

在原生 Windows x64/ARM64 的干净 hosted runner 完整运行专项，有失败先复现原因、补回归或修正工具。不能用 x64 模拟运行替代 ARM64。如果发现必须修改产品或安装器，升新核心版本，按现有五平台正式流程构建、签名和验收后更换候选，不修改既有附件。

| 尚需实际验证的场景 | 断言或证据 |
| --- | --- |
| 默认与显式范围安装 | 不带 scope、user、machine 行为；原生架构、路径、HKCU/HKLM 登记、版本、发布者正确 |
| 无人值守与提权 | 默认和 silent 均不被向导阻塞、不自动启动；管理员和标准用户分别记录 UAC，不能从管理员 CI 推定标准用户免提权 |
| 手工/WinGet 旧安装升级 | 两份真实正式版本，原位替换，无重复同范围登记，资料与登录启动保留 |
| 安装登记与来源关联 | 安装后的名称/版本可识别；入源后能以精确包 ID 关联；两种范围有独立记录 |
| 状态与资料 | 使用合成服务器、凭据、受管密钥、语言与插件数据；程序启动、资料重开和退出通过。普通数据探针不能冒充全部业务资料迁移 |
| 自定义旧路径、双范围 | 含空格/中文路径升级不另建默认目录；已有双范围不自动合并，范围切换仍走卸载重装 |
| 卸载、重装 | 程序与对应登记清理，资料默认保留，重装可恢复 |
| 运行依赖与故障 | WebView2 引导/已存在/下载失败、权限拒绝、文件占用和运行中进程处理；无悬挂、假成功或错误降级 |
| 双更新入口 | WinGet 安装后应用内真实升级；应用内领先源时正确显示版本；准备过旧更新后被 WinGet 升级，旧准备包失效 |

现有清单使用 `/S`、范围参数和升级 `/UPDATE`。相关真实断言通过后才能将参数适配记为已验收。运行中升级不能被描述为无中断，标准使用说明要求先退出应用。共存优先复用已有缓存版本检查，不提前建设更新调度器；发现可复现的资料损坏或降级缺陷必须修复。

### 2. 首次上游收录

先完成可审查的清单和验证，再核对投稿身份/fork及必要 CLA。当前本地 GitHub 身份可能可用于首次投稿，但不把 OAuth 登录凭据自动复制为永久 Actions Secret。

- 用同一份通过验证的清单和原包向 `microsoft/winget-pkgs` 提交单版本 PR，处理 schema、安装、安全扫描及维护者审核。
- 有开放 PR 或投稿响应丢失时先查上游，不重复投稿。安全扫描误报按上游样本复核流程处理，不绕过扫描；投稿不承诺消除 SmartScreen 提示。
- PR 合并、索引可见和用户实际安装分别记录。上游审核和索引不预设完成日期，不影响原有 GitHub 与应用内更新入口。
- 默认源可见后，从 `--source winget` 实际查询、安装、卸载并核对精确包 ID；本地清单安装不能替代该证据。
- 验证源的版本发现与 `winget upgrade --all`。新版本还未入源时只能记录本地清单升级，不能改记为源升级成功。

### 3. 持续维护与文档收束

- 首次收录后配置支持的投稿凭据 `WINGET_CREATE_GITHUB_TOKEN` 及变量 `WINGET_SUBMIT=true`。仅最终提交步骤使用 Secret，不为 fork PR 放开权限。
- 验证明确标签的手动生成、投稿、重复运行和失败恢复；若未来用 `GITHUB_TOKEN` 脚本发布 Release，须显式 dispatch，不能假定会触发另一个工作流。
- 下一次正常核心发版验证 Release 事件、两个原生安装专项、自动更新 PR、上游合并及默认源升级；不为此建立伪版本或重复发布。同一版本的上游清单存在并不证明后续版本维护已通过。
- 部分完成时回写已验证行为，本计划保留其余范围。首次收录完成后可记录该阶段完成，整体持续维护仍待验收。

## 证据、回写与清理

对应[核心版本记录](../releases/)长期保留：核心版本、来源提交、原始 package run、Release、两个 EXE 的 URL/大小/SHA-256、清单/工具版本、原生专项运行和实际通过/跳过范围、上游 PR/合并提交、默认源确认。临时 CI Artifact 不是唯一证据，日志只使用合成资料。

维护操作的完整规则继续放在[分发文档](../distribution.md)，工程入口与检查放在[开发指南](../development.md)。实际入源后才向[在线更新](../features/updates.md)回写 WinGet 用户命令、双入口行为和范围/资料限制；[使用指南](../usage.md)和[项目首页](../../README.md)只添加已验证的稳定安装入口。导航继续使用[文档索引](../README.md)已有的 plans 目录入口，不逐条追加计划。

首次收录、持续维护和约定验收均完成后，迁出必要证据、修复引用并删除本计划及无用生成附件；历史通过 Git 查询。

## 官方参考

- [清单编写](https://github.com/microsoft/winget-pkgs/blob/master/doc/Authoring.md)、[社区政策](https://github.com/microsoft/winget-pkgs/blob/master/doc/Policies.md)、[上游验证](https://github.com/microsoft/winget-pkgs/blob/master/doc/Validation.md)
- [WingetCreate 投稿](https://github.com/microsoft/winget-create/blob/main/doc/submit.md)、[凭据要求](https://github.com/microsoft/winget-create/blob/main/doc/token.md)
- [锁定 CLI 对应的 NSIS 模板](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.12.6/crates/tauri-bundler/src/bundle/windows/nsis/installer.nsi)

返回[文档索引](../README.md)。
