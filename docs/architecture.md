# SoDeck 当前架构

核心使用 Tauri/Rust，宿主界面使用 TypeScript、原生 DOM 和 Vite；插件以独立进程及独立本地 UI 资源运行。架构围绕连接、资源归属和显示交接管理通用能力，具体操作规则由功能文档定义。

## 分层与代码入口

连接结束由 [termination.rs](../src-tauri/src/connections/termination.rs) 汇集受管 Socket 的真实 I/O 证据、SSH 节点回调及显式停止意图，[runtime.rs](../src-tauri/src/connections/runtime.rs) 在原有界清理内收集通知并一次冻结、提交原 Context。内部取消不冒充用户意图，清理不能覆盖已观察到的故障。Registry 的每服务器槽位分别保存当前 Attempt 与最近已建立会话的结束记录，重连失败不替换历史，成功/工作区结束释放当前记录；日志与消息从同一事实生成。宿主使用独立的桌面摘要和按原 Context 读取的详情，[connection-presentation.ts](../src/connection-presentation.ts) 统一底栏/目录显示，[connection-disconnection.ts](../src/connection-disconnection.ts) 负责只读详情。现有插件 API、连接接纳回执、网络路径投影和 Owner/Context 资源释放契约不变；历史重连由核心再次核对预期 Context，不能复活已关闭工作区。用户行为见[断开原因](features/connections.md#断开原因)。

| 层 | 职责与主要入口 |
| --- | --- |
| 桌面适配 | 装配/命令、桌面行为与原生窗口：[main.rs](../src-tauri/src/main.rs)、[desktop_shell.rs](../src-tauri/src/desktop_shell.rs)、[windows.rs](../src-tauri/src/windows.rs) |
| 宿主界面 | 启动组合、壳导航及应用读取、管理台、工作区和插件 Surface：[main.ts](../src/main.ts)、[shell.ts](../src/shell.ts)、[console.ts](../src/console.ts)、[workspaces.ts](../src/workspaces.ts)、[components.ts](../src/components.ts) |
| 核心状态 | 服务组合、持久配置、受管实例和事件：[core.rs](../src-tauri/src/core.rs) |
| 连接服务 | 资料快照、认证、主机密钥、SSH/SOCKS5 混合链、取消与代次：[connections](../src-tauri/src/connections/mod.rs) |
| 工作台与生命周期 | 工作区/Host/Group/View/Surface、布局、迁移、关闭与资源接纳：[workbench.rs](../src-tauri/src/workbench.rs)、[component_ui.rs](../src-tauri/src/component_ui.rs)、[lifecycle.rs](../src-tauri/src/lifecycle.rs) |
| 通用会话能力 | PTY、短命令、SFTP 文件、流式正文、TCP 通道与计量：[terminal.rs](../src-tauri/src/terminal.rs)、[session_exec.rs](../src-tauri/src/session_exec.rs)、[remote_files.rs](../src-tauri/src/remote_files.rs)、[network](../src-tauri/src/network/mod.rs) |
| 插件与 RPC | 清单、子进程、控制分派、停止和错误：[plugins](../src-tauri/src/plugins/mod.rs) |
| 组件命令 | 单处理者路由、稳定意图、回执与页面关联：[commands.rs](../src-tauri/src/commands.rs)；复用既有 RPC，不增加传输层 |
| 共享状态与设置 | 核心管理作用域、修订、订阅、冲突和持久化，插件解释业务含义：[shared_state.rs](../src-tauri/src/shared_state.rs)、[settings.rs](../src-tauri/src/settings.rs) |
| 更新和系统适配 | 下载、官方验签、缓存、默认应用与本地文件：[updates.rs](../src-tauri/src/updates.rs)、[platform.rs](../src-tauri/src/platform.rs)、[desktop_files.rs](../src-tauri/src/desktop_files.rs) |
| 业务插件 | [terminal](../plugins/terminal/src/main.rs)、[files](../plugins/files/src/main.rs)、[network-proxy](../plugins/network-proxy/src/main.rs)、[system-status](../plugins/system-status/src/main.rs)、[docker](../plugins/docker/src/main.rs)、[mcp](../plugins/mcp/src/main.rs) |

共享 [plugin-protocol](../crates/plugin-protocol/src/lib.rs) 定义 API 版本、Context、请求和错误，核心与插件客户端使用同一契约。[页面 SDK](../packages/plugin-sdk/src/index.js) 随每个插件独立打包，负责 Surface 身份、等待请求与清理。

[进程监管](../src-tauri/src/plugins/process.rs)等待控制请求、管道输入、写入失败、语言切换、分派完成、[子进程退出](../src-tauri/src/plugins/process/exit.rs)和最近期限。子进程退出与管道结束分别确认，子孙继承输出句柄不会阻止监管发现主进程退出。初始化、停止、排空末尾诊断和进程组清理各有原有预算。调用方等待超时后仍须跟踪的回执保留资源占用，已过的调用期限不再反复唤醒监管线程。

## 天气氛围

核心 [weather.rs](../src-tauri/src/weather.rs) 持有唯一检测任务、最近有效结果、取消代次和可丢弃缓存；[provider.rs](../src-tauri/src/weather/provider.rs) 独立使用既有 HTTP 依赖，不继承更新镜像、GitHub 鉴权或远程服务器传输。原生桌面壳汇总真实工作窗口可见性，关闭准备暂停、取消关闭恢复，退出交接最终停止。

天气和[自动更新](../src-tauri/src/desktop_updates/service.rs)分别等待本服务的检查或重试时间。设置、工作窗口恢复、关闭状态切换和相关操作完成会触发重算。无资格或无待办时不设周期任务。有待办时最长每 15 分钟复核一次本地时钟，兼容不报告唤醒或时钟跳变的桌面环境。只有达到各自的业务期限才请求网络。

天气通过应用内存快照同步，读取不触发外网或磁盘；[窗口呈现](../src/weather-ambience.ts) 只接收有限的天气参数，独立清理过期效果并遵守可见性和减少动态效果。偏好继续由 Store 原子保存，天气缓存损坏不进入全局存储错误；不改插件 API 或放宽 WebView 网络策略。用户行为与数据来源只在[天气氛围](features/weather-ambience.md)定义。

## 语言状态与显示资源

核心 [localization.rs](../src-tauri/src/localization.rs) 持有每个 AppCore 实例的语言状态与提交序列；[平台适配](../src-tauri/src/platform/locale.rs)读取 Windows、Linux、macOS 的首选 UI 语言。偏好保存成功后才发布新状态，系统刷新与显式保存串行提交，语言状态锁不跨存储操作持有。不可变字典可共享缓存，不使用可变的进程全局语言。

宿主在第一次创建 Shell 前确定语言，通过事件和带修订的快照同步各窗口；插件后端和 Surface 接收相同状态，原地更新显示。翻译由产生文案的组件负责，核心不存六插件业务词库；核心独立构建不需要插件资源。静态声明保留原始版本，仅投影显示字段，用户数据、资源身份、设置 token 和已产生的记录不随语言变动。完整字段与旧 API 兼容只在[插件 API](plugin-api.md#语言与显示投影)定义，用户规则见[界面语言](features/internationalization.md)。

核心两级标签从同一次 `component_ui(snapshot)` 读取工作区与组件位置，由原工作台锁提供一致事实；Shell 继续拥有可见路由。屏幕、键盘与 Touch Bar 共用准确 Context/Host/Group 的选择和默认新建入口，[page-creation.ts](../src/page-creation.ts)只观察已有命令回执并派生组级等待，不登记第二套业务资源。核心的[标签目标校验](../src-tauri/src/tab_navigation.rs)在原接纳锁内拒绝已变更的位置。

[标签投影](../src/tab-navigation.ts)与[Touch Bar 前端桥接](../src/touchbar.ts)只发布只读状态和明确动作；[原生适配](../src-tauri/src/touchbar.rs)按真实窗口文档代次、投影 revision 拒绝乱序更新和陈旧点击，macOS 模块在主线程使用 NSTouchBar 和原生控件，管理展开、翻页与显示编号。Tauri 继续拥有窗口/网页和 delegate；插件 API、连接/关闭/迁移服务保持原边界。原生模态创建和释放刷新所属窗口可用性，原生对象与布局烟测不代表实体 Touch Bar 已通过。用户行为见[工作台](features/workbench.md#macos-touch-bar-标签导航)。

原生桌面壳统一托盘、关闭/收起分流、应用收尾、必要交互显示和主文档导航交接；其内部[呈现模块](../src-tauri/src/desktop_shell/presentation.rs)在主线程统一窗口显示与 macOS 应用身份，并读取实际系统策略确认结果。DesktopWindows 保留窗口创建、工作台移窗、坐标与销毁，迁移先取得临时显示回执再提交，失败只回退本次未被新意图接管的显示。主窗口收起意图与准备中的请求分开，文档重载不丢失已完成意图；工作窗口和退出状态复用核心登记，不另存 Dock 配置。主文档代次拒绝旧回执，待导航只保留最新目标，事件用于唤醒而快照用于恢复。原生模态框按窗口保留实际存续保护，取消请求不提前解除。前端 [desktop.ts](../src/desktop.ts) 将原生可见性与 Shell 路由组合，再沿原 `visibilityChanged` 更新插件显示，不改变资源生命周期。消息成功提交释放存储锁后独立通知托盘未读投影，通用日志刷新不触发该投影。具体行为见[桌面设置](features/settings.md#托盘与后台运行)。

[plugin-client](../crates/plugin-client/src/lib.rs) 提供 RPC、命令票据、设置、共享状态和文件编辑生命周期客户端，不保存连接凭据，也不封装插件之间的直接调用。文件编辑的标准 UI 在 [packages/file-editor](../packages/file-editor/)，随使用组件独立打包；[接入与职责](features/file-editor.md)由通用编辑功能说明维护。

桌面[启动准入](../src-tauri/src/desktop_startup.rs)在事件循环与业务 setup 前解析当前用户数据目录，先取得唯一[数据锁凭据](../src-tauri/src/app_data.rs)，再把凭据连续移交给 Store 和 AppCore。配置主窗口保留为隐藏创建模板，由 DesktopWindows 同时负责首次与异常恢复创建；第二实例不打开核心、不启动插件和 streams 清理。已有实例激活只传固定显示请求，Windows 通过当前用户 ACL 命名管道并核对服务进程用户，Unix 通过私有目录 socket 与对端用户检查；不扩展为业务 RPC。替换重启有限等待旧锁释放，不向即将结束的旧进程转交打开请求。

启动上下文消费一次性登录来源，向 Tauri 提供统一归一化 Env，普通重启及 Windows updater 共用该参数来源。登录后台与用户关闭共用呈现层原生动作；关闭的首次说明和前端预检仍只属于关闭流程。桌面错误保留可读快照，前端首次挂载前先取得实际可见性。独立[登录项适配](../src-tauri/src/login_startup.rs)读取系统事实、串行修改与退出前收束，不写入核心偏好 JSON；[应用设置界面](../src/general-settings.ts)按页面和焦点读取，与组件设置分工。原生 finalizer 在官方 updater 可能直接退出前完成必要清理，保留原数据锁和关闭协调器的失败事实；具体行为见[登录启动](features/settings.md#登录后自动启动)。

macOS 的[原生桥接](../src-tauri/src/login_startup/macos/native.rs)封装 Service Management、主 bundle 身份、Launch Services 登记和启动 Apple Event。13+ 登记主应用，旧系统使用私有 legacy 兼容模块；公共服务不演变为后端框架。Tauri setup 在系统启动回调内读取一次原生登录来源，事件循环前暂缓激活，首次显示与后台收起继续共用呈现层。设置命令在后台读取和串行修改系统登记；旧项迁移只在明确设置操作中发生，不对托管当前进程的旧 job 执行 bootout。

短命令、命令捕获和终端通过 [remote_execution.rs](../src-tauri/src/remote_execution.rs) 共用通道启动、读写、退出和取消循环；[execution_output.rs](../src-tauri/src/execution_output.rs) 只包含既有内存结果、Capture 和 Replay 三种输出。各服务仍管理自己的接纳、额度与持久结果，不设第四张全局资源表。[session_process.rs](../src-tauri/src/session_process.rs) 替代原命令流资源表，提供原进程的有界顺序输入；正文订阅、固定阅读与 ACK 位于 session_process/output。MCP 管理调查任务、调用端输入身份与本地证据；提示解释和输入内容由客户端决定。

进程正文由[session_process/output.rs](../src-tauri/src/session_process/output.rs)复用核心会话，[capture.rs](../src-tauri/src/streams/capture.rs)管理有界原始字节与固定阅读范围；[content_export.rs](../src-tauri/src/content_export.rs)只负责用户选择的本地字节导出。契约统一见[插件API](plugin-api.md)。Docker命令、原字节解析、源时间、级别、有界记录、历史覆盖、查询、冻结导出与任务代次属于插件进程的日志会话；Docker UI通过有界只读查询呈现投影、测量折行与保存阅读锚点。Surface不是日志任务所有者，重挂载不重开命令。核心不保存容器日志索引，不导入Docker正文样式；颜色和基础控件继续复用packages/ui。

[Agent MCP插件](features/mcp.md)负责回环 HTTP、Token、字面资料发现、工具参数、原请求的目标准备与证据保存。核心负责非敏感资料投影、实际连接接纳、既有会话、命令流及通用复制，契约见[API](plugin-api.md)。桌面与外部 open 使用同一个连接注册表与实际 Attempt；原请求表保存 attached/accepted/failed/cancelled，current 索引只代表当前尝试。accept 在同一连接/工作台锁边界固定原 Context，取消先登记原身份以阻止迟到派发。凭据不进入选择令牌，路线匹配复用原 trust_scope。

MCP 的打开收据表示取得准确可执行 target，核心收据表示 SSH/工作区接纳；两者承担不同阶段。每个未完成打开只有一个有界控制任务，get/事件负责重读，取消按原请求收尾。后台 View 初始化仅登记目标与返回 ACK，不在回调中反向读取核心会话；核心非阻塞观察创建 ACK，MCP 再核对完整 Context，避免 RPC 循环等待或旧代结果误发布 ready。打开终态固定，当前会话事实继续由既有目标接口读取。后台 View 绑定完整 Context，HTTP 会话断开不改变远程任务的工作区归属。插件保留原生结果与本地保存结果，数据使用同一 JSONL 和元数据，不建立恢复数据库、第二套远程执行或业务插件调用路由。MCP 协议使用官方 rmcp SDK，HTTP 使用 SDK 服务与 axum；客户端选择调查步骤和分析结果。

插件内的运行注册表以任务 ID 与请求键索引同一 Task，Task 统一管理自有阶段、取消与有效 revision；原核心 native JSON 保留。有意义的原生字段在 task 中统一选择，版本变化使用未裁剪事实，普通输出在各自出口简化。目标观察统一取得经过 Context/字段校验的类型化 Observation，Task 的 Record 保存确认时的完整 Descriptor；发现、采集和侧栏不通过旧 JSON 传递内部目标。命令与文件使用两条具体采集路径；上传和下载共用文件收集器、接纳序号和原语回执，接纳域占用不跨 RPC 持锁，也不排队启动新 worker。启动解析分离实际执行参数和本次等待，新正等待先取得位置，再登记并同步完成后台派发；等待许可由接纳层持有并交接，查询层消费许可，不保存响应 JSON 或持久等待状态。启动首读与 task_get 使用同一 watch 循环，分别等待稳定完成与既有变化；等待结束释放位置，再按同次捕获读正文。调用取消不绑定 Collector 或 Task 的取消令牌。统一收尾先封闭取消修改，再保存与清理，最后发布稳定终态。Task 的私有 Record 是唯一运行状态；读取、取消与列表交接不可变身份和该次 Record，不将 JSON 投影作为内部状态。ui 模块组装侧栏，快照的本地身份独立于目标观察成败；response 分别构造 MCP 普通/诊断及 UI 输出，evidence 独立定义磁盘元数据 schema 3，保存时消费指定 Record，不复用展示函数。text/full 正文互斥，不建立 DTO 缓存或通用渲染框架。MCP 与 UI 查询使用同一次状态/已保存水位记录和同一证据 reader，UI 读取及取消检查实际 Context 归属；侧栏只接受文本分页和最近页，完整信封和等待属于 MCP 出口。列表与 async 等待消费既有事实。参数及资源额度只在 [MCP API](mcp-api.md)完整定义。

MCP 上传的主机路径只交给核心只读来源适配，普通文件打开后固定句柄并复核身份；不伪造原生 inputId。核心单文件复制把请求策略、来源读取、提交与状态分开维护，原文件插件和 MCP 共同使用。复制快照独立记录提交与进度，终态合并保留这些事实；MCP 在释放原生回执前持久化最终事实，记录失败时保留资源到原生命周期关闭。上传不经过文件插件，不新增传输协议或任务注册表。契约见[文件复制 API](plugin-api.md#文件操作)。

## 宿主状态与 DOM 边界

管理台以变化通知驱动本地读取。窗口先安装[文档监听](../src/console-sync.ts)，再登记本次文档、读取初值。[核心](../src-tauri/src/console_sync.rs)按窗口合并应用、插件、更新、日志、消息五类变化，首次合并窗口为 120 毫秒。每个窗口只保留一批在途通知和此后变动的类别。文档接收后按登记标识和序号确认，重复投递只补确认。确认只表示已接收，无关业务执行结果。原生托盘、通知弹窗、关闭操作、连接交互和工作台交接各自沿用独立通道。

未确认的一批按 250 毫秒、1 秒、3 秒的间隔补送。仍未送达时停止计时，保留失效信息，后续变化或激活时恢复。页面重载替换登记，窗口销毁移除登记。前端每个数据源只允许一个读取在途，期间再次变化只补一轮。窗口隐藏时保留待办，恢复时只取当前值。应用、更新、未读数和网络读取失败时保留旧值，有限重试后可手动重读。持续通信中断期间无法保证界面实时。

插件定义或实例变化才需要重新协调工作台定义。更新进度只读更新投影，日志和消息分别通知活动页面，未读徽标单独取数。连接数使用现有连接列表。慢应用回包不覆盖独立计数。网络计量只供[状态页](features/status.md)或当前工作区底栏使用。读取应用快照不触发更新检查、远程采集或业务操作。

[连接目录](../src/servers.ts)使用 Shell 合并窗口、文档与路由后的可见页面。隐藏时持续接收连接快照和资料读取结果，正常处理编辑预览、写入回执及启动就绪。[目录 DOM](../src/server-catalog-dom.ts)停止绘制，取消排队的连线帧并暂停路线动画。恢复时合并更新，不补放中间状态，也不额外读取核心。认证提示、连接进度和副窗口选择器各自维护。

资料、语言、筛选、折叠或选择变化时完整绘制目录，按完整树路径索引实际显示的 SSH 目标行，并按布局绘制连线。收到连接快照时只对照上次已显示的快照和本次记录，缺项按已移除处理。目标行、选中详情与节点菜单分别使用自己的路径和角色。连接变化不重建目录或重画树连线，索引位置失效时才回退完整绘制。两种入口共用[展示规则](../src/server-views.ts)和[操作定义](../src/server-actions.ts)。

[后台线程](../src-tauri/src/component_ui/background.rs)按变化、任务完成和最近期限唤醒。控制台投递与后台挂载共用等待通道，单纯投递不用扫描工作台。后台挂载直接检查工作区、定义及插件实例，最多两个并发，失败后等 1 秒和 5 秒各重试一次。冻结暂停调度并保留原挂载记录。关闭输入的 45 秒期限、关闭回执的 60 秒保留和已完成执行结果的 30 秒保留各自计算，无工作和期限时阻塞等待。等待期间释放核心强引用。

管理台的[日志](../src/logs.ts)与[消息](../src/messages.ts)控制器分别拥有页面状态、可见性、读取合并、异步代次和局部 DOM；console 只装配、传递安装清单/存储事实及导航。每页最多一个读取在途，普通数据失效合并而不持续作废有效结果；消息已读写入独立收束，旧读取不覆盖写后事实。局部更新区域自身提供稳定 scope/key，父级不再覆盖其子树。两页复用现有核心查询与存储，不增加插件 RPC 或持久状态。具体用户行为见[日志与重要消息](features/logs-messages.md)。

[核心日志读取](../src-tauri/src/storage/logs.rs)在存储锁内只取路径、轮转代次与最多 5,000 个不可变记录引用，锁外筛选和读取。按文件从新到旧、文件内从头向后保留窗口。磁盘匹配即排除同 ID 的内存回退，即使早期匹配已移出窗口。达到条数且待核对 ID 为空才能跳过更早文件。磁盘窗口按原文件顺序合并内存回退，按接收时间稳定排序后取末尾。启动恢复用 5,000 条，页面用 500 条。轮转在首次改动文件之前使旧代次失效，跨代查询重新读取一次。

主窗口每次日志订阅只保留一份稀疏查询结果。仅当完整读取所有文件、磁盘命中不足 500 条、筛选文本合计不超过 4 KiB 且历史文件状态稳定时，保存旧文件的全部命中。普通变更通知可在筛选、轮转与写入失败计数、历史文件存在性、长度、修改时间及可用的创建时间一致时复用。每次仍读取当前文件并核对内存回退。写入异常、坏行或读不完整时放弃复用。显式读取换用新槽，暂停、退订或文档替换时释放，迟到的读取只能写回原槽。保留大小和时间的外部原地改写可能无法识别。

插件自有图形由插件清单及包内资产提供。核心负责通用路径/版本检查、主题色展示及失败回退，资源读取独立于业务进程生命周期；各显示入口共用同一图标来源。已安装图标取当前包，官方目录预览取同源仓库资源。完整契约见[插件图标](plugin-api.md#插件图标)。

Shell 拥有当前管理页/工作台导航意图及应用快照、网络计量；连接服务只接纳真实会话，显示定位由发起窗口的有效意图明确请求。管理台不是伪工作区，核心页草稿继续属于原页面控制器。Workspaces 管理工作区操作，Components 独占 Surface 挂载、消息身份、有效可见性和输入权；壳隐藏宿主时只取消显示手势与焦点意图，不销毁 View 或远端资源。

更新准备由 [UpdateService](../src-tauri/src/desktop_updates/service.rs)统一接纳手动/定时检查、暂停恢复和失败重试，检查至下载保持同一轮接纳，与前端就绪及导航独立。[更新域](../src-tauri/src/updates/access.rs)独占状态锁，外部交接自有结果，不返回守卫；[缓存](../src-tauri/src/updates/cache.rs)保留候选和有限未完成意图。状态锁只处理内存事实，不覆盖磁盘 IO 或通知。现有 `mutations` 串行化包/插件登记提交与关闭接纳，关闭在同一边界设置 closing；缓存 IO 锁按实际捕获顺序写入，避免旧快照覆盖新意图。

核心 updater 只持有实际准备包与按关闭请求固定的安装目标，使用一个私有资源锁；下载接收本次候选和官方 Update，不通过共享可变槽重选版本。网络、验签、持久化和安装在锁外；持久提交成功后才发布准备身份。服务在阻塞执行区持有整轮守卫并等待最多两个实际下载 worker，失败也统一收尾，取消外层等待不会提前释放 worker 的占用。核心 updater 独占官方验签与安装，插件复用原清单/哈希/登记与回退机制；用户行为见[在线更新](features/updates.md)。

[官方安装编排](../src-tauri/src/updates/official.rs)在更新域内复用该服务和原保留任务安装执行器，自动整轮与手动单项共用来源检查、下载和登记。AppCore 在有效配置读取后固定启动时是否无插件，Shell 只用其决定一次默认页；安装编排接在本次 `start_enabled` 完成后，新登记不会在本次启动意外加载。整轮守卫覆盖目录读取和项间空隙，与检查、下载、插件登记修改及关闭共享接纳；整体准备状态只保存本进程阶段/固定目录/整体错误，逐项进度仍在原更新表，不持久化另一套工作流。

宿主内部 `update_snapshot` 一次返回更新条目与检查概览，读取失败保留完整上一份结果；可能等待锁或磁盘的状态/更新控制命令在阻塞线程执行，原生关闭接纳也离开事件线程。[Shell](../src/shell.ts)对应用、更新和网络分别合并在途读取，按完成顺序交付，不等待三项一起结束。前端 [update-model.ts](../src/update-model.ts)提供页面、侧栏与顶部入口共同使用的纯显示计算，草稿不移入 Shell。此接口与核心同包，不修改插件 RPC 或 Release 清单；功能规则见[在线更新](features/updates.md)。

[正文桥](../src/component-data.ts)为每次原生调用创建独立 Tauri Channel，因为各调用的传输序号独立从零开始。Surface 只管理所属订阅的解绑请求；确认、状态、文件请求及其他订阅不会结束正在接收的正文通道。

公共 CSS、主题值、主题 ID 登记及已发行 token 名称统一维护在 [packages/ui](../packages/ui/README.md)。核心直接编译共享源码，插件独立打包自身 CSS 副本并沿用 当前 token 下发；宿主尺寸限定在核心容器内。核心不导入插件业务 UI，不按具体插件 ID 分配入口或业务行为。

页面控制器拥有草稿、基线修订与保存结果，核心快照只提供已保存状态。Shell 持有管理台一级导航和固定的设置子导航槽，管理台组合器分别渲染导航与当前页面；设置、插件和更新各自选择内容，设置分区不承载一级页面状态。组件设置独占自己的挂载容器，父级刷新不遍历或搬回其内部节点。切页/关闭设置只结束显示，草稿随宿主保留；退出规则见[生命周期](features/lifecycle.md)。后台读取分区接收，失败保留上次有效状态并展示对应错误，失效请求不能更新新实体。

[DOM 协调](../src/dom-update.ts)固定使用 morphdom 2.7.8（MIT）。它替代核心与网络隧道的递归 diff；页面声明实体 key，控件 key 限定在所属实体内。稳定表单持续输入不重新挂载，显式保存/放弃仍按模型更新控件。按压队列属于具体容器，click/cancel/失焦后提交最新投影，销毁时结束监听与待绘制任务。iframe、Monaco、xterm 由各自控制器独立挂载，不交给通用协调器。插件通过既有构建入口携带运行资源与许可证，不从核心安装目录加载它。

选型理由是提供成熟的 keyed 节点协调、SVG 与控件属性处理，并删除重复算法；替代方案是控制器逐项更新固定节点，本轮不引入前端框架。上游为 patrick-steele-idem/morphdom，固定版于 2026-01 发布，升级前复验本项目输入、分屏和按压回归；不以依赖替代生命周期设计。

## 连接与资源归属

[连接尝试](../src-tauri/src/connections/mod.rs)按发起窗口、尝试 ID 和问题 ID 校验回答。回复通道被消费或连接取消后，快照立即停止提供原问题。[连接界面](../src/connections.ts)合并刷新，只用命令回执推进对应尝试，丢弃提交前发起的过期读取。[窗口内的连接提示](../src/connection-prompts.ts)在请求原生呈现前占用当前提示位置，其余问题保留在核心快照里。回执丢失只触发重新读取。

[SSH 握手](../src-tauri/src/connections/ssh.rs)把实际公钥交给[主机信任存储](../src-tauri/src/connections/host_keys.rs)比较。待确认项绑定访问路径、原公钥和候选公钥，等待期间释放锁。确认后在进程内互斥复核，已保存同一公钥时直接通过，原记录仍匹配时才原子写入并更新内存。保存冲突属于当前尝试，不生成已有会话的断线证据。用户操作和保存范围见[核对 SSH 主机身份](features/connections.md#核对-ssh-主机身份)。

[连接接纳](../src-tauri/src/connections/admission.rs)在等待配置写入前和接纳锁内核对会话。配置变更、关闭、取消和尝试完成负责唤醒相关等待者。连接阶段保留 30 秒有效预算，用户回答问题的时间单独扣除。逐跳 SSH 断开或处理器退出记录实际结束，诊断消息不单独结束一跳，逆序关停仍受各自期限约束。

每次 Surface 挂载独立持有生命周期信号。[终端回放](../src-tauri/src/streams.rs)与[进程输出](../src-tauri/src/session_process/output.rs)在没有数据或等待确认时阻塞，挂载失效、主动解绑和订阅任务取消均结束原读者。迟到的清理只作用于原订阅。终端正常结束后保留阅读和检查点能力。文件资源关闭等待[任务计数](../src-tauri/src/resource_tasks.rs)实际归零，发出取消后仍在运行的任务继续占用资源。

核心掌握认证资料与真实连接。插件收到包含服务器、工作区、连接和 generation 的固定 Context；创建和提交资源时核对插件进程实例、逻辑 view 与 Context。重连产生新代次，旧请求不能写入新会话。

服务器目录修改由 [change.rs](../src-tauri/src/servers/change.rs)集中编排，桌面完整保存、部分修改及插件 [rpc.rs](../src-tauri/src/servers/rpc.rs)共用同一修订检查、SSH 保存函数、凭据处理和 commit；read 保留非敏感发现投影，插件写入只返回 ID 与修订。入口持有原有修改边界，通知在目录锁释放后发出。

宿主内部 `change_catalog` 的 `saveServer.draft.copyFromId` 是可选凭据来源，仅允许 `id` 为空且 `authentication.secret.action` 为 `keep` 的新增服务器使用；缺省或 null 保持普通新增/编辑行为。核心在接受的目录修订内校验来源 SSH 资料存在、认证方式与私钥路径匹配且有可用密码/口令，从来源 ID 读取后按目标 remember 复制到目标 ID 的持久或运行期存储；主机、端口、账号和路径可修改。来源不被移动或修改，后续目标凭据各自独立；目录/标签与运行期映射一次提交，失败均不提交。字段只用于本次提交，不持久化、不给插件或公开目录返回，也不提供秘密读取接口；宿主已退役立即落盘的 `copyServer`，`copyProxy` 保留。此为核心捆绑宿主命令，不改变插件 RPC 或目录 schema。

目录写入在 `servers/change.rs` 内分为私有候选准备与原子提交；规范化、Patch、凭据与标签处理共用实现。`connections/apply.rs` 扫描活跃 Attempt 的非敏感节点 ID／连接形状，再比较候选与当前有效认证；不保留已连接 Profile 的秘密副本，不发布凭据散列，主机信任范围保持原语义。

配置切换复用 lifecycle 的 Operation、范围冻结、输入与指定保存、回执及真实资源排空。工作区进入新 Context，历史阅读 View 保留原 Context 和目标摘要；显示归属由 workspaceId／Host／Group 确定，远端资格仍检查活动 Context，不能改写 Owner 迁移资源。正常目录入口拒绝没有此操作的活跃连接参数修改。

终端 Replay、文件 Document 和原任务回执留在原资源中，远端停止与最终页面释放分开；第二次切换不回收更早历史页。历史页不参与新连接的 perResource 去重／后台初始化；桌面打开页面的请求键包含完整 Context，不能只按 workspaceId 去重。跨域锁顺序保持 `servers → connections.registry → workbench`，磁盘 IO、RPC 和等待不持有 workbench／连接注册表锁。功能见[连接](features/connections.md#修改资料后生效)，声明见[插件 API](plugin-api.md#连接结束与页面保留)。

Owner/Context、任务结束和 UI 输入权是不同约束：

- [resource_owner.rs](../src-tauri/src/resource_owner.rs) 校验资源调用者及当前接纳状态。
- [resource_tasks.rs](../src-tauri/src/resource_tasks.rs) 跟踪实际在途 worker，取消信号不等于结束。
- 插件进程由核心监督；调用超时后仍可能等待真实回复或进程终止，未知副作用不自动重放。
- 单页资源结束不关闭共享连接；全工作区/应用关闭按范围清理连接。远端命令已有副作用不承诺回滚。

注册表临界区只做短状态操作，跨进程等待、网络和磁盘 IO 不持有状态锁。关闭保留与 view/resource 登记共享协调状态，防止检查与提交之间重新接纳业务。具体终点和失败规则见[生命周期](features/lifecycle.md)。

[宿主只读查询](../src-tauri/src/component_ui/host.rs)在工作台锁内检查页面是否进入释放范围并登记调用。准备期的非订阅读取、配置切换与归还工具仍按原规则处理。[页面释放](../src-tauri/src/lifecycle/close.rs)先核对原实例和回执，再按在途调用与剩余时间决定是否派发。准入失败由宿主记录，派发后由插件通信层写回真实结果，调用方等待超时不能覆盖回执。

[关闭协调器](../src-tauri/src/lifecycle.rs) 在锁外发布 `core-close-changed`。每个操作只保留最新修订和未确认的参与窗口。宿主接收后用 `close_ack` 确认该修订，旧确认不能清除新修订。核心沿用后台线程的截止时间，依次等待 250 毫秒、1 秒、3 秒后仅向未确认窗口补送。补送跳过原生窗口动作，收到确认或窗口销毁即移除对应待办。连续失败后停止自动补送，恢复时按[原操作核对](features/lifecycle.md#宿主输入与草稿)。这些确认只表示窗口收到状态，资源释放仍由核心核实。

## 工作台与插件 UI

Workspace 表示服务器会话上下文，Host 表示某个窗口中的显示部分，Group 表示分屏标签组，View 是插件逻辑实例，Surface 是某次页面挂载及输入身份。View 迁移时可以有只读候选 Surface，但只允许有效激活的表面输入。

同窗隐藏/排序/分屏保留 iframe，跨窗按准备、flush、排空、恢复、提交交接；失败取消保留源实例。后台逻辑 view 的运行不依赖 iframe 是否存在。纯快照不创建、销毁或恢复业务资源，初始化由明确工作区和插件状态变化触发。

页面展示通过[只读查询](plugin-api.md#只读页面查询与视图入口)获取插件本地数据。[宿主](../src-tauri/src/component_ui/host.rs)复核回包所属实例、Context 和逻辑 View。主动元数据、操作回复和关闭复核在[同一处](../src-tauri/src/component_ui/layout.rs)合并，释放工作台锁后再通知。每个 View 只保存主动 busy 的序号和关闭冻结期间的最新值。交错与释放规则见[工作台与显示交接](plugin-api.md#工作台与显示交接)。

Host 的侧栏使用左右两侧、每侧上下两个固定工具组；入口槽位以定义 key 标识，View 绑定可为空，expandedKey 表示请求展开。区域、顺序和选择只有 Host 一份事实，元数据投影由其派生；中央 Group 与侧栏工具组分别管理。纯布局不创建业务资源。工具位置贯通打开、默认启动、迁移预留、返回书签、关闭与失联恢复；迁移按具体区域保留，候选 Surface 继续只读，实际归属只在提交时改变。

[侧栏控制器](../src/sidebar-workbench.ts)管理图标、槽位和尺寸手势，[纯几何](../src/sidebar-layout.ts)派生紧凑时的实际可见区域；Components 统一将中央与四区槽位映射到原 Surface，不重建 iframe。临时隐藏与键盘焦点不写回展开意图；Surface Active 表示正式输入身份，与唯一键盘焦点分别处理。侧栏动作复用工作台锁和有界回执，尺寸提交更新 Host 后经原保存链路写盘，保存失败不回滚已接纳布局。布局文件只在导入层兼容旧版本，不维持旧左右单活动页模型。

每窗口的 [WorkbenchDrag](../src/workbench-drag.ts)统一管理服务器标签、页面/组、面板和工具排序的指针与预览生命周期；Workspaces/Components 提供具体来源、有效性和绘制，Surface 与输入权仍归 Components。松手先立即清理交互，再异步准备和移动。核心[拖拽状态](../src-tauri/src/windows/drag.rs)保存唯一活动身份、固定松手位置及事件顺序，原生窗口层负责命中和几何确认；采样事件通过同一入口准入，结束回执推进同一顺序以拒绝迟到更新。取消只释放所属拖拽，不改变已提交移动的回执或资源。

宿主的布局 DOM 与独立 Surface 层在核心样式中定义稳定的原生选择边界，插件子文档继续拥有自身文本选择。宿主明确恢复诊断与说明正文的可选择性；不由拖拽状态机、DOM 协调或插件 RPC 接管选区。具体行为见[工作台](features/workbench.md#多标签与查找)。

宿主通过本地资源协议加载插件 HTML/JS/CSS，经 postMessage 和核心数据桥交互。业务 UI 不直接持有服务器认证。统一基线、控制帧、数据分片和版本策略统一维护在[插件 API](plugin-api.md)。

## 组件协作

通用目录协作中，发布者解释自身位置，文件消费者自行解析与导航；目录选择按现有共享状态修订，不依赖来源插件类型。核心仅推导真实 Context／producer 并传递状态，用户激活通知和输入焦点分开；字段见[通用目录位置](plugin-api.md#通用目录位置)。

共享状态表达当前事实，命令表达一次执行意图。两者复用进程 RPC、真实实例和 Context，分别管理修订订阅与命令回执。命令不借用状态订阅的重试，不做广播执行或自动转投。

插件内部的列表、曲线和任务进度由插件保管。页面用[私有视图变化通知](plugin-api.md#私有视图变化通知)登记下一次变化，并按需读取当前值。业务提交与登记在同一同步边界内完成，业务锁内只更新修订和唤醒。[客户端](../crates/plugin-client/src/view_changes.rs)每进程按需启动一个发送线程，每个已观察 View 最多一条在途和一条待发。按最早期限处理，无工作时阻塞。通知单次应答等待最多一秒，多个挂载同时失联时会依次等待。关闭、管道结束或帧错误会停止接纳、唤醒等待者并回收通知线程。

[核心](../src-tauri/src/component_ui/changes.rs)把最高接纳修订和确认状态保存在 Surface，复用[后台线程](../src-tauri/src/component_ui/background.rs)等待最近期限。只索引有待办的挂载，在工作台锁外按窗口发送。卸载撤销期限，重新挂载从当前值开始。[宿主](../src/components.ts)在同一窗口按 View 串行挂载，异步返回后复核身份，释放迟到的 token。隐藏页面仍可确认投递。候选挂载、冻结和重绑不消费新观察，恢复后由页面重新核对。通知不承载共享事实、正文、元数据或保存回执。

焦点、冻结与恢复、移窗、重挂载和关闭在工作台提交时同步[共享状态](../src-tauri/src/shared_state.rs)，锁序为工作台到共享状态。首次出现可发送的变化、确认推进、订阅或快照期限改变、资源释放都会合并唤醒[投递线程](../src-tauri/src/shared_state/delivery.rs)。重复写入、未命中订阅的发布和未改变投影的同步不会唤醒线程。无工作时只等最近的快照、租约、确认或重试期限，没有期限时阻塞等待通知。投递线程无需获取工作台锁。

每个订阅持有当前分片的尝试状态。进程回包入队或回复通道关闭后再唤醒，迟到回包无法推进新尝试。先回收完成和到期名额，再轮转选择本轮投递，最多同时保留 64 项，每个实例最多 4 个进程请求在途。发送前复核订阅及原目标，释放状态锁后再投递。移除订阅会一并丢弃未完成尝试，重置提示只发送一次。线程在等待前释放核心强引用，发送端关闭后退出。确认、重试与重新订阅见[插件 API](plugin-api.md)。

文件挂载和 Docker 端口页只把共享事实作为展示输入，不再用固定秒级刷新维持页面。文件页分别按挂载与容量记录的 `staleAfterMs` 计算最近失效边界，Docker 端口页分别按服务和运行项的观测时间计算边界。没有投影变化、选择变化或本地反馈到期时不重绘，隐藏、冻结、断线和销毁释放纯展示订阅及本地计时器。恢复时重新核对当前快照，迟到解析或旧 Context 回包只能被丢弃。

命令登记表放在 workbench::State，与工作区、布局、关闭保留共用短状态锁。接纳先固定处理实例、来源 Host/Group、指纹和预算，释放锁后加入现有 RPC 队列；commands.submit 不等待另一插件完成。页面登记与命令关联原子提交。回执的逻辑终态和实际 RPC 任务守卫分开，关闭覆盖没有页面的命令，失效调用仍占在途额度直到真实结束。

核心“＋”、默认创建、终端重开和 Docker 进入容器都提交 terminal.open.v1。处理者属于终端进程，不依赖终端 iframe；终端负责创建参数，Docker 负责 socket、Engine、容器身份与 shell。已登记终端归自身 view，来源页的生命周期不收养它。行为声明仅提供展示和命令引用，不保留第二套执行表。完整字段、限额和失败契约见[命令 API](plugin-api.md#命令默认行为与进程主动创建页面)。

## 核心能力与业务边界

- 核心 PTY/流服务传输原始字节、管理恢复水位与额度；终端插件负责 shell 目录集成、xterm、搜索和颜色。
- 核心文件服务负责资源身份、受限本地引用、不可变草稿快照、传输和提交结果；正文内存锁与 SFTP IO 分离。文件插件负责目录 UI、批次编排、冲突交互及编辑器，由核心修订和提交回执投影 dirty/busy，不以通知成功推断保存成功。
  - [任务摘要](../plugins/files/src/tasks/read.rs)在队列锁内按队列、批次的顺序取锁，状态变化与修订一起提交。按同一工作区和修订复用不可变分页快照，插件合计上限 4 MiB，空闲 30 秒后在下次查询回收。最后一个相关 View 离开或换代时清理。日志在锁外读取至已同步的完整记录边界。已接纳的重试持有自己的日志读句柄。
  - 目录变化独立于任务行保留，原连接最多记录 128 条目录、约 12 KiB，超限提高保守刷新所需的最低修订。[忙碌状态](../plugins/files/src/busy.rs)按发起 View 汇总编辑器和任务，按需串行上报，回包后检查最新值。挂载和普通操作回复不重复写 busy，任务查询不写 dirty。保存和关闭仍从原服务复核。
- 核心网络服务提供受管 TCP 监听与通道，按实际任务退出确认清理完成；SOCKS5 入口协商和规则管理在网络插件。插件分开保存运行事实、查询错误和停止意图，RPC 等待不持有整个插件状态锁。
- 网络目标连接由 [connect.rs](../src-tauri/src/network/connect.rs)统一编排；[resolve.rs](../src-tauri/src/network/resolve.rs)在最终会话以独立子进程调用系统解析器，避免 OpenSSH 同步名称解析阻塞共用连接。平台脚本和严格结果协议位于 remote_program，复用 remote_execution 的短命令收集及类型化退出事实。Session 只保存解析名额和适配能力，原建链、首站 DNS 和跳板语义独立保留。取消与清理确认沿用原任务归属，不新增公开任务注册表；额度与契约见[通用网络流](plugin-api.md#通用网络流)。
- 核心短命令提供启动票据、输出分页、取消和期限；系统状态解释计数和指标，Docker 解释 Engine、容器及命令结果。
- 核心 remote_program 负责当前会话的有界环境探测、POSIX/Windows 程序参数编码和明确启用的启动结果前导，复用原 exec/process/PTY 服务。Docker 自己解析 CLI/Context/端点，固定不可变 Engine 目标并提供身份检查参数；插件不拼平台 shell 或直接依赖传输实现。契约见[程序 API](plugin-api.md#会话目标短命令与终端)。
- 目录/容量共享由核心控制作用域和版本；终端/状态插件发布，文件插件按自身规则消费。核心不为每对插件增加专用调用关系。
- 系统状态的平台模块将命令结果解析为类型化采样，归并层独立维护来源成功时间、计数基线与历史缺口。挂载目录统一拥有挂载身份及容量关联，侧栏分组和共享发布读取同一份事实；核心执行、共享主题和文件插件消费契约保持不变。实现入口见[系统状态](features/system-status.md#生命周期与入口)。
- 日志与消息分别接入，来源由核心附加，通知由消息参数明确选择。

分进程不等于沙箱隔离。插件按可信扩展运行，无权限清单或审批；API 版本、参数、资源身份及操作系统自身权限继续校验。

核心会话目标摘要与工作区完整 Context 同时接纳，在断开后保留最近真实连接，仅运行内持有；完整目标事实读取由 session_target 模块完成。字段和失败边界见[插件 API](plugin-api.md#会话目标短命令与终端)，客户端发现与歧义策略归 Agent MCP。

## 数据与平台适配

应用数据目录独立于安装目录，持有实例锁。核心保存插件登记、偏好、消息、服务器资料、主机密钥、组件设置、布局和更新缓存；插件数据放入分配给自身的 `plugin-data/<id>`。当前凭据保存策略见[连接](features/connections.md)。

关键配置使用临时文件、同步写入、替换或备份；损坏及未知版本文件保留，不能当成空配置覆盖。布局只保存容器结构与偏好，不保存活动连接、View ID、正文或命令；终端恢复目录不构成重启后档案。

本地路径使用原生 PathBuf/URL，远端路径按远端文件系统语义。Windows/Linux/macOS 的文件剪贴板、对话框、默认应用、进程组和窗口差异集中在核心适配层。核心启动不依赖开发机 shell 或业务插件。

Windows 登录项复用 winreg 的键生命周期和写入，仅保留单次有界 Win32 原始值读取及严格 REG_SZ 校验；启动命令与安装器卸载归属判断保持同一表示，安装位置读取不触发登记修改。

Linux 登录项平台适配独立位于 `login_startup/linux.rs`，使用已有 GLib KeyFile 处理 Desktop Entry 格式；公共登录服务继续管理串行修改、系统事实读回和退出收束，文件提交复用核心原子写入。

系统状态的 Linux 私有 procfs 适配消费远端有界文本，用 procfs-core 处理网络、磁盘及逐行挂载结构，立即映射回既有 Sample/Counter/MountScan；库类型不进入核心、RPC 或共享状态。单位溢出、路径转义、设备顺序和扫描完整性由适配保留，指标时间、基线与共享发布仍各自只有一份事实。

菜单定位使用已有 Floating UI，Base64/版本/URL/系统打开复用已选标准实现。具体依赖版本以清单和锁文件为准，历史选型记录不作为当前依赖事实。

核心资料的日期换算和 RFC 3339 格式化使用 Rust `time`；宿主界面的日期显示及本地时间输入转换使用 `date-fns`，统一入口为 [datetime.ts](../src/datetime.ts)。超时与耗时计量继续使用标准运行时的时钟和定时器。

短时配置提交使用目标同目录的独占临时文件，写入并同步文件后原子替换，普通失败清理本次临时文件并保留旧目标。核心通用写入保留已有目标的文件模式；新建临时文件采用库的私有默认模式。持久化成功不表示父目录已经同步，不承诺突然断电的事务持久性；进程被强杀可能留下唯一命名的临时文件，后续写入不复用或信任它。流式下载、内容导出和远端提交继续由各自生命周期管理临时路径与未知结果。

本地数据目录通过 dunce 在不改变语义时简化 Windows 路径，长路径、特殊名称和 UNC 保留扩展形式；拼接使用 Path 组件。调用 tempfile 的 Win32 提交前重新规范化目标父目录，避免短父目录追加文件名后超过普通路径限制。插件包/解包的 containment 校验继续使用真实规范路径；本地来源只允许磁盘/UNC 的普通文件（包括相应扩展形式），仍拒绝设备命名空间、数据流和重解析文件，并用打开句柄身份核对替换。远端路径不经过本地规范化。

核心 SFTP 的[会话模块](../src-tauri/src/remote_files/session.rs)统一建立通道、配置和扩展协商；浏览与普通操作分别缓存会话，保存和批次目录游标使用独立通道。句柄保留库提供的不透明字节类型，不进入插件 API。游标身份与分页锁分离，批次结束先退役登记，在途读取结束后释放专属通道；资源清理等待原任务与 TrackedStream 退出。原子替换使用 russh-sftp 的 posix_rename 编码，明确拒绝、提交未知和成功仍由原服务各自处理，不自动重放提交。

## 构建与维护

核心、共享客户端和插件各自保留清单、锁文件与适用工具链。核心包只依赖核心运行资源；业务 UI、字体和后端进入各自插件包。宿主和原生交互夹具位于 tests/scripts，仅测试使用，不发行。

开发与五平台原生验证入口见[开发指南](development.md)，签名与独立分发见[分发文档](distribution.md)。功能变化同步对应正式说明，未落实的结构调整保留临时计划，已完成设计不另建实施流水。

返回[文档索引](README.md)。

Docker 端口联动复用同一命令通道，网络隧道处理普通 TCP ensure／reveal，当前事实通过 sharedState.v1 发布。监听属于网络隧道后台 manager，后台初始化不显示侧栏或启动保存规则。网络插件内部 Service 是手动与协作请求的唯一变更入口，runtime 驱动网络资源，publication 只发布投影；配置磁盘写入与 RPC 等待均不持有业务状态锁。同目标去重由网络插件办理，核心继续只保证原请求去重和真实 Context／资源归属。业务契约见[插件 API](plugin-api.md#网络隧道协作契约)。

## 连接分享与受管私钥

核心的 `servers/sharing.rs` 定义独立分享格式、范围收集、预览与整批候选；分享格式不等同磁盘 Catalog 或插件 API。桌面使用独立命令取得分享码，普通目录投影和插件结果继续脱敏。预览与提交共用解析、名称分配和引用映射，提交重验原码与目录修订，最终只增长一个修订。使用现有目录校验、全局变更锁序和提交收尾，不逐条调用新增资料。

`servers/managed_keys.rs` 在核心应用数据目录管理导入私钥，Unix 使用私有模式，Windows 使用当前用户/系统 ACL。先发布完整私钥目录，再原子提交服务器目录；失败清理本次文件，崩溃可能遗留未引用目录，由取得数据锁后的启动清理处理。清理保留当前目录及恢复文件引用，不跟随链接或删除外部私钥。运行中的快照仍使用原路径式认证，不扩展认证模型、插件 API 或远端协议。用户操作、失败与限制见[连接分享](features/connections.md#连接分享与导入)。

本地流式复制的最终提交由核心本地文件适配层负责：操作拥有同目录普通临时文件，关闭并刷盘、复核目标后使用现有 tempfile 无覆盖持久化或明确替换。复制阶段与提交事实通过唯一协议投影到文件与 MCP 插件；速度和业务批次属于插件。配置保存、草稿导出保留自己的生命周期，不并入通用任务框架。

终端插件的逻辑实例与首次 PTY 创建分开：[session.rs](../plugins/terminal/src/session.rs)保存固定配置及一次启动记录，页面的外观准备和[尺寸协调](../plugins/terminal/ui-src/geometry.js)提供真实初始字符网格后才调用核心。核心原有资源表、执行器、输出回放和 Surface 交接继续负责资源与传输；终端等待字体不改变通用 SSH 执行顺序。具体启动和失败行为见[终端功能](features/terminal.md)，字段见[插件 API](plugin-api.md#终端创建参数)。
