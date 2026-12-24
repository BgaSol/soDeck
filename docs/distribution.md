# SoDeck 安装、升级与插件分发

## 原则

核心独立安装和升级，业务插件全部外置。源码和发行包位于公开的 BgaSol/soDeck，使用 GitHub Actions 与普通 Releases。核心只依赖自身运行资源；插件分别版本化、构建和发行，不建立联动发布框架。

2.8.0 起核心实际包验收同时执行日志与消息工作台的基础原生 WebView 流程，报告带 `logsMessagesNative`；仍使用原有 package/verify 入口，不改变插件验收要求。具体测试范围见[开发指南](development.md)。

用户安装和首次使用见[使用指南](usage.md)，启停和移除见[插件管理](features/plugins.md)，更新操作及失败恢复见[在线更新](features/updates.md)。本文维护产物、发布流程和交付证据规则。

## 许可证文件

项目许可范围见[开源协议](../README.md#开源协议)。核心通过 Tauri `bundle.resources` 将仓库根目录的 `LICENSE`、`NOTICE` 原样放入应用资源目录；官方插件通过统一打包入口将同一份文件放入各自归档根目录。第三方依赖与字体继续携带各自许可证，不由项目协议替换。

## 核心

| 目标 | Rust target | 发行包与在线升级 |
| --- | --- | --- |
| Windows x86_64 | `x86_64-pc-windows-msvc` | NSIS EXE；应用内下载、安装并重启 |
| Windows ARM64 | `aarch64-pc-windows-msvc` | 原生 ARM64 NSIS EXE；同上 |
| Linux x86_64 | `x86_64-unknown-linux-gnu` | DEB/RPM 走系统包管理；AppImage 支持应用内升级 |
| Linux ARM64 | `aarch64-unknown-linux-gnu` | 原生 ARM64 DEB/RPM 与 AppImage；同上 |
| macOS ARM64 | `aarch64-apple-darwin` | DMG 首次安装；app.tar.gz 用于应用内更新 |

版本唯一来源为 [tauri.conf.json](../src-tauri/tauri.conf.json)。构建使用仓库工具链与锁文件，命令统一见[开发指南](development.md#打包)。Linux 运行基线为 Ubuntu 22.04/24.04 LTS。用户运行发行程序无需开发工具链。

核心 2.14.0 起提供 RPM，首次发行验收以 Fedora 44 x86_64/ARM64 为基线；发行状态见[版本记录](releases/v2.14.0.md)。安装使用 `sudo dnf install ./SoDeck-<版本>-1.<架构>.rpm`，其中架构为 `x86_64` 或 `aarch64`；安装新版同样使用 DNF，卸载使用 `sudo dnf remove so-deck`，用户资料保留在原用户数据目录。当前没有 DNF/APT 软件源，GitHub Release 发布新版不会自动成为系统更新。RHEL、Rocky、AlmaLinux、openSUSE 等未据此声明兼容。

RPM 复用 Tauri 的标准包布局和共享库依赖生成，DNF 按声明解析 GTK/WebKitGTK/托盘运行库。正式构建同时携带 RPM 的 Tauri 分离 `.sig`，它不是 RPM GPG 签名；现有核心在线更新清单仍只为两个 Linux 架构选择 AppImage。包名和期望格式按来源提交的配置确定，旧版本不要求不存在的 RPM，新版本缺失 RPM 或签名则不能发行。

系统托盘使用 Tauri 原生 AppIndicator 后端；Linux 构建安装 `libayatana-appindicator3-dev`，实际包运行验收安装 `libayatana-appindicator3-1`。DEB/RPM/AppImage 继续由标准 Tauri 打包器处理依赖，不通过开发机手工复制库。图标是否显示仍受桌面环境影响，窗口回退见[桌面行为](features/settings.md#托盘与后台运行)。

登录启动的安装位置和清理限制见[桌面设置](features/settings.md#登录后自动启动)。Windows 的标准 [NSIS hook](../src-tauri/installer-hooks.nsh)只清理当前用户中与本安装路径匹配的 `com.bgasol.sodeck` Run 值，`/UPDATE` 保留登记；不提升为全机自启。macOS/DEB/RPM 解包烟测不将临时运行目录登记为真实登录项，AppImage 登记必须使用外层文件。

macOS 实际包额外核对主 bundle 的名称、标识、可执行文件、图标字节与代码签名。干净 macOS CI 用户在自己的 Applications 目录安装同一包后，专项验证原生主应用登记、旧文件迁移、重复开关及关闭不结束当前进程；专项显式临时登记并在结束时取消，不放开普通开发/隔离设置接口。系统设置截图、系统登记记录与 API 收据分开保存；合成登录 Apple Event 专项已移除，真实注销登录仍需另记设备结果。

正式核心更新包使用 [tauri.release.conf.json](../src-tauri/tauri.release.conf.json) 和固定的 Tauri 官方 updater 签名。公钥提交到 Tauri 配置，私钥保存在维护者用户目录 .sodeck-signing/updater.key，并配置为 Actions 的 TAURI_SIGNING_PRIVATE_KEY Secret，绝不提交私钥；密码使用 TAURI_SIGNING_PRIVATE_KEY_PASSWORD，初始无密码密钥留空。必须备份原私钥，更换公钥会影响旧客户端升级。此签名与商业代码签名或插件授权无关，本地普通构建无需私钥。

核心更新清单可选 `apiVersion` 表达目标核心提供的插件 API，由协议版本唯一来源生成；旧清单缺省仍可更新，仅兼容提示未知，不替代实际加载检查。

发行清单始终保存原始 GitHub Release URL、版本、平台和哈希/签名；客户端备用传输地址不改变发行来源。核心下载、安装和已准备包的离线验签恢复继续使用官方 updater。插件使用归档 SHA-256 和基本清单检查，不增加插件签名信任链。

### Windows 安装范围与图标

安装范围选择随核心 1.9.1 交付；发行与实际包验收范围见[版本记录](releases/v1.9.1.md)。

Windows x86_64 与 ARM64 的 NSIS 安装器使用 `both`，首次安装可选择“仅当前用户”或“所有用户”。当前用户安装默认目录为 `%LOCALAPPDATA%\Programs\SoDeck`，安装登记写入 HKCU；所有用户安装默认目录为 `Program Files\SoDeck`，安装登记写入 HKLM，供所有用户启动。两种范围均由 Tauri 标准安装器处理；`both` 请求最高可用权限，打开安装器时仍可能出现管理员确认，即使随后选择仅当前用户。本设置不承诺免管理员确认的在线更新。应用自身仍以普通用户身份运行，服务器资料、凭据、设置和在线插件保存在各用户的应用数据目录，不改为全机共享。插件更新不写核心安装目录。

2.15.1 起（[发行验证](releases/v2.15.1.md)），安装 hook 在对应范围的卸载登记增加 `QuietUninstallString`，值为带 `/S` 及 `/CurrentUser` 或 `/AllUsers` 的本安装卸载程序。WinGet 等包管理器据此静默卸载；普通控制面板卸载仍使用原交互入口。旧版缺少该登记，不能假定 `winget uninstall --silent` 会自动补上 NSIS 参数。

重新安装默认复用所选范围已有的安装目录。切换当前用户与所有用户安装范围时，先退出 SoDeck，卸载旧安装，**不要勾选删除应用数据**，再运行安装包选择新范围。同一 Windows 用户重新启动后继续使用原资料和插件。选择另一范围不会自动清理旧范围的程序、快捷方式和安装登记；切换范围按上述手动重装步骤完成，不通过在线更新切换范围。

应用、快捷方式、安装程序和卸载程序共用 `src-tauri/icons/icon.ico`。安装向导的页眉与欢迎/完成页侧图复用现有 `icon.png` 的 SoDeck 标识，分别提交为 `installer-header.bmp`（150 × 57）与 `installer-sidebar.bmp`（164 × 314），均为 24 位 BMP。后续更换品牌时同步这些图片及已有各平台图标；正常构建直接使用仓库资产，无需额外图片工具。NSIS 配置位于 `src-tauri/tauri.conf.json`；官方 updater 的 `passive` 设置控制更新界面的交互方式，与安装范围不同。

### WinGet 社区源接入

当前已提供清单生成、隔离安装验证和投稿入口，相关代码与工作流已合入 main。首次投稿 [microsoft/winget-pkgs#496036](https://github.com/microsoft/winget-pkgs/pull/496036)已从 2.15.1 更新为正式核心 2.19.0，新版 x64/ARM64 本地清单安装、跨版本升级与静默卸载已通过，个人 CLA 已通过且投稿 Secret 已配置；包 ID 为 `BgaSol.SoDeck`，仍待新版上游验证与收录，自动投稿开关尚未开启。实际结果见[2.19.0 版本记录](releases/v2.19.0.md)，首次收录、默认源实际可用及后续维护的剩余验收见[接入计划](plans/winget.md)。收录前继续从 GitHub Releases 安装，不将本地清单测试视为默认源已可用。

[WinGet 工作流](../.github/workflows/winget.yml)独立于核心打包。它只读取公开的正式核心 Release，固定标签对应源码版本和原始五平台 package run，匿名下载两份 Windows EXE 并核对大小及 SHA-256；不重编译、替换附件或联动插件。复验可以在后续复用运行完成，原始包来源仍是实际执行五个平台 package 的运行；同源原始运行不唯一时要求指定 `package_run`，不自动选择最近一次。

[生成脚本](../scripts/winget-release.mjs)直接输出 version、installer、英文默认说明和中文说明四份 YAML，使用固定 schema 1.28.0 并通过官方 `winget validate` 校验。该应用只有这一套固定安装规则，直接生成清单避免交互式生成及工具更新时丢失范围参数。上游清单是各版本的维护位置，本仓库不重复保存逐版本 YAML；临时产物位于 `artifacts/winget/`。

安装器类型为 `nullsoft`，x64、ARM64 分别声明 user/machine 范围，同架构的两个安装项共用同一 EXE 及摘要。`Publisher` 采用实际安装登记的 `bgasol`，产品登记键为 `SoDeck`；静默安装使用 `/S`，范围分别使用 `/CurrentUser`、`/AllUsers`，升级另加 `/UPDATE` 保留原位更新及登录启动设置。清单声明安装器自行提权，不承诺 user 范围免 UAC。任何安装器/登记变化必须重新通过两个原生 Windows 环境的专项，不能仅修改清单掩盖不兼容。

工作流提供以下入口：

- 核心 `release: published` 生成和验证精确版本；草稿、预发行和插件不投稿。首次收录及投稿身份准备完成后，将仓库变量 `WINGET_SUBMIT` 设为 `true` 才开启该事件的自动提交。
- 手动 `workflow_dispatch` 必须填写准确 `tag`，`submit` 默认关闭；可填 `from_tag` 指定升级基线、`package_run` 指定原始构建来源。未填基线时，从正式核心版本中选取低于目标版本的最近一个，并将两版标签、源码和摘要固定到产物中。
- 相关 PR 只使用当前公开核心版本进行生成和原生验证，不获取投稿 Secret、不向上游写入。PR 中固定下来的标签用于本次测试，不作为后续恢复的隐式“最新版本”。

Windows x64/ARM64 原生 job 在无既有 SoDeck 安装或资料的 GitHub-hosted runner 验证默认安装、两种范围、手工/WinGet 旧安装升级、登录启动保留、程序启动/资料重开、静默重装和卸载。验证使用本地清单及合成资料，不修改维护者正在使用的安装。提交步骤核对两份报告与同一份清单、安装包和基线；尚未通过的标准用户/UAC、真实默认源发现及应用内升级组合仍在计划中，不能把这些专项记为通过。

本地清单测试中的 EXE 尚未经过社区源的信誉路径，实际出现 SmartScreen 确认。[隔离本地包助手](../scripts/winget-local-installer.ps1)仅在 hosted runner 中为当前清单版本、架构的 WinGet 缓存 EXE 校验正式包 SHA-256，再对这一文件执行 `Unblock-File` 并记录回执；不关闭 SmartScreen、不修改系统策略，也不处理其他程序。此专项验证安装器本身的无人值守行为，不代表无系统提示或默认源安装的信誉验收已通过。上游入源后仍需实际验证默认源路径。

工具版本和下载摘要固定在 [winget-tools.ps1](../scripts/winget-tools.ps1)：WinGet 1.29.380 及其原生 AppX 依赖、WingetCreate 1.28.1.0；独立投稿程序使用 .NET Runtime 9.0.15。工具只安装在隔离 runner，不进入核心包，也不新增应用生产依赖。本地生成/校验入口见[开发指南](development.md#winget-清单与隔离验证)。

投稿使用维护者支持的 GitHub 身份及自身 winget-pkgs fork。自动投稿将具有 `public_repo` 权限的受支持 PAT 保存为 Actions Secret `WINGET_CREATE_GITHUB_TOKEN`，只在最终提交步骤通过环境变量提供，维护者需在令牌到期前轮换；普通 `GITHUB_TOKEN` 不被假定可以跨仓库投稿。首次贡献可能需要 Microsoft CLA。凭据、CLA 或审核未完成均不影响原有核心 Release。

提交前重新检查原标签、Release 附件和原始构建来源。已收录的同版本仅在清单完全相同时复用；发现开放 PR 则停止并提供链接供核对，避免重复投稿。WingetCreate 的写入不自动重试；响应丢失时先查询上游。下载、摘要、schema 或安装验证失败均停止投稿，修复后按同一明确标签恢复，不覆盖已正式发布的 EXE。

首次收录尚未合并而已有较新的正式核心版本时，先核对已有投稿及新版对应的两架构报告；用新版四份清单替换原 PR 分支中的旧版清单，同步标题、说明和版本证据，保持一个 PR 仅包含一个包版本。保留原 PR 创建时间与讨论，不关闭重建或并列投稿；新提交需要上游重新验证，旧版检查通过不自动适用于新版，也不保证人工审核顺序。此操作复用新版公开安装包，不重建或覆盖 Release 附件。

PR 提交、上游合并和默认源索引可用分别记录。对应核心版本记录应保留两个包的来源、原始 package run、Release、大小/摘要、工具版本、两个原生结果、上游 PR 及实际默认源确认；临时 Artifact 不是唯一长期证据。使用仓库 `GITHUB_TOKEN` 发布 Release 通常不会再触发本工作流，脚本发布时须显式 dispatch，或在发布后手动补跑精确标签。

## 插件仓库与资源

每个 Rust 插件在 plugins/<名称>/ 包含 Cargo.toml（唯一版本来源）、Cargo.lock、release.json、CHANGELOG.md 和 src/，UI 插件同时携带已构建的 UI 资源。当前目录为 terminal、files、network-proxy、system-status、docker 和 mcp。新增语言时再扩展构建适配。

release.json 同时是官方发现元数据和独立发行配置，不另建集中名单。ID、名称、标签前缀必填，API 和二进制配置用于打包；description、icon、order 用于展示。默认图标为通用图标、顺序为 0 再按 ID 排序，ID 和标签前缀在官方配置中各自唯一。完整字段和校验见[发行脚本](../scripts/package-plugin.mjs)及[官方目录实现](../src-tauri/src/official_plugins.rs)。

新增官方插件先将目录和发行配置合入 main，再用 Package plugin 发布自己的正式 Release。目录刷新无需重新发行核心；有兼容 API 和本机原生包的正式 Release 才能安装。移除发行配置后，已有用户的插件记录和更新来源继续保留。

插件可在发行配置声明 `icons`，打包入口按映射携带自身资产并保留默认 `icon`。图标声明与资源约束统一见[插件 API](plugin-api.md#插件图标)；核心仅提供通用失败回退图标。

插件版本由 cargo metadata 按清单路径解析，支持合法 TOML 与 workspace 版本继承，不从文本猜测；选择、打包和汇总任务均安装固定 Rust 工具链。插件标签为 plugin-<名称>-v<版本>，必须匹配其唯一版本来源。

插件打包使用根目录锁定的 Vite/Floating UI 生成自带文本菜单；终端 xterm 使用自身 npm 锁文件，声明 build.fileEditor 的组件使用 packages/file-editor 的独立锁文件构建 Monaco 和标准编辑页。编辑 SDK 的设置模板在打包时展开为普通插件设置；build/fileEditor 模板标记不进入运行时清单。无 CDN 或用户运行时 npm 依赖。字体消费组件各自携带字体、来源校验元数据与许可证；普通构建只校验和复制资产，维护时才显式运行 prepare-font-assets.mjs，核心包不携带这些插件字体。

Windows 插件在自身工程目录运行 Cargo，以应用静态运行库配置；归档前检查原生架构及额外 Visual C++ 运行库依赖。用户不需另外安装 Visual C++ 运行库。宿主测试夹具不发行，已退役的 Hello/组件交互示例不重新加入官方目录。

## 发布操作

普通提交只运行按改动选择的检查。核心 Package SoDeck 与独立 Package plugin 支持手动打包；publish 默认关闭，开启后准备草稿，插件还需指定 plugin。无现成候选时也可使用匹配版本的 v* 或 plugin-*-v* 标签触发打包；已有相同源码候选时，优先复用，避免重复编译。

核心轻量 preflight 检查版本、发布说明、草稿状态和标签提交。package 只构建、签名和归档，随即上传含提交、版本、平台、大小与摘要的 Artifact；独立 verify 下载原包，验证实际程序。metadata 核对五平台成功报告与同源包字节、生成清单并准备草稿；同版本写入串行，已有同名附件须摘要一致，正式版本拒绝覆盖。分支且 publish 关闭时只输出 Artifact 与清单。

优先在 main 手动打包。成功的 main 运行保存各平台 core-release-v2 依赖缓存，适用分支或标签恢复同引用/默认分支缓存；该键不随版本、提交或 run ID 改名。缓存仍按工具链、系统和架构隔离，只缓存依赖，不缓存 workspace crate 或 incremental；恢复后照常安装锁定依赖、构建本次前端与核心。失效或容量清理导致未命中时按固定输入正常编译。日常检查缓存规则见[开发指南](development.md#版本与持续集成)。

macOS ARM64 实际包验收默认使用 `macos-15`。该托管池容量不足时，可复用原始 `core_run_id` 并将 `macos_verify_runner` 选择为标准原生 ARM64 `macos-26`，仍执行完整包验收并记录实际系统；不使用付费 large/xlarge runner，不改变 package 的编译环境、产物来源和 macOS 最低版本声明。

Linux CI 的既有软件源配置入口将 Azure/宿主镜像列表转为 Ubuntu 官方标准 HTTP 仓库，保留 APT 元数据与包签名校验；ARM ports 和独立供应商源沿用原配置。源不可达时依赖安装失败，不跳过原生验收或以旧包结果替代。

### 一次打包完成核心发布

| 当前情况 | Actions 操作 | 后续操作 |
| --- | --- | --- |
| 新版本尚未打包 | 在 main 运行 `Package SoDeck`，开启 publish，留空 `core_run_id` | 五平台构建、实际包验证后生成草稿；确认同一源码的相关检查，直接发布该草稿 |
| 已有候选包，需要准备草稿 | 运行同一工作流，开启 publish，填写**原始五平台打包运行**的 `core_run_id` | 所有 package 任务 skipped；下载、复验原包并准备草稿 |
| 只想验证已有包的汇总 | 填写原始 `core_run_id`，关闭 publish | package 全部 skipped，复验原包并生成更新清单，不创建 Release |
| 草稿已齐全 | 打开该草稿，核对版本、源码和五平台附件 | 直接正式发布；不再推相同版本标签启动另一轮构建 |

工作流标题区分 `Package core` 与 `Reuse core`。metadata 汇总链接到**包的原始 run 和提交**；复用操作本身的提交用于执行脚本，不能替代原包的源码检查结果。所选分支/标签的核心版本和发布说明必须与候选版本一致。`core_run_id` 不填写只有清单的复用运行，也不自动选最近一次候选；包内记录的提交、目标、版本、文件大小和 SHA-256 均须匹配。

独立核心基础验收使用 0.23.1 起的 `packageNative` 报告。更早候选包须使用其来源提交中的兼容工作流；新入口会明确失败，不把旧包缺少的新断言视为通过。已发布旧版本仍可作为远程组合或升级专项的输入。

首次开启 publish 时，脚本创建指向原包提交的普通版本标签和 Release 草稿；Actions token 创建的标签不会再触发一轮标签打包。已有正式版本拒绝覆盖；需要修正发行内容时升新版本重新打包。插件可以在首次独立构建时开启 publish，直接发布同一份草稿归档，核心复用入口不扩展为插件联动发布。

### 失败时只重试需要的部分

发布收尾失败且 Artifact 未过期时，在 Actions 重跑失败的 metadata job，复用同一 run 的已验证包；不重新运行已成功的平台。若发布脚本需要修复后再恢复，手动运行 `Package SoDeck`，填写原始 `core_run_id` 并开启 publish：前置任务确认该运行属于本仓库核心工作流、已结束且 Artifact 尚在，原生构建全部跳过，verify 复验原包，汇总按原始提交核对产物并恢复草稿。版本须与这些产物一致。某平台构建失败时只重跑失败目标；verify 失败时重跑失败的 verify 和后续汇总，不重编译。已有草稿的同名包必须与当前输入一致，不以覆盖旧附件解决提交或摘要冲突；过期/缺失产物需要重新构建固定版本与源码。

新上传的核心包、独立插件包和核心更新清单 Artifact 保留 30 天，用于验收和发布收尾重试；已有 Artifact 沿用创建时的期限。超过窗口需要重新构建固定源码并重新验证，不能用另一运行或另一版本的包代替。正式安装与更新下载仍使用 Release 附件，不依赖临时 Artifact 的保留期。插件沿用现有独立打包/发布入口，没有核心 `core_run_id` 恢复选项。

各目标使用原生 Runner 构建和上传，某目标失败不阻塞其他成功产物下载。五目标都通过独立包验收后才生成本次清单和草稿；局部通过不能视为正式交付。草稿附件允许上传失败后按相同摘要补齐；发布后的同版本附件不覆盖，修正升补丁版本。检查附件和结果后将草稿正式发布，应用才能发现它。

每个核心 Release 含 `core-update.json`，每个插件 Release 含 `plugin-update.json`；脚本从构建产物自动生成，包含组件 ID、版本、按 Rust target 区分的下载地址，以及核心签名或插件 SHA-256。插件还有核心 API 版本。版本和清单不手工维护两份。

官方更新通道只接受不含预发布标识或构建信息的 SemVer `major.minor.patch`；当前已安装版本和候选版本都须满足此限制。

应用按组件仓库和标签前缀读取轻量标签引用，再按版本降序确认单个 Release，只读取首个公开正式发行的更新清单；缺席顺延、兼容检查及失败边界见[在线更新](features/updates.md#最新版本发现)。不依赖全仓库 latest 区分核心和不同插件。仓库 `Latest` 仅供核心 Release 使用；插件 Release 即使是正式版，也永远不得占用 `Latest`。插件正式发布时必须显式设置 `make_latest: "false"`（使用 GitHub CLI 时为 `--latest=false`，网页发布时取消设为 Latest），发布后确认仓库 `Latest` 仍指向核心 Release。

## 验证

源码检查和打包分别执行。Check 的选择与手动套件见[开发指南](development.md#版本与持续集成)，发布前确认**包来源提交**的相关检查结果；打包不等待 Check，不用复用脚本或文档提交替代包源码。netem 仅手动专项，工作流存在、任务 skipped 或历史通过均不代表本次验收通过。

| 层次 | 实际范围与限制 |
| --- | --- |
| 源码与浏览器 | 格式、类型、脚本、Rust 及相关真实业务；正式前端产物回归不能替代原生 WebView、系统指针/IME/DPI |
| 核心实际包 | 五原生目标构建、签名，安装/解包 EXE、DEB、DMG 后启动包内程序，AppImage 和 macOS updater tar 另验启动退出；RPM 在固定 Fedora 同架构容器中通过 DNF 安装、检查依赖/资源、普通用户启动、重装/资料重开及卸载；Windows 分别验证当前用户/所有用户安装的默认目录、登记、启动及卸载；保存资料、重开和退出；登录来源后台、第二进程激活、真实关闭协调器重启及隔离系统登记 IO；不运行 SSH/工作台/默认应用业务，也不等同真实注销登录 |
| 独立插件包 | 每个插件五平台原生产物及其包内程序启动、生命周期、资源和退出；系统状态/Docker 的进程验收不等于所有真实远端系统或 Engine 验收 |
| 远程实际包组合 | Verify native remote plugins 核验明确来源的核心、终端、文件及可选网络包，在原生 WebView/Channel 下验证 PTY、读写下载、网络、移窗与重开退出 |
| 升级 | Verify published release upgrade 使用明确旧/新正式版本，验证生产更新服务、官方 updater、实际安装字节和资料保留；Linux 另验 DEB 系统升级，不代替完整桌面操作 |
| 系统交互专项 | 原生文件输入、默认应用、关闭手势、编辑器 Worker、真实 IME/DPI/读屏等按所选专项记录，不从普通包启动推定通过 |

Verify native remote plugins 的 core_version、terminal_version、files_version 和可选 network_version 使用精确版本；各组件允许来自不同提交。已发布版本读取精确标签的正式 Release，缺包或错误不回退到实验包。候选可填写各自原始 *_run_id；版本同时填写必须匹配。候选须属于本仓库对应工作流，运行已结束、五个平台 package job 成功、新流程还要求五个 verify job 成功且 Artifact 有效（历史流程的验收位于 package 内）；发布汇总失败不使已验证的包失效。多个候选不自动取最近一次。

工作流固定 native-inputs.json，保存附件/Artifact ID、源码、版本、平台和摘要，再安装或解包。网络输入为空时明确记为未参与。现有组合入口不包含系统状态和 Docker，不能因此声称它们也完成同轮组合验收。

platform 默认 all；补测可选单个平台，重跑复用固定输入。新建运行重放时填写 verification_run_id，其余版本/run 输入留空；原运行须已结束并保有唯一输入快照，业务失败的运行也可重放原包。单平台通过只代表该平台，交付记录同时保留其他平台的成功报告。源包缺失、过期或摘要变化明确失败，不自动换包。输入快照和验收结果保留 30 天，不修改原始包或 Release。

平台包和更新清单元数据按结构及字段值复验；对象键顺序不影响结果，数组顺序、字段类型和字段值必须一致。

原生文件剪贴板 desktop_files、默认应用 desktop_open 与 Windows 深度编辑器 file_editor 默认关闭；明确开启后失败仍使工作流失败。编辑器自动化需要 WebView2 调试端口。系统默认应用验收区分实际目标收据与关联受保护的 skipped，不能把启动命令成功等同目标应用收到请求。隔离前提、工具和运行命令见[开发指南](development.md#检查与测试)。

Windows ARM64 的隔离 OpenSSH 在缺失时从固定 Microsoft Release 下载原生便携包，核对大小与 SHA-256，不安装系统服务或随产品分发。Linux 依赖安装使用官方软件源修正和有限重试；这些测试准备不改变产品依赖。

## 交付记录

核心记录写入 docs/releases/v<版本>.md，插件写入自身 CHANGELOG。每次保留：组件版本、包来源提交、原始打包 run 链接、Release 链接，以及实际验证、失败重试和跳过范围。待发布草稿也保留这些字段，后续会话才能核对同一份包。

核心与插件各自记录版本和验收，不要求同时升版。源码完成、候选打包、正式发布分别陈述；历史记录链接固定提交中的材料，当前行为链接正式功能文档。CI Artifact 会过期，必要结论与验证范围必须直接留在版本记录中。

返回[文档索引](README.md)。
