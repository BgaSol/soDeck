# 0.17.2

- 更新文件插件的 JSON 处理库、文本菜单定位组件和编辑器构建工具。文件读写和草稿保存方式保持不变。
- 使用核心 API 2.5，要求核心 2.20.0 或更高版本。更新插件后重启 SoDeck 生效。

正式发布 [文件 0.17.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.17.2)。包来源为 [38c0958](https://github.com/BgaSol/soDeck/commit/38c0958ebbce6acc0cf3cd848599d1624b359218)。[原始打包运行](https://github.com/BgaSol/soDeck/actions/runs/52945470307)在 Windows x86_64 / ARM64、Linux x86_64 / ARM64 和 macOS ARM64 通过原生构建、架构与资源检查、包内程序启动、挂载、释放和退出验收。macOS ARM64 首次未分配到托管机器，已在原运行中重试实包验收及后续任务。[同提交检查](https://github.com/BgaSol/soDeck/actions/runs/52945646525)通过五平台插件单测及相关业务回归。包含实际 SFTP 读写和编辑器界面回归。

草稿仅保留本版说明，五份程序归档保持原样。以 `--latest=false` 发布，仓库 Latest 保持核心 2.21.1。五份归档和更新清单已匿名下载并核对大小及 SHA-256。未另跑已安装包的远程组合或插件跨版本升级。源码检查重试见[核心记录](../../docs/releases/v2.21.1.md)。

<details>
<summary>五平台实包验收通过，公开附件校验结果</summary>

| 目标或清单 | 字节数 | SHA-256 |
| --- | ---: | --- |
| [plugin-update.json](https://github.com/BgaSol/soDeck/releases/download/plugin-files-v0.17.2/plugin-update.json) | 1675 | `8af58cd069327c08c1e16e0b1ede63e3095a996d1ff62261509ae57c312f4a3d` |
| [aarch64-apple-darwin](https://github.com/BgaSol/soDeck/releases/download/plugin-files-v0.17.2/sodeck-files_0.17.2_aarch64-apple-darwin.tar.gz) | 2314679 | `fc8b9703cb43c07b4f2aa877220ab9c474b7a4b0c3bfd60c25e49222bf88230a` |
| [aarch64-pc-windows-msvc](https://github.com/BgaSol/soDeck/releases/download/plugin-files-v0.17.2/sodeck-files_0.17.2_aarch64-pc-windows-msvc.zip) | 2350780 | `1fcb19048c057c9d33fb6fc53755a705f315582f284b1869e6ae2eaf9fb8c874` |
| [aarch64-unknown-linux-gnu](https://github.com/BgaSol/soDeck/releases/download/plugin-files-v0.17.2/sodeck-files_0.17.2_aarch64-unknown-linux-gnu.tar.gz) | 2325205 | `3faefaa99951a221ee709fc0249b660d58142a9b132afc94050025252b561992` |
| [x86_64-pc-windows-msvc](https://github.com/BgaSol/soDeck/releases/download/plugin-files-v0.17.2/sodeck-files_0.17.2_x86_64-pc-windows-msvc.zip) | 2423644 | `92895a5fbc6684b4de77b7903cfa785e8b44258b738b54afb1ba4d8785ff9dd2` |
| [x86_64-unknown-linux-gnu](https://github.com/BgaSol/soDeck/releases/download/plugin-files-v0.17.2/sodeck-files_0.17.2_x86_64-unknown-linux-gnu.tar.gz) | 2425989 | `8e5c2dc5934e65d7a77f8602775dce7f4632c49854c1f278d7e671460296e7ed` |

</details>

# 0.17.1

- 编辑器开始保存时遇到错误，会先核对原请求。保存被确认拒绝后，页面保留草稿、显示原因并解除等待。已接纳的保存继续跟踪原任务，避免重复写入。
- 建议配合核心 2.21.0 使用。旧核心无法确认请求未被接纳时，页面保留原请求，可选择“取消”处理。更新插件后重启 SoDeck 生效。

2026-12-31 正式发布 [文件插件 0.17.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.17.1)。包来源为 [cdcd8fc](https://github.com/BgaSol/soDeck/commit/cdcd8fc2ca8be13cc4798bbc90f43bb16a6f0e45)。[原始打包运行](https://github.com/BgaSol/soDeck/actions/runs/52911962314)在 Windows x86_64 / ARM64、Linux x86_64 / ARM64、macOS ARM64 首次通过原生构建与包内程序启动、资源、挂载、释放及退出验收。[同提交源码检查](https://github.com/BgaSol/soDeck/actions/runs/52911949848)通过五平台文件插件单测、Linux SFTP、编辑器类型及页面回归。未另跑已安装包的远程组合、Windows 深度编辑器或跨版本插件升级专项。

沿用验收过的草稿附件，以 `--latest=false` 发布。五份归档和 [plugin-update.json](https://github.com/BgaSol/soDeck/releases/download/plugin-files-v0.17.1/plugin-update.json) 均已匿名下载，大小和 SHA-256 核对通过。仓库 Latest 保持核心 2.21.0。

# 0.17.0

- 传输面板按任务变化更新，空闲时停止重复查询。隐藏面板不影响后台传输，返回后核对最新进度和冲突。
- 使用核心 API 2.5，要求核心 2.20.0 或更高版本。请先更新核心，再更新插件并重启 SoDeck 生效。

2026-12-25 正式发布 [files 0.17.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.17.0)。包来源为 [a771f06](https://github.com/BgaSol/soDeck/commit/a771f068a9aa7887701300faf4c46c46cfb445a4)。[独立打包运行](https://github.com/BgaSol/soDeck/actions/runs/51754850712)通过 Windows x86_64 / ARM64、Linux x86_64 / ARM64、macOS ARM64 的原生构建和包内程序启动、资源、生命周期与退出验证。macOS 验证曾因托管机器不足重试。已核对五份归档和更新清单，发布时关闭 Latest。未执行五平台已安装核心与插件的联合升级测试。

# 0.16.0

- 连接配置切换时保护草稿，原编辑页保留为只读；新连接同路径文件另开，原正文不能保存到新目标。
- 使用 API 2.4 的连接结束约定，要求核心 2.18.0 或更高版本；先更新核心，再更新插件并重启生效。

2026-12-14 已正式发行 [files 0.16.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.16.0)，显式使用 `--latest=false`，仓库 Latest 保持核心 2.18.0。包来源 [dbacdd3](https://github.com/BgaSol/soDeck/commit/dbacdd364dfc1ffc4228fb92f3d8f5cd82ca52a2)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/49232248727)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建及包内架构、资源、生命周期、启动/退出全部首次通过。

直接发布同一份草稿归档，仅同步说明和清单 notes；六个公开附件均匿名完整下载，大小/SHA-256、五平台清单与原包一致。[永久附件及原生报告](release-evidence/v0.16.0-assets.json)。[同源源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/49232134629)通过所选检查；本次未重跑升版后实际包的远程组合、正式旧版升级或实体设备专项。未新增生产依赖。Check 实际选择、实现阶段候选及 Windows 编辑器失败记录见[核心版本记录](../../docs/releases/v2.18.0.md)。

2026-12-29 另用 `f9eb961` 的文件 0.17.0 与核心 2.20.1 候选包通过 Windows x86_64 本机编辑器专项。原始运行、归档摘要、实际范围和未验项见[本机补验](../../docs/releases/v2.18.0.md#windows-编辑器本机补验)。此结果不追溯到已发布的附件。

# 0.15.1

- 支持简体中文与 English，跟随核心的应用语言，在已打开页面原地切换。
- 本插件的名称、设置、操作反馈与失败说明随独立包携带译文，离线可用；远端内容和用户命名保留原文。
- 使用核心 API 2.3，要求先升级到核心 2.15.0；切换语言不重启插件、不重建连接、任务或编辑草稿。未新增生产依赖。
- 文件名标题保持原文；仅文件浏览器的应用标题参与翻译，保存与导出并行时不会覆盖编辑器标题。

2026-12-03 已正式发行 [files 0.15.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.15.1)，保持非 Latest。包来源 [d17f26b](https://github.com/BgaSol/soDeck/commit/d17f26b9fe940d2ab7fc676b191fe13903b06511)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/47002324278)的五个平台原生构建、包内语言资源/回调、架构、生命周期与启动/退出全部通过。直接发布同一草稿归档，仅更新说明文字和清单 notes；六个附件匿名完整下载的大小/SHA-256及五平台更新清单均一致。[永久附件及原生报告](release-evidence/v0.15.1-assets.json)。

本次[完整源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/47002632201)通过；原包与检查源码的等价范围、初次失败修正和[五平台实际远程组合](https://github.com/BgaSol/soDeck/actions/runs/47003716233)范围统一见[核心版本记录](../../docs/releases/v2.15.0.md)。该远程组合使用本插件的本次原包。

未执行 netem、物理 IME/DPI/读屏、实体 Touch Bar、真实注销登录、正式旧版实际安装升级或全部远端系统组合。未发布的 0.15.0 候选因编辑器标题被标记为可翻译的浏览器标题而废弃；0.15.1 保留文件名并通过真实并行保存/导出回归。

# 0.14.2

- 剪贴板 SDK 在失焦、隐藏、冻结、移窗及连接上下文改变后取消迟到操作，避免旧请求影响新页面。
- 复制路径被取消后不再显示“已复制”，保留原文件选择和导航。

核心 API 保持 2.2，未新增生产依赖；建议先更新核心 2.13.0，插件更新后重启生效。

包来源 [869a9ca](https://github.com/BgaSol/soDeck/commit/869a9cae6b3f716ecbee250269ffee6cfccf20c7)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/46638411990)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源、包内生命周期与启动/退出全部通过。[同源完整源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/46638382951)通过，范围与重试见[核心记录](../../docs/releases/v2.13.0.md)。

正式发行 [files 0.14.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.14.2)直接发布同一份草稿的五个原生归档及更新清单；发布前仅同步 notes，保持非 Latest。六个公开附件均匿名下载验证大小/SHA-256，五平台清单与归档一致，仓库 Latest 保持核心 2.13.0。[永久附件与原生报告](release-evidence/v0.14.2-assets.json)。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/46650265617)使用本次核心、终端、文件与网络原包通过，来源与实际范围见[核心记录](../../docs/releases/v2.13.0.md)。

本轮不执行 netem、正式旧版升级、真实注销登录、物理 IME/DPI/读屏或全部远端系统组合。

# 0.14.1

- 使用当前 API 2.2 SDK，与核心网络故障契约保持一致，既有业务行为沿用。

要求核心 2.12.0 的 API 2.2，先更新核心，再更新所需插件并重启。未新增生产依赖。

包来源 [a73a39d](https://github.com/BgaSol/soDeck/commit/a73a39dcb3ad0f21bca18fc68f99d85d09f0d641)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/45980434261) 的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生归档、架构/资源、包内握手、生命周期和退出全部通过。正式发行 [files 0.14.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.14.1) 共六个附件，显式保持非 Latest；发布同一份原程序归档，更新清单仅同步 notes。[永久附件与原生报告](release-evidence/v0.14.1-assets.json)。

[本轮完整源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/45982596258) 通过；包来源、SDK/锁文件及测试夹具修正的等价范围和初次失败记录统一见[核心版本说明](../../docs/releases/v2.12.0.md#验证与发行)。[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/45983071300) 使用该组件本次原包通过，完整输入和结果见[永久组合证据](../../docs/releases/v2.12.0-remote.json)。

未执行 netem、物理 IME/DPI/读屏、真实注销登录、正式旧版实际升级或全部 Docker 远端组合。

# 0.14.0

- “跟随目录”消费任意组件的通用位置，按核心接纳顺序定位；保留原开关值。目录跟随与容量装饰独立，手动浏览、显隐及移窗保留已处理水位，旧异步结果不能覆盖新位置。

配套核心 2.11.0，终端 0.12.0 与 Docker 0.13.1 独立发布，文件 0.14.0 自行决定是否跟随。先更新核心，再更新所需插件并重启；不新增生产依赖。正式行为见[文件功能](../../docs/features/files.md)。

包来源 [562343f](https://github.com/BgaSol/soDeck/commit/562343f7d92e9374adcc86a0cc06a7a41442b4ef)；[原始独立打包](https://github.com/BgaSol/soDeck/actions/runs/45962114669) 的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源、实际包生命周期与退出全部通过。正式发行 [files 0.14.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.14.0) 共六个附件，保持非 Latest；直接发布同一份原归档，清单仅同步 notes。[永久附件证据](release-evidence/v0.14.0-assets.json)保存来源、五份包报告、Check 与公开摘要；Windows x86_64 原归档另在本机通过包内启动和退出。

本机文件 Rust、真实 SFTP 读写/复制、UI 与跨卷导航回归通过；自动定位只接受目录，跨卷准备失败保留旧文件树。 [本轮源码与业务验收](../../docs/releases/v2.11.0.md#验证与发行)记录原始 Check 的失败、测试修正、Docker 完成投影修正及最终完整业务通过；包来源与组件实际产品代码一致。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/45963470904)使用本次确切核心、终端、文件包及网络隧道 0.6.2 完成实际 WebView/SSH/PTY/SFTP、移窗、重开和退出；三种 Linux x86_64 新旧终端/文件组合完成基础兼容。[固定输入与报告](../../docs/releases/v2.11.0-remote.json)。旧终端不发布通用目录，新终端继续兼容旧文件位置投影。

未执行物理 IME/DPI/读屏、netem、正式旧版实际升级或全部 Docker 远端组合；Compose 标签不能证明另一机器原目录的身份。

# 0.13.0

- 稳定显示下载/上传速度，当前文件使用有界窗口采样；普通刷新保留任务行和控件。
- 区分正文传完、校验与保存；最终回执不漏计字节，成功交付与传输工作量分别累计。
- 结果日志与查看结果保留失败阶段、系统错误码和提交事实，未知提交不自动重试。

要求核心 2.10.0 的 API 2.1，先升级核心再升级插件并重启。

包来源 [`e2b0a10`](https://github.com/BgaSol/soDeck/commit/e2b0a108941387969c30357ce7a014c8387959f4)；[原始独立打包](https://github.com/BgaSol/soDeck/actions/runs/45951475549) 五平台原生构建与实际包生命周期/退出验证全部通过。[本次来源 Check](https://github.com/BgaSol/soDeck/actions/runs/45951435357) 的 SDK/插件源码与相关普通业务通过。正式发行 [files 0.13.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.13.0) 共六个附件，非 Latest；[附件摘要与来源](release-evidence/v0.13.0-assets.json)永久保留。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/45952930618) 使用本轮确切候选包完成远程业务、移窗与退出；[固定输入与报告](../../docs/releases/v2.10.0-remote.json)。

本地文件真实进程/UI/OpenSSH 回归包含满字节后来源校验失败、刷盘故障诊断和失败项重试计量。FAT32/exFAT 实卷/镜像、真实磁盘耗尽和完整收尾故障交错未验证，[剩余验收](../../docs/plans/file-transfer-reliability.md)继续保留；对方那次现场失败原因仍未确认。

# 0.12.1

- 文件树刷新保留未变化行及子节点，只协调实际变化和排序，降低大目录重绘成本。
- 保留菜单、滚动、选择、ARIA、分页与拖拽，不新增虚拟化依赖。

已发布为 [files 0.12.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.12.1)，保持非 Latest。包来源提交为 [`22694e2`](https://github.com/BgaSol/soDeck/commit/22694e2530a1ebe622e312f602183292f31473d1)，[五平台原生打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/45724541774)全部通过。

# 0.12.0

- 迁移 API 2.0 文件原语、批次、文档快照、draftRef 与保存/导出回执，使用统一页面 SDK。
- 保留目录浏览、任务冲突处理、上传下载和跨窗草稿；结果未知时查询原票据，保存不会清除较新编辑。
- 插件包携带自身 SVG 图标和 SDK 资源，独立分发；需要核心 API 2.0，API 1 核心无法加载。

发行：[files 0.12.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.12.0)，保持非 Latest；核心 2.0.0 为仓库默认入口。包来源 [e973109dcfc21d1f55a4ab1ba62245cf7406b0f4](https://github.com/BgaSol/soDeck/commit/e973109dcfc21d1f55a4ab1ba62245cf7406b0f4)；[原始独立打包](https://github.com/BgaSol/soDeck/actions/runs/45009304230)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源、包内挂载/释放与退出均通过。直接发布同一草稿，六个公开附件匿名下载大小和 SHA-256 全部核对。

[源码及业务检查](https://github.com/BgaSol/soDeck/actions/runs/45010797487)通过；类型/格式、211 项脚本、核心 UI 和六插件回归、本地终端输入/十万行历史、文件编辑、状态图表、三插件协作、真实 SSH/Docker Engine/MCP pipe/PTY 与 1 GiB 上传覆盖受影响链路。核心 2.0.0、终端 0.11.0、文件 0.12.0、网络 0.6.0 的固定原包五平台基础远程/原生剪贴板通过。Windows 深度编辑器自动化在调试端口连接前失败，限制和重放来源见[核心记录](../../docs/releases/v2.0.0.md#发布与验证)。

旧版 0.11.5 → 0.12.0 的[原始五平台升级](https://github.com/BgaSol/soDeck/actions/runs/45013654388)中 Linux 两架构与 macOS 通过；Windows 安装夹具假定临时目录导致安装后找不到程序，修正为明确当前用户安装并核对登记后，[x64](https://github.com/BgaSol/soDeck/actions/runs/45014558053)与[ARM64](https://github.com/BgaSol/soDeck/actions/runs/45014561267)补测通过。五平台确认旧 API 程序不执行、登记/启用意图/设置和数据标记保留，下载后切换到新版本并运行。先升级核心并重启，再更新插件并按提示重启。

[永久证据](release-evidence/v0.12.0-assets.json)保留包来源、五份原包报告、公开附件摘要及逐平台升级来源。netem、物理 IME/DPI/读屏、已认证 Codex CLI、全部远端系统/Engine 组合未执行；深度编辑器等既有专项继续单独维护。

# 0.11.5

- 文本预览／编辑的右侧缩略图承担垂直定位与拖动，隐藏正文旁重复的垂直滚动条，保留横向滚动及原轨道尺寸。
- 缩略图关闭、编辑区小于 360 px、无有效布局、隐藏或强制颜色模式恢复原生滚动条；恢复缩略图后自动切回，保留模型、输入、撤销、选区、搜索和阅读状态。
- 编辑 SDK 与终端只共享纯显示策略，文件树、菜单和传输面板不受影响。无新增生产依赖或核心 API。

实际渲染：[缩略图滚动](release-evidence/v0.11.5/editor-light.png)、[窄页回落](release-evidence/v0.11.5/editor-narrow.png)。本机编辑 SDK 类型/构建与实际 Monaco 回归通过，覆盖 359/360 px 临界宽度、缩略图开关、强制颜色、隐藏恢复、轨道几何不变、滚轮/键盘/横向滚动、选区/撤销/搜索与菜单；206 项工程脚本、格式/类型、前端生产构建和文档检查通过。Windows OpenSSH 真实 SFTP、文件 UI 的读写下载、保存/冲突、草稿与跨窗口流程通过。

包来源：[b470cbca127494be2b7920a191720b17d2548c71](https://github.com/BgaSol/soDeck/commit/b470cbca127494be2b7920a191720b17d2548c71)；[同一来源 Check](https://github.com/BgaSol/soDeck/actions/runs/44810513051)一次通过，包含五平台源码、Linux 浏览器、Windows SSH 和选中的业务回归；[原始独立打包与包内验收](https://github.com/BgaSol/soDeck/actions/runs/44810517738)一次通过。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构、编辑资源及包内程序挂载/释放和退出全部通过。

[原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/44811314391)固定核心 1.10.0、终端 0.10.2 与本次文件 0.11.5 原包，未选择网络插件。Windows x86_64/ARM64、Linux x86_64、macOS ARM64 的原生 WebView/Channel、PTY、文件读写下载、移窗、重开和退出通过。Linux ARM64 移窗时出现“目标窗口未就绪”，仅重试该平台与汇总两次仍未通过，[相同固定输入单平台重放](https://github.com/BgaSol/soDeck/actions/runs/44812996698)也失败。[旧版终端 0.10.1／文件 0.11.4 对照](https://github.com/BgaSol/soDeck/actions/runs/44812687021)在同一核心 1.10.0 下复现相同错误，根因未定位；本轮不将 Linux ARM64 远程组合计为通过，待定位范围见[原生专项](../../docs/plans/native-verification.md)。此限制与五平台插件包内启动/退出验收分别记录。

发行：[files 0.11.5](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.11.5)。终端 0.10.2 占用仓库 Latest，文件插件按自身标签独立发现本版更新。直接发布原始 run 的同一份草稿归档，程序包未重建或覆盖；草稿更新清单仅同步 notes。六个公开附件均匿名下载验证大小与 SHA-256。固定来源、成功包报告、远程组合失败/重试/旧版对照与下载核验见[永久证据](release-evidence/v0.11.5-assets.json)。更新已启用插件后重启生效。

真实设备 IME、DPI、读屏、触控板、多显示器、极端负载、正式旧版在线升级、原生文件剪贴板/默认应用和 Windows 深度编辑器专项未执行；netem 未运行，不计为通过。当前行为和未完成设备范围见[文件编辑器](../../docs/features/file-editor.md)及既有原生专项。

# 0.11.4

- 文件行和任务保留身份，任务跨组衔接并合并同轮结束提示；进度从当前呈现值继续，明细 Esc 与按钮统一关闭。修复公共浮层退出及隐藏准入，保存与搜索文字不再闪动。
- 复用现有 DOM、CSS 与 WAAPI，未新增生产依赖或核心 API。
- 刷新在移动复用节点前保留树和任务滚动位置，避免刷新关闭正在使用的文件菜单。

包来源：[d88a62f05a841cde078dfa38e8f6ebb55303b7a5](https://github.com/BgaSol/soDeck/commit/d88a62f05a841cde078dfa38e8f6ebb55303b7a5)；[来源完整 Check](https://github.com/BgaSol/soDeck/actions/runs/43914640450)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/43914661817)。同一最终提交完整 Check（all，不含 netem）通过，覆盖五平台核心/插件源码、工程脚本、Linux 浏览器、Windows 桌面及 SSH、真实 SFTP/PTY、网络、系统状态、Docker 和组件通信。

Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生独立归档、架构/资源及包内程序握手、生命周期与退出通过。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/43921785675)通过。固定使用本次原始核心 1.3.3、终端 0.9.3、文件 0.11.4、网络 0.4.6 包，验证原生 WebView/Channel 下的 PTY、文件读写/下载、网络转发、移窗、重开与退出；入口不包含系统状态或 Docker。

发行：[files 0.11.4](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.11.4)，非仓库 Latest。发布原始 run 的同一草稿归档，不重建或覆盖正式版本程序包；更新清单 notes 与 Release 说明一致。[永久发行证据](https://github.com/BgaSol/soDeck/blob/main/plugins/files/release-evidence/v0.11.4-assets.json)保留来源、原生报告、附件摘要和匿名公开下载核验。

netem、正式旧版到本版的线上升级、原生文件剪贴板/默认应用/深度编辑器专项，以及新增真实 IME、DPI、读屏、触控板和多屏设备验证未执行。浏览器中间帧与原生业务通过不等于五平台人工逐帧体验验收。 GitHub hosted Runner 容量不足导致任务未启动时，只重试失败平台及后续汇总，保留其他成功产物；具体次数见发行证据。 原生远程组合的 macOS ARM64 首次因 GitHub hosted Runner 容量不足未启动，仅重试该平台及后续汇总，四个成功平台与固定包输入保留；重试记录见发行证据。

# 0.11.2

- 新展开的可见文件行局部揭示，文件夹箭头转向；任务进入列表与真实阶段变化有短暂反馈。刷新不重播已有行或阶段，传输与文件操作不等待展示过渡。
- 当前文件进度在已知总量时按实际字节衔接，切换文件重置；无总量及结果待核对时不模拟进度。编辑器搜索与保存结果使用统一反馈。
- 统一控件和浮层节奏，减少动态效果与隐藏页面停止效果，未新增生产依赖。

包来源：[33f001452488c7d57f8014a98fee587599a46478](https://github.com/BgaSol/soDeck/commit/33f001452488c7d57f8014a98fee587599a46478)；[来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43847374906)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/43847493559)。

Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生归档、架构/资源、包内程序握手、生命周期与退出均通过；来源 Check 的五平台源码及相关业务和 UI 回归通过。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/43851035246)通过。固定使用原始核心 1.3.0、终端 0.9.1、文件 0.11.2、网络 0.4.4 包，验证原生 WebView/Channel 下的 PTY、文件读写/下载、网络转发、移窗、重开与退出。该入口不包含系统状态或 Docker。

发行：[files 0.11.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.11.2)。使用上述原始 run 的同一草稿归档，不重建或覆盖正式版本的程序包；更新清单的 notes 与 Release 说明保持一致。永久来源、原生报告、附件摘要和公开下载核验见[发行证据](release-evidence/v0.11.2-assets.json)。

netem、旧版到本版的线上升级、原生文件剪贴板/默认应用/深度编辑器专项，以及新增真实 IME、DPI、读屏、触控板、多屏设备验证未执行，不计为通过。

# 0.11.1

- 将远端文件编辑的标准页面、Monaco 适配、草稿同步、打开入口和进程生命周期抽为可复用 SDK，文件插件改为 SDK 消费方。其他组件可使用自己的 Context、路径和编辑视图，无需安装文件插件。
- 保留现有编辑、搜索、保存、关闭保存、下载任务与跨窗交接；SDK 资源创建/释放和状态观察不占用远端 RPC 期间的状态锁，修订 R 的保存不会清除 R+1 的未保存输入。

未新增或升级生产依赖；核心 API 与文件编辑协议保持不变。SDK 源码随使用插件独立构建发行。当前正式消费方仍为文件插件，独立进程夹具验证另一个自定义视图接入，不新增其他插件业务。

本地 SDK 类型/构建、Rust、脚本、正式编辑器与完整文件/SFTP 界面回归通过，覆盖来源资源、关闭保存、并发查询、跨窗草稿、BOM/CRLF、冲突、下载及断线导出。本机 Windows WebView2 使用本次构建的核心与插件，Worker/CSP、语法、缩略图、搜索、字节限制、SSH 保存和退出通过；这不替代发行包验收。

包来源：[631dbb57694b603ebcbfe18d2b0aaff6229459d7](https://github.com/BgaSol/soDeck/commit/631dbb57694b603ebcbfe18d2b0aaff6229459d7)；原始独立打包与实包验收：[43356226992](https://github.com/BgaSol/soDeck/actions/runs/43356226992)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五个平台全部原生构建；实际归档的架构、资源、初始化、视图创建/释放、退出以及来源/摘要绑定全部通过。

[来源提交 Check](https://github.com/BgaSol/soDeck/actions/runs/43356225397) 完整通过：五平台核心/插件/共享客户端源码、157 项以上工程脚本、Linux 完整界面、Windows SSH、文件/SFTP、正式编辑器、终端、网络、系统状态、Docker 与跨组件通信。资源创建中关闭、关闭失败后保留所有权重试及修订 R/R+1 回归通过。

前一未发行的 0.11.0 候选在最终核对时被 0.11.1 替代：补上资源创建回执与页面释放交接的竞态，未覆盖原候选的程序附件。此前 Linux 颜色断言因直接读取 Monaco 未渲染的行而两次失败；以 220px 矮视口复现，测试改为滚动到目标并等待实际颜色后，[前轮完整检查](https://github.com/BgaSol/soDeck/actions/runs/43355112355)及本次来源检查均通过。

[原包远程组合](https://github.com/BgaSol/soDeck/actions/runs/43356799617) 固定核心 0.23.9、terminal 0.8.5 和本次 files 候选，在 Windows x86_64/ARM64、Linux x86_64/ARM64 的远程、工作台、重开和退出通过。macOS ARM64 在已发布核心的“内容区或窗口按钮错误地接受了 Tab 拖放”检查失败，未进入文件流程，组合汇总仍为失败；前候选的[首次及单平台复验](https://github.com/BgaSol/soDeck/actions/runs/43353243241)同样失败，不声称五平台组合通过。文件插件自身五平台原生实包验收均通过。本轮组合不包含网络插件，Windows 深度编辑器开关未开启。

发行：[files 0.11.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.11.1)，按用户要求标为 Latest。五份归档和更新清单共六个附件沿用原始 run；发布前只同步说明与更新清单的验收记录，程序归档字节不变。正式发布后 Latest、六个附件 ID/大小/摘要、全部匿名下载及公开更新清单复核一致。

本轮未执行生产服务器、netem、真实 IME/DPI/Wayland、系统文件剪贴板/默认应用或历史正式版升级专项。

# 0.10.4

- JSON/JSONC 复用固定版本 Monaco 的内置 tokenizer，修复字段名与冒号分行时误用字符串颜色；保留字面字符串、JSONC 注释及浅色/深色主题。

词法接入、JSON 注释颜色适配和主题映射均在文件插件内；未新增或升级生产依赖，核心 API 不变。

本地文件插件类型/格式、Rust 测试、正式编辑器构建与完整浏览器回归通过，覆盖合法 JSON 跨行字段名、数组字符串、美元符号、JSONC 跨行注释及浅色/深色主题。

包来源：[4bc4ff4f23982b855996b15c16098bb915cfc0e5](https://github.com/BgaSol/soDeck/commit/4bc4ff4f23982b855996b15c16098bb915cfc0e5)；原始独立打包与实包验收：[43130591301](https://github.com/BgaSol/soDeck/actions/runs/43130591301)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台全部原生构建，实际归档的架构、资源、初始化、视图创建/释放和退出全部一次通过；五份报告与原包字节及来源提交的绑定校验通过。

[来源提交 Check](https://github.com/BgaSol/soDeck/actions/runs/43130513580) 的五平台源码、文件/SFTP/进程、正式编辑器类型和完整浏览器回归通过。该 run 的无关网络容量回归首次超时、相同源码复验及其余验证范围见[核心记录](../../docs/releases/v0.23.7.md)。

发行：[files 0.10.4](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.10.4)，非 Latest。五份归档和更新清单共六个附件沿用原始 run；发布前只同步说明与清单的验收记录，程序归档字节保持不变。正式发布后附件 ID、大小、摘要和匿名更新清单下载复核一致。

[真实正式版升级 0.10.3 → 0.10.4](https://github.com/BgaSol/soDeck/actions/runs/43133168068) 在五个平台全部一次通过，宿主固定为核心 0.23.7。生产标签发现选中本版并保留完整清单和说明；下载准备期间旧插件继续运行，重启后激活 0.10.4、清除待重启状态，并保留服务器资料与文件设置。五份完成报告和公开清单来源均已复核；仅补充发行文档的夹具来源见[核心记录](../../docs/releases/v0.23.7.md)。

本轮未执行原生远程包组合、编辑器设备、真实 IME/DPI/Wayland、生产服务器或系统剪贴板/默认应用专项。Monaco 升级仍需复验词法模块、注释差异和主题映射。

# 0.10.3

- 编辑器菜单复用已有 Floating UI，避开窗口边缘并在极矮视口内部滚动；保留键盘、焦点和剪贴板时效，关闭时释放定位资源。
- 偏好变更使用 Monaco 公共视图快照，保留多选区和隐藏实例的逻辑阅读位置；跨窗持久状态仍为版本 1。
- 插件客户端使用标准库有界逐行读取，保留超长控制帧立即退出，Interrupted 自动重试。

未新增或升级生产依赖，核心 API 与 RPC 字段保持兼容。

包来源：[90d49f4c7ef509f89025696a71ddddebfec99d51](https://github.com/BgaSol/soDeck/commit/90d49f4c7ef509f89025696a71ddddebfec99d51)；原始独立打包与验收：[43083446157](https://github.com/BgaSol/soDeck/actions/runs/43083446157)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生归档的架构、摘要、资源、初始化、视图创建/释放与退出全部一次通过。

[来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43083351828) 的五平台源码、文件/SFTP/进程、生产编辑器类型与完整浏览器回归通过，包含菜单边缘/缩窗/键盘/剪贴板时效、多选区和隐藏后偏好恢复。本地实际 WebView2 的 Worker/CSP、搜索、安全保存和退出通过。[原包组合](https://github.com/BgaSol/soDeck/actions/runs/43088114019) 配合核心 0.23.5、terminal 0.8.4、network-proxy 0.4.2 在五平台通过远程流程与重开；组合脚本来自仅增加诊断的 330dc90，程序来源仍为上述提交。

发行：[files 0.10.3](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.10.3)，非 Latest。五份归档和更新清单共六个附件沿用原始 run；发布前只同步说明与清单的验收记录，程序归档字节保持不变，正式发布后附件摘要复核一致。

[真实正式版升级 0.10.2 → 0.10.3](https://github.com/BgaSol/soDeck/actions/runs/43089745312) 在五平台通过，宿主固定为核心 0.23.5。匿名正式附件下载使用本轮流式大小/SHA-256 校验；下载准备期间旧插件继续运行，重启后激活 0.10.3、清除待重启状态并保留服务器资料与文件设置。测试脚本来自仅增加失败诊断的 330dc90，没有改变正式归档。

Windows CI 编辑器专项仍因 WebView2 调试端口不可用而失败，未当作通过；失败与两平台复验见[核心记录](../../docs/releases/v0.23.5.md)。未验证真实 IME/DPI/Wayland、生产服务器、netem 或本轮系统文件剪贴板/默认应用专项。

# 0.10.2

- 修复 JSON/JSONC 字符串误用 shell 插值规则的着色，美元符号保持字符串颜色；保留 JSONC 注释及其他语言原有规则。

[来源提交 Check](https://github.com/BgaSol/soDeck/actions/runs/43058813431) 全部通过，包含五平台核心/插件/共享客户端源码、Linux 完整界面、文件编辑器及普通 OpenSSH/SFTP、终端、网络、状态、Docker和通信回归。Linux 依赖准备遇到临时 DNS 故障后，仅在原 run 重跑未通过任务，成功结果保留。

包来源：[8928e87ddeb66d3bee2da0a1c1c677e9e3f149b5](https://github.com/BgaSol/soDeck/commit/8928e87ddeb66d3bee2da0a1c1c677e9e3f149b5)；原始独立打包与验收：[43058954465](https://github.com/BgaSol/soDeck/actions/runs/43058954465)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五个平台原生打包、独立实际归档验收及来源/摘要绑定全部一次成功，无重跑。实际归档的架构、摘要、资源、初始化、视图创建/释放和进程退出通过。

发行：[files 0.10.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.10.2)，非 Latest。五份归档和更新清单共六个附件沿用上述原始 run；发布前只同步更新清单与说明的验收状态，五份程序归档保持原字节。本次独立包验收不包含核心/插件原生远程组合、历史版本在线升级、生产服务器或真实 IME/DPI/Wayland 等专项。

# 0.10.1

- 构建与实际归档验收分任务执行，失败复验保留原包。
- 原生归档统一检查资源、初始化、视图生命周期和退出；发布前绑定来源与摘要，拒绝覆盖不同内容的同版本附件。
- 插件 API 与在线更新协议保持兼容。

包来源：[a52157346409d4457c4b00b5bbd3364df86df36c](https://github.com/BgaSol/soDeck/commit/a52157346409d4457c4b00b5bbd3364df86df36c)；原始打包与验收：[42914256938](https://github.com/BgaSol/soDeck/actions/runs/42914256938)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 全部原生构建，最终归档的摘要、资源、初始化、视图释放和退出通过；上传与验收独立执行。

[来源提交 Check](https://github.com/BgaSol/soDeck/actions/runs/42914202961) 全部通过，包含五平台核心/插件/共享客户端源码测试及相关浏览器、SSH/SFTP、终端、网络、Docker、通信回归。首次草稿索引延迟导致收尾失败，重跑 release 成功，未重编译或覆盖包。

发行：[files 0.10.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.10.1)，非 Latest。[真实正式版升级 0.10.0 → 0.10.1](https://github.com/BgaSol/soDeck/actions/runs/42919802460) 五平台通过，宿主固定为核心 0.23.1，验证下载校验、升级前原进程保留、重启激活及设置/服务器资料保留。没有将源码或包生命周期测试算作生产服务器、真实 IME/DPI/Wayland 或所有设备兼容验收。

[正式包组合](https://github.com/BgaSol/soDeck/actions/runs/42919779115) 与核心 0.23.1、terminal 0.8.2、files 0.10.1、network-proxy 0.4.1 在五平台通过 SSH/PTY/SFTP、网络、工作台与重开；系统桌面测试的具体范围及 macOS 默认关联收据跳过见[核心记录](../../docs/releases/v0.23.1.md)。

# 0.10.0

移动、剪切与改名在当前后端明确降级为不支持，移除复制后删源。批次回执丢失保留原请求并暂停，确认只查询原操作。编辑器按固定正文修订保存/导出，草稿同步失败可恢复，旧保存不能清除新输入；提交未知时禁止直接重放。

依赖核心 `files.operations.v2`、`files.editor.v1`。 API 主版本保持 1；缺少能力时初始化明确拒绝，不回退到旧流程。本版已独立发行；核心需先升级至 0.23.0 并重启，再升级插件。尚未补齐的故障组合见[剩余验收](../../docs/plans/operation-outcomes.md)。

包来源：[`fcf4f44`](https://github.com/BgaSol/soDeck/commit/fcf4f446d0e588c16da2187473c2c22a63d31f7c)；原始独立打包：[Package plugin #42883698048](https://github.com/BgaSol/soDeck/actions/runs/42883698048)；发行：[files 0.10.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.10.0)，本插件最新正式版本。五平台均为原生产物，下载原五份归档并核对 SHA-256、更新清单、包内版本、UI 入口及架构，直接发布同一草稿的六个附件。[Check #42885519869](https://github.com/BgaSol/soDeck/actions/runs/42885519869) 与 [Docker 补测 #42887442456](https://github.com/BgaSol/soDeck/actions/runs/42887442456) 对相同产品源码的五平台 Rust 及相关普通业务复验通过，后续仅修正测试，插件程序未改变。

[Verify native remote plugins #42885589898](https://github.com/BgaSol/soDeck/actions/runs/42885589898) 配合核心 0.23.0、终端 0.8.1、文件 0.10.0 和网络隧道 0.4.0，完成五平台实际包的启动、对应远程业务、移窗、重开及退出。下载的 Windows x86_64 进程另验丢失变更回执、原身份确认不重放和禁止移动回退。未重复历史版本在线升级、netem、生产服务器或 IME/DPI 等深度原生专项。

发布标签触发的[重复打包 #42888175110](https://github.com/BgaSol/soDeck/actions/runs/42888175110) 已取消，不是发行来源；原六个附件的 ID、大小与摘要保持不变。

# 0.9.0

文件编辑器增加当前正文搜索、右侧彩色缩略图、行号和按文件类型语法着色，支持手动更正语言；继续执行 1 MiB 字节上限、UTF-8/BOM/换行保留和远端安全保存。补齐本地待暂存状态、完整选区与搜索/语言恢复，避免旧保存结果清除新修改的未保存标记。新增编辑器依赖仅随文件插件打包。

本版按用户要求发布为 Latest，核心 API 主版本保持 1。实现与本次平台验证见[实施记录](https://github.com/BgaSol/soDeck/blob/8115fdcd5bed4108021a729da605fbde77afc2af/docs/implementation-file-editor-search.md)。

包来源：[`68f8eac0eeb3017806f82a49f29949b6ae48be85`](https://github.com/BgaSol/soDeck/commit/68f8eac0eeb3017806f82a49f29949b6ae48be85)；原始打包：[Package plugin #42799998357](https://github.com/BgaSol/soDeck/actions/runs/42799998357)；源码：[Check #42799928597](https://github.com/BgaSol/soDeck/actions/runs/42799928597)；发行：[files 0.9.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.9.0)，Latest。五份原生归档与更新清单直接从同一草稿发布，附件哈希和公开清单核对通过。

五平台原生包与实际核心 0.21.0、终端 0.7.2 的启动、SFTP 文件读写、工作区恢复和退出通过；Windows 两个补测分别为 [42804113763](https://github.com/BgaSol/soDeck/actions/runs/42804113763) / [42804127755](https://github.com/BgaSol/soDeck/actions/runs/42804127755)，其余三个成功目标位于 [42800515265](https://github.com/BgaSol/soDeck/actions/runs/42800515265)。首次 Windows 额外深度专项因 CI 未开启 WebView2 调试端口失败，失败记录保留；本机使用正式包的深度专项通过，不能外推为 CI 或其他平台深度界面通过。上述实施记录保留详细失败诊断。系统 IME、触摸/辅助技术及系统剪贴板的人机验收未执行；完整性能 P95、长期内存与多文件负载预算尚未测量。Windows ARM64、Linux x86_64/ARM64、macOS ARM64 没有同等深度编辑器专项通过证据。

# 0.8.1

共享客户端改用固定 base64 0.23.1；保留标准编码、严格解码、原始字节分页和既有 API。本版同步锁文件并重新独立打包，插件业务和核心 API 主版本不变。

本版为未发布候选，最终按要求仅推送 main。实现见[接入记录](https://github.com/BgaSol/soDeck/blob/8115fdcd5bed4108021a729da605fbde77afc2af/docs/implementation-base64-opener-adoption.md)；核心与插件继续独立发行，核心包不含业务插件。

包来源：[`0abaf3e8ccc2045e437dac723d898eca87759f6c`](https://github.com/BgaSol/soDeck/commit/0abaf3e8ccc2045e437dac723d898eca87759f6c)；原始独立打包：[Package plugin #42779053034](https://github.com/BgaSol/soDeck/actions/runs/42779053034)；[草稿 440084221](https://github.com/BgaSol/soDeck/releases/tag/untagged-7ac77c37e2cbdf46a73a)，保留原五平台归档与更新清单，共六个附件，未正式发布。

五个原生目标独立构建、解包、包内进程启动与退出通过；ARM64 使用原生程序。最终源码 CI、实际核心候选失败及未执行的新版本包组合/升级范围见[核心候选记录](../../docs/releases/v0.21.1.md)。源码 main 的后续测试和 CI 修正不改变这些归档来源，没有重建或覆盖附件。

# 0.8.0

接入核心 0.17.0 的工作台与 UI v2。文件树可在左右侧栏、中央和独立窗口停靠；编辑页参与分屏和移窗，保留同一文件实例、未保存草稿及编辑位置。文件跟随同工作区最近实际操作的终端，跨窗定位复用已有工具与文件。

逻辑创建、只读候选、冻结同步与激活分开，普通草稿同步不会冻结后续下载和输入。请先升级核心，再升级插件并重启；核心 API 主版本保持 1，没有新增生产依赖。0.7.0 的旧草稿属于已撤销的另一轮整改，不复用其归档。

包来源：[`7a3747e`](https://github.com/BgaSol/soDeck/commit/7a3747e009bf0ee51ec5be5d1ba8c72dc678cf2d)；原始独立打包：[Package plugin #42573192012](https://github.com/BgaSol/soDeck/actions/runs/42573192012)；发行：[files 0.8.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.8.0)，非 Latest。五平台原生包与包内进程生命周期验收通过；修正测试后的源码检查、实际包远程组合、Windows 四插件原生交互以及未验证范围统一见[核心 0.17.0](../../docs/releases/v0.17.0.md)。插件业务源码与原包一致，复用同一份归档。

# 0.6.0

文件树底部显示实际跟随、忙碌、手动浏览、不可用和目录访问失败状态，展开可查看原因并重新定位。终端执行普通命令后，同一路径不会把手动浏览的位置拉回；自动定位仍可被手动导航取消。

支持终端 0.4.0 的自动目录报告，经核心 0.14.0 校验文件系统标记后定位。无法对应或访问失败时保留原位置；旧核心明确提示升级。源码及本轮发布验收统一见[核心版本记录](../../docs/releases/v0.14.0.md)。

包来源：[`b2ee37f`](https://github.com/BgaSol/soDeck/commit/b2ee37f850c53806bc986e5213b7d11810e17033)；原始独立打包：[Package plugin #42516555138](https://github.com/BgaSol/soDeck/actions/runs/42516555138)；发行：[files 0.6.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.6.0)。五平台原生包与实际包远程组合通过，Linux 实际包验证标记匹配及错误标记拒绝；完整源码检查、重试原因和未验证范围见上述核心记录。

# 0.5.0

文件侧栏增加默认开启、可持久保存的“跟随终端”，只跟随同工作区当前活动终端的可靠目录。手动浏览不因同路径报告回跳；关闭跟随、隐藏或目录未知时保留位置，恢复后定位当前有效目标。过期跟随结果不改变选择和滚动，后台采集变化不取消手动定位。

系统状态插件可提供挂载、只读与容量标注；拓扑和容量分别判断过期，未知值不显示为 0。多个来源须选择，容量只与同一来源、同一挂载关联；部分扫描不误报卸载。标注原位更新，窄侧栏可用。

完整联动需核心 0.13.0、终端 0.3.0 与系统状态 0.3.0。旧核心或缺少生产插件时保留原文件功能。UNC、容器与未知文件系统视角不提供位置映射，不新增生产依赖。

本机文件协议、实际 UI、设置、三插件组合通过。五平台原生源码、独立包与实际包 SSH/PTY/文件/网络通过；Linux x86_64 真实目录和挂载容量联动通过。另从草稿下载 Windows 包验证 WebView2 手势、关闭取消、草稿保留与最终释放。

包来源：[`dfdb826b0cedbe07323450692acc21bdc657bfca`](https://github.com/BgaSol/soDeck/commit/dfdb826b0cedbe07323450692acc21bdc657bfca)；原始打包：[Package plugin #42506429286](https://github.com/BgaSol/soDeck/actions/runs/42506429286)；源码：[Check #42506353705](https://github.com/BgaSol/soDeck/actions/runs/42506353705)；实际包：[Verify native remote plugins #42507409785](https://github.com/BgaSol/soDeck/actions/runs/42507409785)；发行：[files 0.5.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-files-v0.5.0)，非 Latest。容器/chroot、UNC 和未知视角映射不支持；设备桌面互操作、netem 与历史升级未重复。

# 0.4.2

加深多巴胺主题的辅助文字，选中文件的大小等信息在黄色背景上达到小字对比度要求。

文件名称字号实际应用于目录树，合法字号与列表密度组合不会裁切文字。上传与上级目录图标更容易区分。

传输任务将成功项收为可展开摘要，冲突、失败和需要核对的结果保持可见，刷新保留冲突选项和焦点。编辑器明确区分服务器当前文件与包含未保存修改的草稿，断线后仍可导出草稿。

# 0.4.1

文件菜单改用短名称和分组，“新建/上传”使用一级子菜单，展开折叠回到目录行。按选择和目标提供操作，空剪贴板与无效来源时粘贴置灰；复制路径不会启用文件粘贴。菜单四边描边完整，小窗口仅内部纵向滚动；左右空间不足的子菜单向上/下展开，避免遮住触发项。

打开后缩窗会重新避让，键盘菜单跟随文件行，右键菜单在来源滚动时关闭。鼠标可跨越翻转后的父子菜单间距；文本菜单在小窗口与对话框内保留选区和可用操作。所需脚本随插件独立打包，使用时无需联网加载。

菜单固定操作目标和选择快照，异步对话框或剪贴板读取期间切换连接会取消旧操作。读取粘贴状态不创建输入或任务。原生本地文件状态依赖核心 `input.revision.hasFiles` 增量；旧核心不猜测菜单可用性，原有显式键盘粘贴及有效远程来源仍可使用。共享 UI 交互通知用于取消过期自动聚焦。

# 0.4.0

新增文件列表和文件编辑器两个独立设置页，支持列表密度、名称字号、目录缩进，以及编辑字体、字号、行高、Tab 宽度和换行显示。三款预置字体离线随包提供，排版变更保留正文和选区。共享三主题滚动条，并在路径输入、编辑器和文本选区提供应用文本菜单；原文件业务右键和传输流程继续有效。组件设置需要核心 0.9.0，请先升级核心，再升级插件并重启。

读取文件正文时按大小和修订核对每个数据块，草稿在读取期间变化会重新读取，避免越界或混合正文。首次读入完成后应用编辑设置并回报，原生包验收等待该回报后才提交保存。

# 0.3.0

增加文件与文件夹的批量上传下载、冲突选择、取消、失败重试和远程创建/改名/删除/复制移动。本地文件剪贴板和原生拖入入口已接入；不实现远程到系统的粘贴或拖出。需要核心 0.8.4 的 `files.operations.v1` / `files.localInputs.v1`。先升级核心，再升级文件插件并重启。原生包与系统桌面互操作的实际验证范围见 [文件管理实施记录](https://github.com/BgaSol/soDeck/blob/8115fdcd5bed4108021a729da605fbde77afc2af/docs/implementation-file-management.md)。

# 0.2.1

跟随核心统一的多巴胺、浅色和深色主题，保持目录树、菜单与状态区域一致。复制文件路径改用核心原生剪贴板桥。请先升级核心至 0.7.0，再升级插件并重启；保留目录树、编辑、草稿、冲突检查和下载流程。

# 0.2.0

恢复旧版紧凑文件侧栏和多巴胺风格。增加多分支目录树、路径定位、独立分页、键盘与右键操作，支持移窗后恢复导航。需要核心 0.6.1 的 files.directoryCursors.v1；保持编辑、草稿、冲突检查和下载流程。

# 0.1.0

真实 SFTP 目录、UTF-8 小文件编辑、版本检查与单文件下载。需要支持 files.v1 的核心。
