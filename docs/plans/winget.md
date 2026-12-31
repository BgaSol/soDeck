# SoDeck 接入 WinGet 社区源

状态：待上游收录及持续维护验收。2026-12-31 已将现有首次投稿 [#496036](https://github.com/microsoft/winget-pkgs/pull/496036)从 2.19.0 更新为最新正式核心 2.21.0，PR 创建时间与讨论保留，仅包含 2.21.0 一个版本。复用固定 2.20.1 → 2.21.0 的两个 Windows 原生架构验证，重新核对公开 EXE 大小/摘要并通过官方清单校验；上游对新提交重新验证。个人 CLA 已通过，自动投稿 Secret 已配置；尚未收录，不宣称默认源已可用。

## 目标与完成条件

让 Windows 用户从默认 `winget` 社区源发现、安装、升级和卸载 SoDeck，并在后续正式核心发版后持续提交新版清单。包 ID 建议为 `BgaSol.SoDeck`，最终以收录结果为准。

1. 无需添加自建源，`winget search/show/install` 能使用 SoDeck 的官方项目、版本和下载地址。
2. Windows x64、ARM64 使用原生程序，两种安装范围及默认安装命令行为明确；静默安装无向导阻塞、不自动启动应用，系统提权按实际安装器行为处理。
3. 手工与 WinGet 安装均可原位升级，保留服务器、凭据、受管密钥、设置、插件、快捷方式和登录启动；不新增第二份同范围安装。
4. WinGet 和应用内更新识别同一安装与实际版本，源暂时落后不会导致降级、重复更新或应用过期准备包。
5. 卸载清理程序和登记，默认保留用户资料；重装能继续使用；`winget upgrade --all` 按常规规则包含 SoDeck。
6. 首次 PR 合并、默认源实际可用、两个架构的源安装，以及下一次正常核心发版的自动维护均有实际证据，才能宣布本主题全部完成。

范围是核心 Windows 分发，插件仍独立管理，Linux/macOS 沿用现有入口。不建设自有源、镜像或通用发布框架；不新增生产依赖，不为收录重建或覆盖现有正式包。

## 已实现与验证归属

实现及维护规则已归入[分发文档](../distribution.md#winget-社区源接入)，实际工程入口见[开发指南](../development.md#winget-清单与隔离验证)。本计划仅保留未完成验收和必要上下文。

- [生成/投稿脚本](../../scripts/winget-release.mjs)及[独立工作流](../../.github/workflows/winget.yml)已实现并验证。生成固定清单、精确 Release 输入、两个架构/范围、报告绑定和去重投稿规则以正式分发说明为准。
- [隔离原生专项](https://github.com/BgaSol/soDeck/actions/runs/47089037730)通过两个架构的默认安装、两种范围、手工/WinGet 旧版升级、登录启动保留、程序资料重开、数据探针、重装和静默卸载。
- 原生包、源码、公开附件和 WinGet 的实际结果与限制已迁入[2.15.1 版本记录](../releases/v2.15.1.md)和[永久证据](../releases/v2.15.1-assets.json)，包括旧版静默卸载缺陷、SmartScreen 本地清单限制、测试脚本修正及首次源码失败后的原提交重跑。历史通过不替代后续版本验收。
- [实现 PR #35](https://github.com/BgaSol/soDeck/pull/35)已合入 main，提交为 [f23eaa1](https://github.com/BgaSol/soDeck/commit/f23eaa1d0778631bffdf354d868c7e73fa9e76cf)；最终提交的源码检查与两个 Windows 架构的 WinGet 专项均通过。Release 自动入口已在默认分支，待首次收录后开启投稿变量。

当前投稿来源为 `cdcd8fc2ca8be13cc4798bbc90f43bb16a6f0e45`，原始打包为 [52911956483](https://github.com/BgaSol/soDeck/actions/runs/52911956483)，Release 为 [2.21.0](https://github.com/BgaSol/soDeck/releases/tag/v2.21.0)。两个 Windows 原生架构的 [52914254998](https://github.com/BgaSol/soDeck/actions/runs/52914254998)专项固定公开 2.20.1 为升级基线。来源、摘要和报告见[2.21.0 版本记录](../releases/v2.21.0.md)及[永久 WinGet 证据](../releases/v2.21.0-winget.json)；2.15.1 和 2.19.0 的验收继续保留在各自历史版本记录，不以旧版上游通过结果代替新版验证。

首次上游投稿通过现有本地 GitHub 身份完成，凭据只在进程环境中使用，未复制成持久 Secret。维护者另行授权生成仅含 `public_repo` 的 PAT classic，已保存为 `WINGET_CREATE_GITHUB_TOKEN`，到期日为 2027-03-03；未保存令牌明文到仓库或聊天。`WINGET_SUBMIT` 仍未开启。本机真实安装和资料未用于安装/卸载测试；后续也只能使用隔离环境。

## 剩余步骤与验收

### 1. 补充兼容验收

两个原生环境的标准安装、两种范围、旧版升级、数据探针及静默卸载已通过；其完整结果不重复列入剩余清单。以下专项仍需实际环境补测；有产品缺陷先复现和回归，需改包则升新版本，不能覆盖现有附件。

| 尚需实际验证的场景 | 断言或证据 |
| --- | --- |
| 标准用户提权 | 记录 UAC/权限拒绝，不能从管理员 CI 推定标准用户免提权 |
| 默认源关联 | 入源后以精确包 ID 识别已安装版本和两种范围 |
| 完整业务资料 | 合成服务器、凭据、受管密钥、语言与插件数据，普通数据探针不能冒充全部业务迁移 |
| 自定义旧路径、双范围 | 含空格/中文路径升级不另建默认目录；已有双范围不自动合并，范围切换仍走卸载重装 |
| 运行依赖与故障 | WebView2 引导/已存在/下载失败、权限拒绝、文件占用和运行中进程处理；无悬挂、假成功或错误降级 |
| 双更新入口 | WinGet 安装后应用内真实升级；应用内领先源时正确显示版本；准备过旧更新后被 WinGet 升级，旧准备包失效 |

现有清单 `/S`、范围参数和升级 `/UPDATE` 已通过两个原生环境的标准专项。运行中升级不能被描述为无中断，标准使用说明要求先退出应用。共存优先复用已有缓存版本检查，不提前建设更新调度器；发现可复现的资料损坏或降级缺陷必须修复。Windows x64/ARM64 的既有官方 updater 旧版升级夹具也已通过，收据和实际覆盖范围已迁入版本记录；该夹具不是 WinGet 来源完整交叉更新的替代证据。

### 2. 首次上游收录

首次投稿和上游 fork 已完成。维护者确认个人项目及协议后，已按其授权提交[个人 CLA 确认](https://github.com/microsoft/winget-pkgs/pull/496036#issuecomment-7376396904)，微软 `license/cla` 检查通过。2.15.1 和 2.19.0 的全部上游验证均已通过，原 PR 尚未获得人工批准；2026-12-31 更新为 2.21.0 后需等待新提交的上游检查与人工审核。版本刷新规则见[分发文档](../distribution.md#winget-社区源接入)。

- 跟进既有 [#496036](https://github.com/microsoft/winget-pkgs/pull/496036) 的 schema、安装、安全扫描和维护者审核；不重复投稿。
- 有开放 PR 或投稿响应丢失时先查上游，不重复投稿。安全扫描误报按上游样本复核流程处理，不绕过扫描；投稿不承诺消除 SmartScreen 提示。
- PR 合并、索引可见和用户实际安装分别记录。上游审核和索引不预设完成日期，不影响原有 GitHub 与应用内更新入口。
- 默认源可见后，从 `--source winget` 实际查询、安装、卸载并核对精确包 ID；本地清单安装不能替代该证据。
- 验证源的版本发现与 `winget upgrade --all`。新版本还未入源时只能记录本地清单升级，不能改记为源升级成功。

### 3. 持续维护与文档收束

- 投稿凭据 `WINGET_CREATE_GITHUB_TOKEN` 已配置，工作流已合入 main；首次收录后开启 `WINGET_SUBMIT=true`，并在 2027-03-03 前轮换令牌。仅最终提交步骤使用 Secret，不为 fork PR 放开权限。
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
