# 0.15.1

- 更新终端插件与核心交换消息时使用的 JSON 处理库和文本菜单定位组件。终端快捷键和会话恢复方式保持不变。
- 使用核心 API 2.5，要求核心 2.20.0 或更高版本。更新插件后重启 SoDeck 生效。

正式发布 [终端 0.15.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.15.1)。包来源为 [38c0958](https://github.com/BgaSol/soDeck/commit/38c0958ebbce6acc0cf3cd848599d1624b359218)。[原始打包运行](https://github.com/BgaSol/soDeck/actions/runs/52945486032)在 Windows x86_64 / ARM64、Linux x86_64 / ARM64 和 macOS ARM64 通过原生构建、架构与资源检查、包内程序启动、挂载、释放和退出验收。[同提交检查](https://github.com/BgaSol/soDeck/actions/runs/52945646525)通过五平台插件单测及相关业务回归。包含真实 PTY、Bash 与 Zsh 启动、终端输入和历史阅读回归。

草稿仅保留本版说明，五份程序归档保持原样。以 `--latest=false` 发布，仓库 Latest 保持核心 2.21.1。五份归档和更新清单已匿名下载并核对大小及 SHA-256。未另跑已安装包的远程组合或插件跨版本升级。源码检查重试见[核心记录](../../docs/releases/v2.21.1.md)。

<details>
<summary>五平台实包验收通过，公开附件校验结果</summary>

| 目标或清单 | 字节数 | SHA-256 |
| --- | ---: | --- |
| [plugin-update.json](https://github.com/BgaSol/soDeck/releases/download/plugin-terminal-v0.15.1/plugin-update.json) | 1717 | `285ff3b07678eb787bdb01293b68f34a8b827ef1de565a51bf454188835838f8` |
| [aarch64-apple-darwin](https://github.com/BgaSol/soDeck/releases/download/plugin-terminal-v0.15.1/sodeck-terminal_0.15.1_aarch64-apple-darwin.tar.gz) | 1194472 | `e9b434b6dec6401f9c0c5668e91b72307f925e949a1d8e8ce14ff008cf6732bf` |
| [aarch64-pc-windows-msvc](https://github.com/BgaSol/soDeck/releases/download/plugin-terminal-v0.15.1/sodeck-terminal_0.15.1_aarch64-pc-windows-msvc.zip) | 1194288 | `fb77b14479e324ec7036d988db94bd0ac3cfec9b5833501415a711e597abac9d` |
| [aarch64-unknown-linux-gnu](https://github.com/BgaSol/soDeck/releases/download/plugin-terminal-v0.15.1/sodeck-terminal_0.15.1_aarch64-unknown-linux-gnu.tar.gz) | 1200805 | `028930809b0fc33e0cf234ddb2d191ebc7345457373c3f059c0a82de097346d4` |
| [x86_64-pc-windows-msvc](https://github.com/BgaSol/soDeck/releases/download/plugin-terminal-v0.15.1/sodeck-terminal_0.15.1_x86_64-pc-windows-msvc.zip) | 1231703 | `d15565320e511cd16d327de7a7dc020d0fa67461fd6460467cc4e319f2823dc8` |
| [x86_64-unknown-linux-gnu](https://github.com/BgaSol/soDeck/releases/download/plugin-terminal-v0.15.1/sodeck-terminal_0.15.1_x86_64-unknown-linux-gnu.tar.gz) | 1272861 | `51bc5320bd809acf9bc2a9f785d2331976c35a6105f697a9c9c40339b9e8f76c` |

</details>

# 0.15.0

- 搜索高亮和历史预览按需更新，静止时停止重复查询。取消移窗后继续保存最新输出和阅读位置。
- 使用核心 API 2.5，要求核心 2.20.0 或更高版本。请先更新核心，再更新插件并重启 SoDeck 生效。

2026-12-25 正式发布 [terminal 0.15.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.15.0)。包来源为 [a771f06](https://github.com/BgaSol/soDeck/commit/a771f068a9aa7887701300faf4c46c46cfb445a4)。[独立打包运行](https://github.com/BgaSol/soDeck/actions/runs/51754842788)通过 Windows x86_64 / ARM64、Linux x86_64 / ARM64、macOS ARM64 的原生构建和包内程序启动、资源、生命周期与退出验证。macOS 打包曾因托管机器不足重试。已核对五份归档和更新清单，发布时关闭 Latest。未执行五平台已安装核心与插件的联合升级测试。

# 0.14.0

- 连接配置切换后保留原连接只读输出；新建终端由用户明确发起，原命令不重放。
- 使用 API 2.4 的连接结束约定，要求核心 2.18.0 或更高版本；先更新核心，再更新插件并重启生效。

2026-12-14 已正式发行 [terminal 0.14.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.14.0)，显式使用 `--latest=false`，仓库 Latest 保持核心 2.18.0。包来源 [dbacdd3](https://github.com/BgaSol/soDeck/commit/dbacdd364dfc1ffc4228fb92f3d8f5cd82ca52a2)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/49232234078)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建及包内架构、资源、生命周期、启动/退出全部首次通过。

直接发布同一份草稿归档，仅同步说明和清单 notes；六个公开附件均匿名完整下载，大小/SHA-256、五平台清单与原包一致。[永久附件及原生报告](release-evidence/v0.14.0-assets.json)。[同源源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/49232134629)通过所选检查；本次未重跑升版后实际包的远程组合、正式旧版升级或实体设备专项。未新增生产依赖；Check 实际选择、实现阶段候选及 Windows 深度编辑器剩余专项见[核心版本记录](../../docs/releases/v2.18.0.md)。

# 0.13.0

- 支持简体中文与 English，跟随核心的应用语言，在已打开页面原地切换。
- 本插件的名称、设置、操作反馈与失败说明随独立包携带译文，离线可用；远端内容和用户命名保留原文。
- 使用核心 API 2.3，要求先升级到核心 2.15.0；切换语言不重启插件、不重建连接、任务或编辑草稿。未新增生产依赖。

2026-12-03 已正式发行 [terminal 0.13.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.13.0)，保持非 Latest。包来源 [e84bf68](https://github.com/BgaSol/soDeck/commit/e84bf6803d59e0c846285670cf97575caf33e935)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/47000245453)的五个平台原生构建、包内语言资源/回调、架构、生命周期与启动/退出全部通过。直接发布同一草稿归档，仅更新说明文字和清单 notes；六个附件匿名完整下载的大小/SHA-256及五平台更新清单均一致。[永久附件及原生报告](release-evidence/v0.13.0-assets.json)。

本次[完整源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/47002632201)通过；原包与检查源码的等价范围、初次失败修正和[五平台实际远程组合](https://github.com/BgaSol/soDeck/actions/runs/47003716233)范围统一见[核心版本记录](../../docs/releases/v2.15.0.md)。该远程组合使用本插件的本次原包。

未执行 netem、物理 IME/DPI/读屏、实体 Touch Bar、真实注销登录、正式旧版实际安装升级或全部远端系统组合。

# 0.12.2

- 更新剪贴板 SDK，失焦、隐藏、冻结、移窗及上下文改变后取消迟到操作，避免复制/粘贴误报。
- 终端页面登记后，等取得输入权、首次可见且字体和布局稳定，再以实际字符尺寸创建 PTY；修复 zsh 首屏因默认 PTY 宽度与实际显示宽度不同而留下 `%` 的问题。
- 启动记录由插件进程统一持有；回执丢失、候选页面、重复确认和移窗复用原启动参数及资源，关闭时清理迟到资源。恢复先按检查点或初始尺寸解析，再适配当前布局。
- 字体应用和尺寸测量分离于 SSH resize 队列；保留原始 shell 输出及现有输入、目录集成和历史恢复契约。核心 API 2.2 与 terminal.open.v1 输入不变，未新增生产依赖。

本节随 0.12.2 独立发行，配合核心 2.13.0；本次正式包已完成验收与发布，来源见下文。下列前期候选仅用于历史专项查阅，没有创建或替换当时的正式 Release。当前行为与限制见[终端功能](../../docs/features/terminal.md)，固定来源、包摘要及原生报告见[永久验证证据](release-evidence/startup-validation-2026-12-01.json)。

终端候选来源 [5ab3d1d](https://github.com/BgaSol/soDeck/commit/5ab3d1da5672171a521c4ea1b9171922dd7b7041)，[原始打包与验收](https://github.com/BgaSol/soDeck/actions/runs/46623975715) 的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源、实际包内等待尺寸、单次 PTY 创建、关闭及进程退出全部通过。配套核心候选 [c45f99f](https://github.com/BgaSol/soDeck/commit/c45f99f85b4cfe7ed35ff4d31f200c83b161110e) 的[五平台核心打包/验收](https://github.com/BgaSol/soDeck/actions/runs/46621566855)通过；Linux x86_64 首次 AppImage 打包失败，仅重试失败平台后通过。后续提交仅调整测试、工作流与文档，候选与最终产品代码的等价范围见证据。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/46625515498)固定上述核心、终端原包与文件插件 0.14.1，实际 WebView/SSH/PTY、文件业务、移窗、重开和退出全部通过；[Mac → Mac 系统 zsh 专项](https://github.com/BgaSol/soDeck/actions/runs/46626671017)使用同一份包通过。Windows 本机完整核心测试、生产构建、实际 OpenSSH/WebView 业务，终端 4 项单元/9 项进程测试、250 项脚本、9 种启动场景、输入/阅读/搜索及十万行历史回归通过。Linux 实际 zsh 5.9 的 60/80/120 列首屏按对应尺寸解析通过，80→60 的旧路径保留为可复现负例。

[最终完整源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/46633013963)全部选中任务通过，包含五平台原生源码、Linux 浏览器、真实网络/文件/Docker/MCP 业务，以及 macOS 系统 zsh 首屏采集、渲染和完整隔离 SSH 终端。新增 macOS PTY 测试夹具曾在退出回收阻塞，改为有界排空/回收后通过；Linux ARM64 测试插件曾因乱序回执提前退出，修正夹具并增加回归后通过。其余初次失败及重试保留在永久证据，后续仅清理文档和验证记录。

首次隐藏页面延后到显示时执行远端程序；运行后的隐藏不停止 PTY。未执行 netem、物理 IME/DPI/读屏/触控板或正式旧版实际升级；原始日志不包含任意运行期 resize 的完整时间线。

## 0.12.2 发行验收

包来源 [869a9ca](https://github.com/BgaSol/soDeck/commit/869a9cae6b3f716ecbee250269ffee6cfccf20c7)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/46638403548)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源、包内生命周期与启动/退出全部通过。[同源完整源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/46638382951)通过，范围与重试见[核心记录](../../docs/releases/v2.13.0.md)。

正式发行 [terminal 0.12.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.12.2)直接发布同一份草稿的五个原生归档及更新清单；发布前仅同步 notes，保持非 Latest。六个公开附件均匿名下载验证大小/SHA-256，五平台清单与归档一致，仓库 Latest 保持核心 2.13.0。[永久附件与原生报告](release-evidence/v0.12.2-assets.json)。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/46650265617)使用本次核心、终端、文件与网络原包通过，来源与实际范围见[核心记录](../../docs/releases/v2.13.0.md)。

本轮不执行 netem、正式旧版升级、真实注销登录、物理 IME/DPI/读屏或全部远端系统组合。

# 0.12.1

- 使用当前 API 2.2 SDK，与核心网络故障契约保持一致，既有业务行为沿用。

要求核心 2.12.0 的 API 2.2，先更新核心，再更新所需插件并重启。未新增生产依赖。

包来源 [a73a39d](https://github.com/BgaSol/soDeck/commit/a73a39dcb3ad0f21bca18fc68f99d85d09f0d641)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/45980426848) 的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生归档、架构/资源、包内握手、生命周期和退出全部通过。正式发行 [terminal 0.12.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.12.1) 共六个附件，显式保持非 Latest；发布同一份原程序归档，更新清单仅同步 notes。[永久附件与原生报告](release-evidence/v0.12.1-assets.json)。

[本轮完整源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/45982596258) 通过；包来源、SDK/锁文件及测试夹具修正的等价范围和初次失败记录统一见[核心版本说明](../../docs/releases/v2.12.0.md#验证与发行)。[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/45983071300) 使用该组件本次原包通过，完整输入和结果见[永久组合证据](../../docs/releases/v2.12.0-remote.json)。

未执行 netem、物理 IME/DPI/读屏、真实注销登录、正式旧版实际升级或全部 Docker 远端组合。

# 0.12.0

- 首次确认、目录变化及用户重新激活时发布通用目录；普通同目录提示符及恢复不重复发布。Shell 观察、本地阅读与对外发布分开，保留旧位置投影。

配套核心 2.11.0，终端 0.12.0 与 Docker 0.13.1 独立发布，文件 0.14.0 自行决定是否跟随。先更新核心，再更新所需插件并重启；不新增生产依赖。正式行为见[终端功能](../../docs/features/terminal.md)。

包来源 [562343f](https://github.com/BgaSol/soDeck/commit/562343f7d92e9374adcc86a0cc06a7a41442b4ef)；[原始独立打包](https://github.com/BgaSol/soDeck/actions/runs/45962106727) 的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源、实际包生命周期与退出全部通过。正式发行 [terminal 0.12.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.12.0) 共六个附件，保持非 Latest；直接发布同一份原归档，清单仅同步 notes。[永久附件证据](release-evidence/v0.12.0-assets.json)保存来源、五份包报告、Check 与公开摘要；Windows x86_64 原归档另在本机通过包内启动和退出。

本机终端 Rust、真实 PTY、输入/阅读/搜索/历史与既有基准通过。 [本轮源码与业务验收](../../docs/releases/v2.11.0.md#验证与发行)记录原始 Check 的失败、测试修正、Docker 完成投影修正及最终完整业务通过；包来源与组件实际产品代码一致。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/45963470904)使用本次确切核心、终端、文件包及网络隧道 0.6.2 完成实际 WebView/SSH/PTY/SFTP、移窗、重开和退出；三种 Linux x86_64 新旧终端/文件组合完成基础兼容。[固定输入与报告](../../docs/releases/v2.11.0-remote.json)。旧终端不发布通用目录，新终端继续兼容旧文件位置投影。

未执行物理 IME/DPI/读屏、netem、正式旧版实际升级或全部 Docker 远端组合；Compose 标签不能证明另一机器原目录的身份。

# 0.11.2

- 使用唯一当前 API 2.1 SDK，与核心文件传输契约保持一致，业务行为沿用。

要求核心 2.10.0 的 API 2.1，先升级核心再升级插件并重启。

包来源 [`e2b0a10`](https://github.com/BgaSol/soDeck/commit/e2b0a108941387969c30357ce7a014c8387959f4)；[原始独立打包](https://github.com/BgaSol/soDeck/actions/runs/45951484908) 五平台原生构建与实际包生命周期/退出验证全部通过。[本次来源 Check](https://github.com/BgaSol/soDeck/actions/runs/45951435357) 的 SDK/插件源码与相关普通业务通过。正式发行 [terminal 0.11.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.11.2) 共六个附件，非 Latest；[附件摘要与来源](release-evidence/v0.11.2-assets.json)永久保留。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/45952930618) 使用本轮确切候选包完成远程业务、移窗与退出；[固定输入与报告](../../docs/releases/v2.10.0-remote.json)。

# 0.11.1

- 阅读工具带按位置、状态和动作分组，路径优先；无标记时收起空计数和禁用导航，保留添加入口；有位置时显示紧凑图标导航。
- 正常识别状态显示 Bash/Zsh 等简短名称，原生 details 支持点击与键盘查看完整目录、Shell、编码及限制；保存错误、手动和应用接管状态保留，外部操作或隐藏及时收起说明。
- 阅读命令和吸顶标题不重复；34px 固定标记留白与 64px 预览减少正文占用，窄页保留 40px 预览，无历史时弱化轮廓，保留滚动/键盘与强制颜色回退。
- 保持 PTY、识别模型、目录可信边界、搜索、十万行历史、检查点和移窗语义；不新增依赖或 API。正式行为见[终端功能](../../docs/features/terminal.md)。

包来源为 [`0ef743c7961803275becfcaf88dac191bb5e4937`](https://github.com/BgaSol/soDeck/commit/0ef743c7961803275becfcaf88dac191bb5e4937)；[同源 Check](https://github.com/BgaSol/soDeck/actions/runs/45247153484)、[原始独立打包与包内验收](https://github.com/BgaSol/soDeck/actions/runs/45247261450)均通过。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源和包内程序挂载/释放与退出全部通过。macOS 首次因 GitHub ARM64 hosted runner 容量不足，始终未获得执行机器而取消；仅重跑该验包任务与下游汇总后通过，五份成功原包保持不变。

本机格式/类型、215 项脚本、最终完整核心 UI、三主题 320–1100px 阅读工具带、真实 xterm 输入、搜索/十万行历史与既有基准通过。本机独立 Windows x64 归档与包内生命周期通过；实际 release-build WebView2 搭配隔离回环 SSH，验证三主题、键盘终端信息、手动标记与定位、搜索、窄窗口和模拟 1.5 倍设备缩放，核心与插件干净退出。实际画面：[浅色](release-evidence/v0.11.1/light.png)、[深色](release-evidence/v0.11.1/dark.png)、[多巴胺](release-evidence/v0.11.1/dopamine.png)、[窄窗口与模拟缩放](release-evidence/v0.11.1/narrow-dpi.png)。

发行：[terminal 0.11.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.11.1)，保持非 Latest；[核心 2.2.4](../../docs/releases/v2.2.4.md) 为默认发行入口。直接发布上述原始 run 的同一份草稿，五份程序归档不重建、不覆盖，草稿清单仅同步 notes。[永久证据](release-evidence/v0.11.1-assets.json)保存原始包来源、五份包报告、runner 失败与重试、本机 WebView2 和搜索基准、截图摘要、公开附件下载及标签核对。

插件包内生命周期不代表五平台终端交互界面或原生远程发行包组合均已验证；物理 IME/DPI/指针/触控板/读屏、多屏、Linux/macOS 终端交互界面、历史版本升级和 netem 专项未执行。更新已启用插件后按提示重启生效。

# 0.11.0

- 统一 API 2.0 初始化、PTY 与 exec 请求及页面 SDK，移除旧页面桥和核心能力降级。
- 保留终端创建、阅读恢复、目录跟随、输入和剪贴板；修复双 shell 探测的票据及序号。
- 插件包携带自身 SVG 图标和 SDK 资源，独立分发；需要核心 API 2.0，API 1 核心无法加载。
- 将命令阅读的顶部工具行与底部状态提示合并为紧凑单行工具带；保留目录、阅读命令、识别状态、位置导航和标记操作，不新增生产依赖或核心 API。

发行：[terminal 0.11.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.11.0)，保持非 Latest；核心 2.0.0 为仓库默认入口。包来源 [a36024f240da7ff8fd2eb6412f38b154c4c05963](https://github.com/BgaSol/soDeck/commit/a36024f240da7ff8fd2eb6412f38b154c4c05963)；[原始独立打包](https://github.com/BgaSol/soDeck/actions/runs/45010430915)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源、包内挂载/释放与退出均通过。直接发布同一草稿，六个公开附件匿名下载大小和 SHA-256 全部核对。

[源码及业务检查](https://github.com/BgaSol/soDeck/actions/runs/45010421783)通过；类型/格式、211 项脚本、核心 UI 和六插件回归、本地终端输入/十万行历史、文件编辑、状态图表、三插件协作、真实 SSH/Docker Engine/MCP pipe/PTY 与 1 GiB 上传覆盖受影响链路。核心 2.0.0、终端 0.11.0、文件 0.12.0、网络 0.6.0 的固定原包五平台基础远程/原生剪贴板通过。Windows 深度编辑器自动化在调试端口连接前失败，限制和重放来源见[核心记录](../../docs/releases/v2.0.0.md#发布与验证)。

旧版 0.10.2 → 0.11.0 的[原始五平台升级](https://github.com/BgaSol/soDeck/actions/runs/45013651004)中 Linux 两架构与 macOS 通过；Windows 安装夹具假定临时目录导致安装后找不到程序，修正为明确当前用户安装并核对登记后，[x64](https://github.com/BgaSol/soDeck/actions/runs/45014551567)与[ARM64](https://github.com/BgaSol/soDeck/actions/runs/45014555077)补测通过。五平台确认旧 API 程序不执行、登记/启用意图/设置和数据标记保留，下载后切换到新版本并运行。先升级核心并重启，再更新插件并按提示重启。

[永久证据](release-evidence/v0.11.0-assets.json)保留包来源、五份原包报告、公开附件摘要及逐平台升级来源。netem、物理 IME/DPI/读屏、已认证 Codex CLI、全部远端系统/Engine 组合未执行；深度编辑器等既有专项继续单独维护。

# 0.10.2

- 缩略图承担垂直定位与拖动，隐藏终端正文旁重复的滚动条；保留原生滚动几何、列宽和输入行为。窄页继续使用 40 px 预览。
- 滚动入口与预览生命周期统一同步，暂停、无尺寸或强制颜色模式恢复原生滚动条；预览着色／索引失败仍可按实际终端行数导航。
- 与文件编辑器共用小型纯显示策略，各自管理引擎、拖动、焦点、恢复和释放。无新增生产依赖或核心 API。

实际渲染：[宽页](release-evidence/v0.10.2/light-start.png)、[窄页](release-evidence/v0.10.2/dopamine-320.png)。本机 206 项工程脚本、类型/格式、前端生产构建、文档检查通过；真实 xterm 输入、10 万行历史/搜索/检查点、三主题、窄页、暂停与强制颜色回落、轨道几何不变和索引失败导航通过。Monaco 编辑器的临界宽度、开关、滚轮/键盘/横向滚动、隐藏恢复、选区/撤销/搜索回归通过。Windows OpenSSH 实际终端与文件流程通过。

包来源：[b470cbca127494be2b7920a191720b17d2548c71](https://github.com/BgaSol/soDeck/commit/b470cbca127494be2b7920a191720b17d2548c71)；[同一来源 Check](https://github.com/BgaSol/soDeck/actions/runs/44810513051)一次通过，包含五平台源码、Linux 浏览器、Windows SSH 和选中的业务回归；[原始独立打包与包内验收](https://github.com/BgaSol/soDeck/actions/runs/44810510582)一次通过。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构、资源及包内程序挂载/释放和退出全部通过。

[原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/44811314391)固定核心 1.10.0、本次终端 0.10.2 与文件 0.11.5 原包，未选择网络插件。Windows x86_64/ARM64、Linux x86_64、macOS ARM64 的 PTY、文件读写下载、移窗、重开和退出通过。Linux ARM64 在移窗时出现“目标窗口未就绪”，仅重试该平台与汇总两次仍未通过，[相同固定输入单平台重放](https://github.com/BgaSol/soDeck/actions/runs/44812996698)也失败。[旧版终端 0.10.1／文件 0.11.4 对照](https://github.com/BgaSol/soDeck/actions/runs/44812687021)在同一核心 1.10.0 下复现相同错误，根因未定位；本轮不将 Linux ARM64 远程组合计为通过，待定位范围见[原生专项](../../docs/plans/native-verification.md)。此限制与五平台插件包内启动/退出验收分别记录。

发行：[terminal 0.10.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.10.2)，按用户要求设为仓库 Latest。直接发布原始 run 的同一份草稿归档，程序包未重建或覆盖；草稿更新清单仅同步 notes。六个公开附件均匿名下载验证大小与 SHA-256。固定来源、成功包报告、远程组合失败/重试/旧版对照与下载核验见[永久证据](release-evidence/v0.10.2-assets.json)。更新已启用插件后重启生效。

真实设备 IME、DPI、读屏、触控板、多显示器、极端负载/高密度命令、Windows ARM64 远端 PowerShell 和正式旧版在线升级专项未执行；netem 未运行。当前行为见[终端功能](../../docs/features/terminal.md)，剩余性能和设备范围继续由既有专项计划维护。

# 0.10.1

- 阅读界面重新对齐已确认原型：目录与导航分组、独立标记留白、线框状态图标、长输出吸顶和底部阅读提示；修复标记丢失按钮样式而显示原生边框的问题。
- 移除遮挡正文的“阅读选项”弹层。阅读模式、吸顶和淡底沿用终端设置；当前终端的回车辅助与清理输入标记归入现有右键菜单，操作后焦点返回终端。
- 命令行右侧只在空白足够时显示真实执行状态，不覆盖输出、不补造耗时；目录未知时不猜测路径。无新增生产依赖或核心 API。

本机真实 xterm 已补充标记样式、独立留白、结果避让、无选项弹层、回车辅助菜单、输入焦点与模式关闭回归。保留实际渲染：[命令起点](release-evidence/v0.10.1/light-start.png)、[长输出吸顶](release-evidence/v0.10.1/light-sticky.png)、[深色](release-evidence/v0.10.1/dark-start.png)、[窄页](release-evidence/v0.10.1/dopamine-320.png)、[短命令与失败](release-evidence/v0.10.1/short-and-error.png)。输入、10 万行历史/搜索/检查点恢复、Windows OpenSSH 实际 PTY/多页/移窗与重挂载、205 项工程脚本、类型/格式、生产构建和文档检查通过。

包来源：[cacb091283d4c378f2d1c7b67b8f454dbf170744](https://github.com/BgaSol/soDeck/commit/cacb091283d4c378f2d1c7b67b8f454dbf170744)；[同一来源 Check](https://github.com/BgaSol/soDeck/actions/runs/44796810329)；[原始独立打包与包内验收](https://github.com/BgaSol/soDeck/actions/runs/44796806411)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构、资源、包内进程挂载/释放与退出全部通过。本轮打包无重试；Check 首次在未改动的 Docker 日志滚动用例发生断言失败，本机完整 Docker UI 复核通过，仅重跑失败业务任务及汇总后全部通过，其余已通过任务保留。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/44797692543)通过，固定核心 1.10.0、本次终端 0.10.1 原包与文件 0.11.4，验证原生 WebView/Channel、PTY、文件读写下载、移窗、重开和退出；未选择网络插件。

发行：[terminal 0.10.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.10.1)，按用户要求设为仓库 Latest。直接发布原始 run 的同一份草稿归档，五份程序附件没有重建或覆盖；草稿更新清单只同步 notes。六个公开附件均匿名下载验证大小与 SHA-256，固定来源、包报告、原生组合、重试及下载核验见[永久发行证据](release-evidence/v0.10.1-assets.json)。更新已启用插件后重启生效。

真实设备 IME、DPI、多显示器、读屏、触控板、Windows ARM64 远端 PowerShell、极端负载/高密度命令和正式旧版在线升级专项未执行；netem 未运行，不计为通过。当前行为见[终端功能](../../docs/features/terminal.md)，长期未完成专项继续保留在[终端历史计划](../../docs/plans/terminal-history.md)。

# 0.10.0

- 新增命令起点、显示范围线、长输出吸顶、上一处/下一处和预览刻度；导航保持原输入、选区和搜索，复制内容不包含装饰。
- 所有环境提供手动阅读书签，未集成环境可主动开启只记录位置的回车辅助；CMD 保持原 shell，备用屏幕暂停标记。Bash 4+/Zsh 与 Windows PowerShell 5.1/7 按实际 hook 能力增强，缺失结果不推断成功。
- 阅读模型与搜索共用缓冲区观察，状态随既有显示检查点恢复；未回显输入不进入标题，实时输出不能加载检查点中的阅读状态。未新增生产依赖或核心 API。

包来源：[4b0d36f33269c62d670e4bc7bbf23acdb35e5e94](https://github.com/BgaSol/soDeck/commit/4b0d36f33269c62d670e4bc7bbf23acdb35e5e94)；[同一来源完整 Check](https://github.com/BgaSol/soDeck/actions/runs/44787161252)；[原始五平台独立打包及包内验收](https://github.com/BgaSol/soDeck/actions/runs/44787220969)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构、资源、包内进程挂载/释放与退出均通过。macOS 首次未获得 hosted runner，仅重跑该平台及下游验收/汇总，四个平台原包保留；Check 首次额外覆盖的 Docker UI 超时，只重跑失败业务及汇总后通过。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/44791902385)固定核心 1.10.0、终端 0.10.0 本次原包与文件 0.11.4，通过原生 WebView/Channel、PTY、文件读写下载、移窗、重开和退出；本轮未选择网络插件。Linux 两平台首次移回主窗口时目标就绪超时，仅重跑失败 Linux 验收和汇总后通过，其他三平台结果与全部输入保留。

本机格式/类型、198 项工程脚本、核心测试和前端生产构建通过。终端输入、完整历史/搜索/快照及新增阅读回归覆盖真实 xterm 标题/吸顶/定位、手动标记、回车辅助发送失败、无回显输入、备用屏幕、三主题、320px、10 万行淘汰、清历史和重挂载；Windows OpenSSH 实际 PTY/移窗与重开、Linux 容器 Bash 标量/数组及 Zsh 的真实 PTY 通过。Windows PowerShell 5.1.26100.9818 与 PowerShell 7.6.9 另通过真实 hook 和隔离 OpenSSH/PSReadLine 回车、成功/未知结果及绝对程序路径专项。

发行：[terminal 0.10.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.10.0)，按用户要求设为仓库 Latest。直接发布原始 run 的五份程序附件，不重建或改写程序包；草稿更新清单只同步 notes，说明与 Release 一致。六个正式附件均匿名下载验证大小与 SHA-256，来源、原生报告、原始包/验证运行及公开下载结果见[永久发行证据](release-evidence/v0.10.0-assets.json)。此前未发布的候选已取消/丢弃，不计为本次包来源。

真实系统 IME、DPI、多显示器、读屏、触控板、Windows ARM64 远端 PowerShell、极端负载/高密度命令和正式旧版在线升级专项未执行，不计为通过；netem 未运行。当前行为和回落见[终端功能](../../docs/features/terminal.md)，剩余专项保留在[终端历史计划](../../docs/plans/terminal-history.md)。插件升级在重启后生效，不要求同步升级核心。

# 0.9.3

- 搜索计数、结果更新和结束提示保持稳定；修复浮层中途退出及隐藏后迟到动效，保留搜索、输入和历史身份。
- 复用现有 DOM、CSS 与 WAAPI，未新增生产依赖或核心 API。

包来源：[d88a62f05a841cde078dfa38e8f6ebb55303b7a5](https://github.com/BgaSol/soDeck/commit/d88a62f05a841cde078dfa38e8f6ebb55303b7a5)；[来源完整 Check](https://github.com/BgaSol/soDeck/actions/runs/43914640450)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/43914657291)。同一最终提交完整 Check（all，不含 netem）通过，覆盖五平台核心/插件源码、工程脚本、Linux 浏览器、Windows 桌面及 SSH、真实 SFTP/PTY、网络、系统状态、Docker 和组件通信。

Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生独立归档、架构/资源及包内程序握手、生命周期与退出通过。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/43921785675)通过。固定使用本次原始核心 1.3.3、终端 0.9.3、文件 0.11.4、网络 0.4.6 包，验证原生 WebView/Channel 下的 PTY、文件读写/下载、网络转发、移窗、重开与退出；入口不包含系统状态或 Docker。

发行：[terminal 0.9.3](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.9.3)，非仓库 Latest。发布原始 run 的同一草稿归档，不重建或覆盖正式版本程序包；更新清单 notes 与 Release 说明一致。[永久发行证据](https://github.com/BgaSol/soDeck/blob/main/plugins/terminal/release-evidence/v0.9.3-assets.json)保留来源、原生报告、附件摘要和匿名公开下载核验。

netem、正式旧版到本版的线上升级、原生文件剪贴板/默认应用/深度编辑器专项，以及新增真实 IME、DPI、读屏、触控板和多屏设备验证未执行。浏览器中间帧与原生业务通过不等于五平台人工逐帧体验验收。 原生远程组合的 macOS ARM64 首次因 GitHub hosted Runner 容量不足未启动，仅重试该平台及后续汇总，四个成功平台与固定包输入保留；重试记录见发行证据。

# 0.9.1

- 搜索条进入与退出、搜索结果和终端结束提示有短暂反馈，正文、光标和历史高亮保持原位置。隐藏或移交页面停止动效；重复请求待确认状态不重播。
- 统一控件和浮层节奏，减少动态效果与隐藏页面停止效果，未新增生产依赖。

包来源：[33f001452488c7d57f8014a98fee587599a46478](https://github.com/BgaSol/soDeck/commit/33f001452488c7d57f8014a98fee587599a46478)；[来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43847374906)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/43847489873)。

Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生归档、架构/资源、包内程序握手、生命周期与退出均通过；来源 Check 的五平台源码及相关业务和 UI 回归通过。

[五平台原生远程组合](https://github.com/BgaSol/soDeck/actions/runs/43851035246)通过。固定使用原始核心 1.3.0、终端 0.9.1、文件 0.11.2、网络 0.4.4 包，验证原生 WebView/Channel 下的 PTY、文件读写/下载、网络转发、移窗、重开与退出。该入口不包含系统状态或 Docker。

发行：[terminal 0.9.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.9.1)。使用上述原始 run 的同一草稿归档，不重建或覆盖正式版本的程序包；更新清单的 notes 与 Release 说明保持一致。永久来源、原生报告、附件摘要和公开下载核验见[发行证据](release-evidence/v0.9.1-assets.json)。

netem、旧版到本版的线上升级、原生文件剪贴板/默认应用/深度编辑器专项，以及新增真实 IME、DPI、读屏、触控板、多屏设备验证未执行，不计为通过。

# 0.9.0

- 默认创建、新建和重开统一接入 terminal.open.v1；命令处理者随进程运行，不依赖 iframe。回执丢失保留原票据查询，不自动重建页面；支持旧核心时沿用原协议。

未新增生产依赖。新命令能力由核心 0.24.0 提供；缺少 commands.v1 的兼容核心继续沿用旧协议。本版独立发行，启用中的升级在重启后生效。

包来源：[36a0dc5f26830659264fc8ce3f357f9088ac3b9f](https://github.com/BgaSol/soDeck/commit/36a0dc5f26830659264fc8ce3f357f9088ac3b9f)；原始独立打包与验收：[43415172474](https://github.com/BgaSol/soDeck/actions/runs/43415172474)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生归档的摘要、架构、UI/字体资源、命令握手、视图创建/释放和退出全部通过。[来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43415020177) 的五平台源码和相关真实终端、组件通信回归通过。

[新核心 0.24.0 组合](https://github.com/BgaSol/soDeck/actions/runs/43418488124)与[旧核心 0.23.11 组合](https://github.com/BgaSol/soDeck/actions/runs/43415857999)均固定本次终端原包及 files 0.11.1、network-proxy 0.4.3，在五平台通过原生工作台、SSH/PTY、文件、网络、移窗、重开及退出。旧核心组合实际验证原协议兼容路径。

发行：[terminal 0.9.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.9.0)，非 Latest。六个附件沿用原始 run；发布前仅同步说明与更新清单 notes，五份程序归档字节不变。来源、摘要和组合输入保留在[本轮附件记录](../../docs/releases/v0.24.0-assets.json)。未重复正式版安装升级、生产服务器或真实系统 IME/DPI/设备专项。

# 0.8.5

- 修复查找完成后高亮闪烁：取消无变化的定时请求，分批高亮完整后一次显示；后台输出保留仍有效的历史高亮，文字、视口或尺寸变化后更新画面。
- 搜索输入和按钮使用独立行，计数与后台更新提示不会挤动输入。隐藏、冻结和旧回包停止绘制、导航与自动保存；恢复、取消移窗和检查点失败后重新查询，移窗保留最新搜索草稿。

行为和限制统一见[终端功能](../../docs/features/terminal.md)。核心 API、UI 元数据和匹配规则保持兼容，未新增生产依赖；本版独立发行，启用中的插件升级在重启后生效。

2026-11-13 本机验证：类型/格式、151 项工程脚本、终端输入、完整历史入口、真实 OpenSSH/PTY 与三插件联动通过。实际 xterm/Worker 回归覆盖静止 3 秒无透明高亮帧或周期请求、无关输出时输入宽度/节点/焦点稳定、完整批次、旧/隐藏/冻结回包、恢复、草稿、检查点失败及索引重试，并保留 10 万行、Unicode、IME 组合事件、软换行、重排、三主题和窄页测试。

Windows x86_64 本机归档通过架构、资源、初始化、挂载、释放和退出验证，真实 SSH/联动测试使用同一份终端包。另用核心 0.23.9 的本机构建目录程序与该包运行原生 WebView2 157.0.4341.46：静止 3.1 秒采样 190 帧，透明高亮帧和输入宽度变化均为 0；标签隐藏/恢复、移出/返回独立窗口保留查询，返回后的原 PTY 可继续输入，核心正常退出。这不是核心安装包验收。

上述本机验证使用版本调整前的开发包，基线为 `97d6e8cf9e2043057ae4bf36822a03c634ed8d10` 加本次搜索修复，不是正式 0.8.4 的附件；正式候选重新绑定以下确定的版本与源码。

包来源：[03f9c2bcf70e1a97916ef63db411d280a0cd2010](https://github.com/BgaSol/soDeck/commit/03f9c2bcf70e1a97916ef63db411d280a0cd2010)；原始独立打包与验收：[43331154991](https://github.com/BgaSol/soDeck/actions/runs/43331154991)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生构建及实际归档的架构、摘要、字体与 UI 资源、初始化、视图创建/释放、资源清理和退出全部一次通过。下载原始归档和验收报告再次绑定来源、版本与 SHA-256；不是仅完成交叉编译。

[来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43331133219) 全部选中检查通过：五平台终端源码测试、格式/类型与 151 项脚本、浏览器搜索/输入/历史回归，以及 Linux x86_64 的真实 OpenSSH/PTY、Bash/Zsh 和三插件通信。Windows desktop 与 netem 未选中，记为 skipped。

发行：[terminal 0.8.5](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.8.5)，按用户要求标为 Latest。六个附件沿用上述原始 run；发布前更新说明和更新清单的验证记录，五份程序归档字节保持不变，清单的五平台地址与归档 SHA-256 核对通过。不覆盖已发行的 0.8.4 附件；核心版本和组件更新发现规则保持原状。

本机性能样本使用 Windows x86_64、Core Ultra 5 250K Plus、Node 24.22.0 与 Chromium 158.0.8127.18。实际 UI 的 100 个不同查询、100031 行/102 列，输入到完成计数 P95 为稀有 89.7 ms、无命中 95.8 ms、常见 95.0 ms、短查询 96.0 ms，包含输入合并。独立 Node 索引样本为 100000 行/120 列、11360000 文本字节，附加堆 62374592 字节、ArrayBuffer 200064 字节；这些数字不包含 xterm、准备画布、核心或完整进程内存。冻结快照回归通过，最大生成片段 10.5 ms，快照共 8093254 字节。不同夹具不能合并为端到端内存或性能保证。

尚未执行其余四平台的本次原生 WebView 搜索界面专项、正式包远程组合、历史版本升级、真实系统 IME/DPI/设备专项，以及 1/5 MiB/s、超宽/巨型逻辑行、逐字 true color 和四终端并行压力。剩余范围保留在[终端历史计划](../../docs/plans/terminal-history.md)，浏览器及包生命周期通过不代表这些目标通过。

# 0.8.4

- 插件客户端使用标准库有界逐行读取，保留超长控制帧立即退出，Interrupted 自动重试；终端业务和持久状态保持原有契约。

未新增或升级生产依赖，核心 API 与 RPC 字段保持兼容。

包来源：[90d49f4c7ef509f89025696a71ddddebfec99d51](https://github.com/BgaSol/soDeck/commit/90d49f4c7ef509f89025696a71ddddebfec99d51)；原始独立打包与验收：[43083454023](https://github.com/BgaSol/soDeck/actions/runs/43083454023)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生归档的架构、摘要、资源、初始化、视图创建/释放与退出全部一次通过。

[来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43083351828) 的五平台源码、PTY/Bash/Zsh、终端界面、输入与历史回归通过。[原包组合](https://github.com/BgaSol/soDeck/actions/runs/43088114019) 配合核心 0.23.5、files 0.10.3、network-proxy 0.4.2 在五平台通过远程流程与重开；组合脚本来自仅增加诊断的 330dc90，程序来源仍为上述提交。

发行：[terminal 0.8.4](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.8.4)，非 Latest。六个附件沿用原始 run，发布前只同步说明与更新清单的验收记录，五份程序归档字节保持不变。未执行本版历史版本升级、netem、生产服务器或真实系统键盘/IME/DPI/Wayland 专项。

# 0.8.3

- 全选使用 Windows/Linux Ctrl+A、macOS Cmd+A；查找使用 Windows/Linux Ctrl+F、macOS Cmd+F。两项快捷键无需 Shift，在本地处理，菜单显示对应提示。
- 启用中的插件升级在重启后生效；核心独立发行，不需要与本插件同步升级。

包来源：[c9e01423c43131e38172141dbde7ff0ec9ae692b](https://github.com/BgaSol/soDeck/commit/c9e01423c43131e38172141dbde7ff0ec9ae692b)；原始打包与独立验收：[42930260373](https://github.com/BgaSol/soDeck/actions/runs/42930260373)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五个平台的原生归档均一次通过资源、初始化、视图生命周期和退出验收。

[包来源提交 Check](https://github.com/BgaSol/soDeck/actions/runs/42930211841) 全部通过，包含五平台核心/终端源码，以及相关浏览器、终端输入、历史与普通 OpenSSH/PTY 业务回归；本地真实 xterm 的 Windows/Linux/macOS 平台快捷键分支验证通过。原生系统键盘、IME/DPI/Wayland、旧版升级、原生实际包远程组合和 netem 本次未验证。

发行：[terminal 0.8.3](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.8.3)，非 Latest。正式六个附件保留原始归档，插件更新清单的五平台 URL 与归档 SHA-256 核对通过。

# 0.8.2

- 构建与实际归档验收分任务执行，失败复验保留原包。
- 原生归档统一检查资源、初始化、视图生命周期和退出；发布前绑定来源与摘要，拒绝覆盖不同内容的同版本附件。
- 插件 API 与在线更新协议保持兼容。

包来源：[a52157346409d4457c4b00b5bbd3364df86df36c](https://github.com/BgaSol/soDeck/commit/a52157346409d4457c4b00b5bbd3364df86df36c)；原始打包与验收：[42914249356](https://github.com/BgaSol/soDeck/actions/runs/42914249356)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 全部原生构建，最终归档的摘要、资源、初始化、视图释放和退出通过；上传与验收独立执行。

[来源提交 Check](https://github.com/BgaSol/soDeck/actions/runs/42914202961) 全部通过，包含五平台核心/插件/共享客户端源码测试及相关浏览器、SSH/SFTP、终端、网络、Docker、通信回归。首次草稿索引延迟导致收尾失败，重跑 release 成功，未重编译或覆盖包。

发行：[terminal 0.8.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.8.2)，非 Latest。[真实正式版升级 0.8.1 → 0.8.2](https://github.com/BgaSol/soDeck/actions/runs/42919794542) 五平台通过，宿主固定为核心 0.23.1，验证下载校验、升级前原进程保留、重启激活及设置/服务器资料保留。没有将源码或包生命周期测试算作生产服务器、真实 IME/DPI/Wayland 或所有设备兼容验收。

[正式包组合](https://github.com/BgaSol/soDeck/actions/runs/42919779115) 与核心 0.23.1、terminal 0.8.2、files 0.10.1、network-proxy 0.4.1 在五平台通过 SSH/PTY/SFTP、网络、工作台与重开；系统桌面测试的具体范围及 macOS 默认关联收据跳过见[核心记录](../../docs/releases/v0.23.1.md)。

# 0.8.1

预览阅读框改为透明底、细轮廓和窄位置标记，保留底下的彩色内容与搜索分布；悬停、拖动及键盘聚焦提供清晰的边缘提示。

搜索条输入框和按钮统一高度，文字、图标与计数居中对齐；窄分屏保持方形点击区域，极窄窗口中的按钮均匀排列。

本版独立发行，启用中的插件升级在重启后生效。

包来源：[`fcf4f44`](https://github.com/BgaSol/soDeck/commit/fcf4f446d0e588c16da2187473c2c22a63d31f7c)；原始独立打包：[Package plugin #42883692933](https://github.com/BgaSol/soDeck/actions/runs/42883692933)；发行：[terminal 0.8.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.8.1)，本插件最新正式版本。五平台均为原生产物，下载原五份归档并核对 SHA-256、更新清单、包内版本、UI 入口及架构，直接发布同一草稿的六个附件。[Check #42885519869](https://github.com/BgaSol/soDeck/actions/runs/42885519869) 与 [Docker 补测 #42887442456](https://github.com/BgaSol/soDeck/actions/runs/42887442456) 对相同产品源码的五平台 Rust 及相关普通业务复验通过，后续仅修正测试，插件程序未改变。

[Verify native remote plugins #42885589898](https://github.com/BgaSol/soDeck/actions/runs/42885589898) 配合核心 0.23.0、终端 0.8.1、文件 0.10.0 和网络隧道 0.4.0，完成五平台实际包的启动、对应远程业务、移窗、重开及退出。未重复历史版本在线升级、netem、生产服务器或 IME/DPI 等深度原生专项。

发布标签触发的[重复打包 #42888169182](https://github.com/BgaSol/soDeck/actions/runs/42888169182) 已取消，不是发行来源；原六个附件的 ID、大小与摘要保持不变。

# 0.8.0

当前终端保留 10 万行滚动历史，新增浮动子串搜索、大小写开关、命中计数/前后定位和常驻彩色预览。独立 Worker 维护索引与每行计数，支持 Unicode 与软换行；移窗恢复查询和有效的当前命中，退出页仍可查找。

依赖核心新增 `terminal.history.v1`，以临时恢复日志、分片冻结检查点和独立 UI 元数据支持大历史。需要核心 0.22.1；没有新增生产依赖。本机验证、性能数字及原生专项边界统一见[实施记录](https://github.com/BgaSol/soDeck/blob/8115fdcd5bed4108021a729da605fbde77afc2af/docs/implementation-terminal-search.md)。

包来源：[`febdd109cb56ec13836dd954d219f9dfcd3e0f5f`](https://github.com/BgaSol/soDeck/commit/febdd109cb56ec13836dd954d219f9dfcd3e0f5f)；原始独立打包：[Package plugin #42807888458](https://github.com/BgaSol/soDeck/actions/runs/42807888458)；同一提交的源码与业务：[Check #42807748154](https://github.com/BgaSol/soDeck/actions/runs/42807748154)；正式发行：[terminal 0.8.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.8.0)，非 Latest。

五平台均使用原生产物，独立包的启动、生命周期和退出通过。实际包配合核心 0.22.1、文件 0.9.0 与网络隧道 0.3.1，在 [Verify native remote plugins #42814180548，attempt 2](https://github.com/BgaSol/soDeck/actions/runs/42814180548/attempts/2) 完成五平台 PTY/原生显示、移窗、重开和退出；首次输入解析失败未启动业务。另下载原五份归档，核对 SHA-256、清单、更新地址和原生二进制架构，直接发布原六个附件。系统 IME/DPI、多屏、四终端压力和深度搜索的原生专项未执行，不把基本包验收外推为这些专项通过。

正式发布时 GitHub 创建插件标签，触发的[重复打包 #42817936348](https://github.com/BgaSol/soDeck/actions/runs/42817936348) 已取消；不是发行来源。正式六个附件的 ID、大小与摘要、公开更新清单仍与原始草稿一致；配套核心 0.22.1 为仓库 Latest。

## 0.8.0 本机性能样本

硬件：Intel Core Ultra 5 250K Plus，Windows x86_64；Node v24.22.0，Playwright Chromium 158.0.8127.18。报告保存在本机 `artifacts/terminal-history/`，均由测试脚本重生成。不同宿主、系统 WebView 与并行负载需重新测量。

`search.json`：10 万行、11,360,000 UTF-8 文本字节，按 120 列预算生成，100 个不同关键词；直接使用正式扫描器测完整计数，包含协作式让出任务，不含 UI 合并、终端网格或真实 Worker 传输。颜色摘要包含普通色和稀疏强调色。

| 查询类别 | 本次 P95 |
| --- | --- |
| 稀疏命中 | 134.1 ms |
| 无命中 | 116.7 ms |
| 密集重复子串 | 136.2 ms |
| 单字符 | 137.1 ms |

行补丁/颜色块初建约 36.2 ms。GC 后新增 JS 堆约 62.2 MB、外部 ArrayBuffer 约 0.2 MB，合计约 **59.5 MiB**。这是扫描器及文本/摘要样本的附加内存，不是整个终端、Worker 进程、核心或移窗峰值。

`ui-search.json`：102 列、100,031 个保留屏幕行，主要是短 heartbeat 行，100 个不同查询。输入事件到最终计数/有效当前序号，包括约 60 ms 合并与真实 Worker 消息：稀疏/无命中/常见片段/单字符 P95 分别约 **96.8 / 95.7 / 100.9 / 101.1 ms**。没有逐帧测量高亮完成、键盘输入响应或原生 WebView；短行结果不能代替更长文本负载。

`serialization.json`：120 列、100,024 保留行，中文/emoji/颜色/软换行约 7.94 MB 官方序列化内容。同步完整序列化约 328 ms；分片冻结快照约 549 ms，单次 iterator.next 等待最大约 17.2 ms，过程中另写入 159,200 行。恢复后的文字、颜色模式、宽度、样式、软换行、光标与官方完整序列化一致；小样本同时覆盖备用屏幕、终端模式与彩色空单元格。

上述数字支持第一版直接扫描的选择；没有启用 Bloom 过滤、通用倒排索引或额外搜索 addon。不是所有查询都能常数时间完成，也未据此宣布所有设计目标通过。

# 0.7.3

共享客户端改用固定 base64 0.23.1；保留标准编码、严格解码、原始字节分页和既有 API。本版同步锁文件并重新独立打包，插件业务和核心 API 主版本不变。

本版为未发布候选，最终按要求仅推送 main。实现见[接入记录](https://github.com/BgaSol/soDeck/blob/8115fdcd5bed4108021a729da605fbde77afc2af/docs/implementation-base64-opener-adoption.md)；核心与插件继续独立发行，核心包不含业务插件。

包来源：[`0abaf3e8ccc2045e437dac723d898eca87759f6c`](https://github.com/BgaSol/soDeck/commit/0abaf3e8ccc2045e437dac723d898eca87759f6c)；原始独立打包：[Package plugin #42779045378](https://github.com/BgaSol/soDeck/actions/runs/42779045378)；[草稿 440083889](https://github.com/BgaSol/soDeck/releases/tag/untagged-2f48279889d5db0c3017)，保留原五平台归档与更新清单，共六个附件，未正式发布。

五个原生目标独立构建、解包、包内进程启动与退出通过；ARM64 使用原生程序。最终源码 CI、实际核心候选失败及未执行的新版本包组合/升级范围见[核心候选记录](../../docs/releases/v0.21.1.md)。源码 main 的后续测试和 CI 修正不改变这些归档来源，没有重建或覆盖附件。

# 0.7.2

清单取消侧边固定与定位入口推荐。终端仍是中央多实例页面，保留默认“新建终端”行为、自动首开、分屏、移窗及原 PTY 生命周期；没有提高核心 API/UI 主版本或修改业务实现。新版核心也会忽略旧终端清单的侧边定位字段。

本轮代码与本机验证见[工具停靠实施记录](https://github.com/BgaSol/soDeck/blob/8115fdcd5bed4108021a729da605fbde77afc2af/docs/implementation-tool-docking.md)。本版独立打包，配合核心 0.21.0；终端仍负责 PTY 与自身界面，位置、排序和持久化由核心管理。

包来源：[`066df9ec5ed6a0d7fea9c4a4d41e25472995d32e`](https://github.com/BgaSol/soDeck/commit/066df9ec5ed6a0d7fea9c4a4d41e25472995d32e)；原始独立打包：[Package plugin #42763703046](https://github.com/BgaSol/soDeck/actions/runs/42763703046)；源码检查：[Check #42763617373](https://github.com/BgaSol/soDeck/actions/runs/42763617373)；五平台实际包：[Verify native remote plugins #42764368478](https://github.com/BgaSol/soDeck/actions/runs/42764368478)。

五目标均使用原生产物，独立归档的包内程序启动与退出全部通过。实际包验收配合核心 0.21.0、既有正式文件 0.8.0 和网络隧道 0.3.0，验证真实终端输入输出、显示恢复、原生窗口接续、资料重开与正常退出，五平台全部通过。另下载原始五份归档，核对 0.7.2 清单取消侧边推荐、原生架构、GitHub 草稿摘要及更新清单；直接发布同一份六个附件。

多屏混合 DPI、用户业务服务器、netem 和历史版本升级未在本轮专项中验证，完整范围见[核心 0.21.0](../../docs/releases/v0.21.0.md)。

Windows 旧工作台测试未等待异步布局完成导致 CI 断言失败；仅修正测试等待和 CI 镜像配置后的 [Check #42766195900](https://github.com/BgaSol/soDeck/actions/runs/42766195900) 完整 Windows UI、公共检查、五平台原生源码和 Linux 真实业务全部通过。插件及核心产品代码与上述原始包来源保持一致。

正式发行：[terminal 0.7.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.7.2)，保持非 Latest；本轮仓库 Latest 为配套[核心 0.21.0](https://github.com/BgaSol/soDeck/releases/tag/v0.21.0)。

发布后核对标签源码、六个附件与公开更新清单，附件 ID、大小与 SHA-256 保持原始草稿一致。GitHub 补建版本标签触发的[额外打包 #42768600594](https://github.com/BgaSol/soDeck/actions/runs/42768600594) 已取消，不计为发行来源。

# 0.7.1

终端首次打开前先应用宿主主题，滚动视口的初始背景也跟随主题，消除每次打开时默认黑色背景形成的短暂矩形。保留原 PTY、输入与显示恢复流程，没有新增依赖。

Windows x86_64 类型/格式检查、95 项脚本回归、真实 xterm 三主题延迟挂载与输入回归、实际包 OpenSSH 多页/重挂载/跨窗接续通过。[本次源码 Check #42752536107](https://github.com/BgaSol/soDeck/actions/runs/42752536107) 的五平台终端源码、公共检查、Linux 终端及组件协作全部通过；完整 Windows desktop 和 netem 按改动范围跳过。

包来源：[`2c0d37190868c2961b489f7552bf3973c779f4d0`](https://github.com/BgaSol/soDeck/commit/2c0d37190868c2961b489f7552bf3973c779f4d0)；原始独立打包：[Package plugin #42752591628](https://github.com/BgaSol/soDeck/actions/runs/42752591628)；发行：[terminal 0.7.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.7.1)，按本次要求设为 GitHub Latest。

五目标均使用原生包；[实际包验收 #42753141416](https://github.com/BgaSol/soDeck/actions/runs/42753141416) 配合既有核心 0.20.1、文件 0.8.0，验证真实终端输入输出、显示恢复、原生窗口接续、资料重开和正常退出，五平台全部通过。本机下载原始五份归档，核对包内 0.7.1 版本及启动修复、原生架构、GitHub 草稿摘要和更新清单，沿用同一份附件，不重复打包。

正式发布草稿后 GitHub 补建版本标签触发的[额外打包 #42753954350](https://github.com/BgaSol/soDeck/actions/runs/42753954350) 已取消，不计为发行来源。发布后核对 Latest、标签源码、六个附件和最终更新清单；五份包附件 ID 与 SHA-256 保持原始草稿一致。

网络插件、原生 WebView 人工闪烁观察、多屏/DPI、用户业务服务器、netem 和历史版本升级不在本次专项范围。

# 0.7.0

接入核心 0.17.0 的工作台与 UI v2。终端页面参与嵌套分屏、移组、单页或整组拆窗和返回来源；跨窗复用原 PTY，接续输出与输入草稿，候选恢复完成后才接管输入和远程尺寸。共享目录状态跟随最近实际操作的终端。

逻辑创建、界面读取、冻结同步和激活分开；普通同步继续允许输入，迁移取消后恢复输入。请先升级核心，再升级插件并重启；核心 API 主版本保持 1，没有新增生产依赖。

包来源：[`7a3747e`](https://github.com/BgaSol/soDeck/commit/7a3747e009bf0ee51ec5be5d1ba8c72dc678cf2d)；原始独立打包：[Package plugin #42573183178](https://github.com/BgaSol/soDeck/actions/runs/42573183178)；发行：[terminal 0.7.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.7.0)，非 Latest。五平台原生包与包内进程生命周期验收通过；修正测试后的源码检查、实际包远程组合、Windows 四插件原生交互以及未验证范围统一见[核心 0.17.0](../../docs/releases/v0.17.0.md)。插件业务源码与原包一致，复用同一份归档。

# 0.6.0

通过清单声明默认“新建终端”行为，由终端插件处理事件并主动申请页面。创建参数支持标题、登录 shell 或指定命令、目录集成策略；指定命令只使用通用 PTY 启动能力，不探测主机 shell、不注入目录脚本。命令退出后“重新打开终端”沿用原配置，创建新页面和 PTY。

同 viewId 的首次挂载只初始化一次，重挂载复用原 PTY，失败不自动重复启动；释放时清理迟到的 PTY。off 模式忽略主机目录报告，避免容器路径带动主机文件侧栏。默认行为需要核心 0.16.0；保留旧核心页面入口与旧清单字段，API 主版本仍为 1，没有新增生产依赖。

源码、原始打包运行、正式发行与本次验证范围统一见[核心 0.16.0](../../docs/releases/v0.16.0.md)。0.5.0 的旧草稿属于已撤销的另一轮整改，本次不复用其归档。

包来源：[`c022271`](https://github.com/BgaSol/soDeck/commit/c02227168791dd2cef4b959474dc5cd8873b17ad)；原始独立打包：[Package plugin #42552644774](https://github.com/BgaSol/soDeck/actions/runs/42552644774)；发行：[terminal 0.6.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.6.0)，非 Latest。五平台原生源码、独立包、实际包远程组合通过；macOS 首次窗口坐标检查失败及同包重试结果、跳过范围见上述核心记录。

# 0.4.0

新终端默认自动识别远端 Linux Bash（4+）/Zsh 的目录。保留用户启动配置和提示符钩子，通过本次 shell 的目录/忙碌报告联动文件侧栏；进入嵌套环境时暂停，返回后恢复。自动模式不需要主机名，不永久修改远端配置；兼容已有 OSC 7 和关闭模式只影响新终端。

需要核心 0.14.0 与文件 0.6.0 完成自动跟随。旧核心、其他远端 shell 或冲突钩子降级为普通终端并显示原因。无新增生产依赖。源码及本轮发布验收统一见[核心版本记录](../../docs/releases/v0.14.0.md)。

包来源：[`b2ee37f`](https://github.com/BgaSol/soDeck/commit/b2ee37f850c53806bc986e5213b7d11810e17033)；原始独立打包：[Package plugin #42516550281](https://github.com/BgaSol/soDeck/actions/runs/42516550281)；发行：[terminal 0.4.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.4.0)。五平台原生包与实际包远程组合通过，自动报告的远端范围为 Linux Bash 4+/Zsh；完整源码检查、重试原因和未验证范围见上述核心记录。

# 0.3.0

通过核心可选 `sharedState.v1` 发布交互式终端的可靠目录报告，文件侧栏可以跟随当前活动终端。目录报告主机名在设置的“目录联动”分组配置，留空关闭上报；需要正确配置 OSC 7 的 shell。恢复输出快照不重新发布旧目录，退出、输出缺口、断线与配置改变使目录失效；重连后的旧终端不报告新连接的位置。

完整联动需核心 0.13.0 与文件 0.5.0。原 PTY、输入、外观与独立升级保持兼容。主机名配置只适用于与文件浏览相同的文件系统；同主机名容器、chroot 或嵌套 shell 无法自动识别，进入前关闭跟随。没有修改远端 shell 配置或新增生产依赖。

本机真实 PowerShell、三插件 RPC/PTY/SFTP、隐藏/移窗/重连及原终端回归通过。五平台原生源码、独立包和实际包 SSH/PTY/文件组合通过；Linux x86_64 实际 bash 目录报告通过。另从草稿下载 Windows 包，验证 WebView2 拖动、关闭取消与最终释放。

包来源：[`dfdb826b0cedbe07323450692acc21bdc657bfca`](https://github.com/BgaSol/soDeck/commit/dfdb826b0cedbe07323450692acc21bdc657bfca)；原始打包：[Package plugin #42506418843](https://github.com/BgaSol/soDeck/actions/runs/42506418843)；源码：[Check #42506353705](https://github.com/BgaSol/soDeck/actions/runs/42506353705)；实际包：[Verify native remote plugins #42507409785](https://github.com/BgaSol/soDeck/actions/runs/42507409785)；发行：[terminal 0.3.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.3.0)，非 Latest。DPI/多显示器、macOS/zsh 实际目录报告、netem 与历史升级未重复。

# 0.2.3

终端在连续调整面板宽度时按当前容器逐帧适配，远程尺寸通知保留一个在途请求和一个可替换等待位置，持续拖动不会积压旧尺寸任务或阻挡本地绘制。隐藏、断线、退出和卸载会清理尺寸任务，恢复后重新测量；保留原终端输出、PTY 和输入顺序。

修正 FitAddon 测量容器的盒模型和终端外框高度，消除横纵裁切及底部黑条。建议同时升级核心 0.12.3，以取得面板拖动预览、保存确认与取消的完整整改。插件 UI v1 与现有设置格式保持兼容，没有新增生产依赖。

本机真实 xterm、阻塞尺寸请求、输入、外观、隐藏与卸载回归，以及隔离 OpenSSH 和实际 Windows x86_64 包内 WebView2 流程通过。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 的原生源码、独立包构建，以及本次核心 0.12.3 + 终端 0.2.3 + 文件 0.4.2 + 网络隧道 0.2.2 的实际包远程业务验收全部通过。另从本次草稿下载 Windows 核心与终端包，摘要核对、拖动、完整行高度、取消关闭和最终退出复测通过。

包来源：[`d7095e910d298989431913f2a2c1d80df6b552c1`](https://github.com/BgaSol/soDeck/commit/d7095e910d298989431913f2a2c1d80df6b552c1)；原始独立打包：[Package plugin #42492560868](https://github.com/BgaSol/soDeck/actions/runs/42492560868)；源码检查：[Check #42492522325](https://github.com/BgaSol/soDeck/actions/runs/42492522325)；五平台实际包：[Verify native remote plugins #42493134683](https://github.com/BgaSol/soDeck/actions/runs/42493134683)；正式发行：[terminal 0.2.3](https://github.com/BgaSol/soDeck/releases/tag/plugin-terminal-v0.2.3)，不设为仓库 Latest。

发布核对五个原生归档、插件更新清单与 SHA-256，沿用原打包附件。实际 DPI/跨显示器和长时间拖动帧率、用户远端大型交互程序、netem 与历史版本对的在线升级未执行，不计为通过。核心发布和完整验收范围见[核心 0.12.3](../../docs/releases/v0.12.3.md)。

GitHub 正式发布时补建插件标签，自动触发的[额外打包 #42494474875](https://github.com/BgaSol/soDeck/actions/runs/42494474875) 被正式版本不可覆盖检查阻止上传，不计为发行来源；正式六个附件的 ID、大小与摘要仍与原始草稿一致。

# 0.2.2

加深多巴胺主题的辅助文字，保持彩色背景上的阅读对比度。

终端退出后可新建一个独立 shell，原页保留输出；重复点击只创建一次。连接断开时给出工作台重连指引，新建动作等待连接恢复。连接状态提示由核心 0.9.3 的可选 UI 增量提供；旧核心仍可使用终端，无法提供完整断线状态。

# 0.2.1

终端菜单与输入框文本菜单在缩窗时自动避让，长内容只在菜单内部滚动。键盘菜单跟随终端，右键菜单在来源滚动时关闭；保留复制粘贴、选区和鼠标报告行为。菜单资源随插件独立打包，使用时无需联网加载。

# 0.2.0

新增独立的终端外观设置，支持三款离线预置字体及本机字体、字号、行高、底部留白和光标。默认 14px、1.2 倍行高、24px 底部留白；设置在同类终端间共享，应用外观保留 PTY。滚动条跟随核心三主题，保持终端输入、复制粘贴、业务右键和鼠标跟踪行为。组件设置需要核心 0.9.0，请先升级核心，再升级插件并重启。字体及许可证随插件独立打包，使用时无需联网下载。

# 0.1.2

统一工作台主题、页签、菜单和状态栏样式。新增原生剪贴板复制/粘贴与平台快捷键；有选区时复制，无选区时 Ctrl+C 继续中断。防止重复粘贴和异步结果输入到已切换的终端。剪贴板功能需要核心 0.7.0，请先升级核心再升级插件并重启。

# 0.1.1

终端改为紧凑内容区域和底部状态栏，跟随核心的状态区域配色及浅色/深色方案。

# 0.1.0

真实远程终端，通过核心复用工作台连接。支持独立 PTY、多终端、输入/输出、尺寸、退出状态和跨窗显示快照。需要核心的 terminal.v1 与 viewData.v1 能力。
