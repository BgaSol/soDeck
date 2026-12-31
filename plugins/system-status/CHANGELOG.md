# 0.10.1

- 更新系统状态插件的 JSON 处理库和文本菜单定位组件。采样设置和后台采集方式保持不变。
- 使用核心 API 2.5，要求核心 2.20.0 或更高版本。更新插件后重启 SoDeck 生效。

正式发布 [系统状态 0.10.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.10.1)。包来源为 [38c0958](https://github.com/BgaSol/soDeck/commit/38c0958ebbce6acc0cf3cd848599d1624b359218)。[原始打包运行](https://github.com/BgaSol/soDeck/actions/runs/52945498993)在 Windows x86_64 / ARM64、Linux x86_64 / ARM64 和 macOS ARM64 通过原生构建、架构与资源检查、包内程序启动、挂载、释放和退出验收。[同提交检查](https://github.com/BgaSol/soDeck/actions/runs/52945646525)通过五平台插件单测及相关业务回归。包含实际采样、后台更新和跨插件通信回归。

草稿仅保留本版说明，五份程序归档保持原样。以 `--latest=false` 发布，仓库 Latest 保持核心 2.21.1。五份归档和更新清单已匿名下载并核对大小及 SHA-256。未另跑已安装包的远程组合或插件跨版本升级。源码检查重试见[核心记录](../../docs/releases/v2.21.1.md)。

<details>
<summary>五平台实包验收通过，公开附件校验结果</summary>

| 目标或清单 | 字节数 | SHA-256 |
| --- | ---: | --- |
| [plugin-update.json](https://github.com/BgaSol/soDeck/releases/download/plugin-system-status-v0.10.1/plugin-update.json) | 1751 | `f52c98c83604402e1b59257e5f0bab207a0905137c68018e68dd07c520ec59a4` |
| [aarch64-apple-darwin](https://github.com/BgaSol/soDeck/releases/download/plugin-system-status-v0.10.1/sodeck-system-status_0.10.1_aarch64-apple-darwin.tar.gz) | 930460 | `4cd9756d4c2de2c3b1e95d30029e621f1f5f2b4e8d6dc09c5fd147327f60434b` |
| [aarch64-pc-windows-msvc](https://github.com/BgaSol/soDeck/releases/download/plugin-system-status-v0.10.1/sodeck-system-status_0.10.1_aarch64-pc-windows-msvc.zip) | 937540 | `95fa52d29a31b610e9c9d1c8936352f1678ea252419e724229362cdb82760fad` |
| [aarch64-unknown-linux-gnu](https://github.com/BgaSol/soDeck/releases/download/plugin-system-status-v0.10.1/sodeck-system-status_0.10.1_aarch64-unknown-linux-gnu.tar.gz) | 943031 | `24b9a3602c8ed41e08dfd95bf628ddccbd2eb675e686f0296f6727d567bb4f17` |
| [x86_64-pc-windows-msvc](https://github.com/BgaSol/soDeck/releases/download/plugin-system-status-v0.10.1/sodeck-system-status_0.10.1_x86_64-pc-windows-msvc.zip) | 1010253 | `d4f2e41ebd73726c69bf68cfacf1b625ec6873f6780eb35cc0166d6369572e15` |
| [x86_64-unknown-linux-gnu](https://github.com/BgaSol/soDeck/releases/download/plugin-system-status-v0.10.1/sodeck-system-status_0.10.1_x86_64-unknown-linux-gnu.tar.gz) | 1043409 | `74dd5eb15501a6d06280949df99496fa3d7c8859d3f01b1577d6ec76a2c1da1d` |

</details>

# 0.10.0

- 面板在采样结果变化后更新，隐藏时暂停页面查询和读数计时。后台采集仍按原设置进行，返回后显示最新读数。
- 使用核心 API 2.5，要求核心 2.20.0 或更高版本。请先更新核心，再更新插件并重启 SoDeck 生效。

2026-12-25 正式发布 [system-status 0.10.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.10.0)。包来源为 [a771f06](https://github.com/BgaSol/soDeck/commit/a771f068a9aa7887701300faf4c46c46cfb445a4)。[独立打包运行](https://github.com/BgaSol/soDeck/actions/runs/51754841477)通过 Windows x86_64 / ARM64、Linux x86_64 / ARM64、macOS ARM64 的原生构建和包内程序启动、资源、生命周期与退出验证。已核对五份归档和更新清单，发布时关闭 Latest。未执行五平台已安装核心与插件的联合升级测试。

# 0.9.0

- 连接配置切换时结束旧采集，清除平台、设备和计数基线，新目标重新采样。
- 使用 API 2.4 的连接结束约定，要求核心 2.18.0 或更高版本；先更新核心，再更新插件并重启生效。

2026-12-14 已正式发行 [system-status 0.9.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.9.0)，显式使用 `--latest=false`，仓库 Latest 保持核心 2.18.0。包来源 [dbacdd3](https://github.com/BgaSol/soDeck/commit/dbacdd364dfc1ffc4228fb92f3d8f5cd82ca52a2)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/49232270659)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建及包内架构、资源、生命周期、启动/退出全部首次通过。

直接发布同一份草稿归档，仅同步说明和清单 notes；六个公开附件均匿名完整下载，大小/SHA-256、五平台清单与原包一致。[永久附件及原生报告](release-evidence/v0.9.0-assets.json)。[同源源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/49232134629)通过所选检查；本次未重跑升版后实际包的远程组合、正式旧版升级或实体设备专项。未新增生产依赖；Check 实际选择、实现阶段候选及 Windows 深度编辑器剩余专项见[核心版本记录](../../docs/releases/v2.18.0.md)。

# 0.8.0

- 支持简体中文与 English，跟随核心的应用语言，在已打开页面原地切换。
- 本插件的名称、设置、操作反馈与失败说明随独立包携带译文，离线可用；远端内容和用户命名保留原文。
- 使用核心 API 2.3，要求先升级到核心 2.15.0；切换语言不重启插件、不重建连接、任务或编辑草稿。未新增生产依赖。

2026-12-03 已正式发行 [system-status 0.8.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.8.0)，保持非 Latest。包来源 [e84bf68](https://github.com/BgaSol/soDeck/commit/e84bf6803d59e0c846285670cf97575caf33e935)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/47000266242)的五个平台原生构建、包内语言资源/回调、架构、生命周期与启动/退出全部通过。直接发布同一草稿归档，仅更新说明文字和清单 notes；六个附件匿名完整下载的大小/SHA-256及五平台更新清单均一致。[永久附件及原生报告](release-evidence/v0.8.0-assets.json)。

本次[完整源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/47002632201)通过；原包与检查源码的等价范围、初次失败修正和[五平台实际远程组合](https://github.com/BgaSol/soDeck/actions/runs/47003716233)范围统一见[核心版本记录](../../docs/releases/v2.15.0.md)。该远程组合不包含本插件，独立实际包和源码业务的通过结果分别保留。

未执行 netem、物理 IME/DPI/读屏、实体 Touch Bar、真实注销登录、正式旧版实际安装升级或全部远端系统组合。

# 0.7.3

- 剪贴板 SDK 在失焦、隐藏、冻结、移窗及连接上下文改变后取消迟到操作，避免旧请求影响新页面。
- 更新随包剪贴板 SDK，保持采集、显示和共享行为。

核心 API 保持 2.2，未新增生产依赖；建议先更新核心 2.13.0，插件更新后重启生效。

包来源 [869a9ca](https://github.com/BgaSol/soDeck/commit/869a9cae6b3f716ecbee250269ffee6cfccf20c7)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/46638435021)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源、包内生命周期与启动/退出全部通过。[同源完整源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/46638382951)通过，范围与重试见[核心记录](../../docs/releases/v2.13.0.md)。

正式发行 [system-status 0.7.3](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.7.3)直接发布同一份草稿的五个原生归档及更新清单；发布前仅同步 notes，保持非 Latest。六个公开附件均匿名下载验证大小/SHA-256，五平台清单与归档一致，仓库 Latest 保持核心 2.13.0。[永久附件与原生报告](release-evidence/v0.7.3-assets.json)。

源码实际业务与独立包验收分别记录，核心/终端/文件/网络的远程组合不计为本插件深度实际包远程验收。

本轮不执行 netem、正式旧版升级、真实注销登录、物理 IME/DPI/读屏或全部远端系统组合。

# 0.7.2

- Linux 网络、磁盘和挂载数据改用 procfs-core 0.18.0 解析，保留来源顺序、512 B 扇区换算、内核路径转义和部分扫描语义。
- 补齐特殊接口名、截断/异常计数、挂载编号溢出及后台采集回归；不改变采集周期、显示、共享或核心 API 2.2。

要求核心 2.12.0 或更新版本；更新插件并重启后生效。

包来源 [b37e0e5](https://github.com/BgaSol/soDeck/commit/b37e0e56fcdf56063a82fc415c8a66ac75022bfe)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/46572953085)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源、包内握手、生命周期及退出全部通过。[同源完整 Check](https://github.com/BgaSol/soDeck/actions/runs/46572941524)的五平台插件源码、工程脚本、真实 OpenSSH 采集、UI 和组件通信通过，netem 明确跳过；同轮其他组件的失败重试见[核心记录](../../docs/releases/v2.12.2.md)。正式发行 [system-status 0.7.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.7.2)使用同一份草稿的五个原生归档及更新清单，发布前只同步 notes，显式非 Latest；[永久附件与原生报告](release-evidence/v0.7.2-assets.json)。

发布后匿名下载六个公开附件，大小与 SHA-256 全部匹配，五平台更新清单与原生归档一致，仓库 Latest 保持核心 2.12.2。

不把核心/终端/文件/网络的实际远程包组合算作本插件的深度远程组合；本轮不执行 netem、正式旧版升级、真实注销登录、物理 IME/DPI/读屏或全部远端系统组合。

# 0.7.1

- 修复 POSIX 采集分隔换行被当作数据记录，导致 Linux 磁盘计数、网卡身份/IP 与挂载完整扫描失败的问题。
- 统一在协议分段处移除脚本添加的一个换行，保留真实空白与严格字段检查；继续按来源保留旧值、历史缺口和恢复预热。
- 补齐原始协议、逐项来源、连续状态及挂载/容量共享清理回归；Linux/macOS 原生脚本与真实 SSH 验收不再只判断组内部分成功。

要求核心 2.12.0 的 API 2.2；未新增生产依赖或核心接口。更新插件并重启后生效，本轮核心不升版。

包来源 [ed4ef8e](https://github.com/BgaSol/soDeck/commit/ed4ef8e4367f5b5bc5d57954cdc1f09ec2423334)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/46040653359) 的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生归档、架构/资源、包内握手、生命周期和退出全部通过。发行 [system-status 0.7.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.7.1) 使用同一草稿的五份程序归档及更新清单，显式非 Latest；清单仅同步 notes。[永久附件与原生报告](release-evidence/v0.7.1-assets.json)保留来源与公开下载摘要，仓库 Latest 保持核心 2.12.1。

[最终同源 Check](https://github.com/BgaSol/soDeck/actions/runs/46040650973) 的五平台插件 Rust、工程脚本、Linux 实际 OpenSSH/后台采集、UI 和三插件通信通过；Linux 两架构及 macOS 原生测试实际执行生产采集脚本，逐项验证来源。独立 browser/desktop 与 netem 任务按改动选择跳过，不记为通过。本机另通过格式/类型、234 项工程脚本、42 项插件 Rust、Windows OpenSSH 及三插件共享；最终 Actions Windows x86_64 归档通过三主题七宽度 UI 回归。

真实 Ubuntu 设备使用生产代码生成的只读命令，经同一实现的 decode/apply/Publisher 验证，恢复 7 个磁盘/分区、9 个接口、12 个地址与完整挂载扫描，第二轮磁盘速率及共享 complete 通过。[脱敏设备证据](release-evidence/v0.7.1-device.json)保留方法与限制；未替换用户当时运行的旧插件，未操作鼠标或修改远端配置。

首轮候选 [f249a4c](https://github.com/BgaSol/soDeck/commit/f249a4cd7bb3fc86619611578552e48fd2bab890) 的 [Check](https://github.com/BgaSol/soDeck/actions/runs/46040210811) 与[打包](https://github.com/BgaSol/soDeck/actions/runs/46040215441)在发布前主动取消：复核发现旧容器测试辅助每轮重建简化状态，接口断言应在拓扑当轮执行。修正仅涉及测试，最终归档重新按上述最终提交构建；首轮候选未发行。

两个依赖 Linux 容器/Snap 挂载夹具的专项本轮未执行，本机 Rust 将其标为 ignored；原生 Linux 真实采集另行通过。未执行 netem、正式旧版线上升级、全远端系统矩阵、新一轮原生远程包组合或物理 IME/DPI/读屏专项；包内进程验收不代表这些范围通过。

# 0.7.0

- 系统状态改为紧凑卡片，读数、收发与读写速率横排，存储路径/容量条/占比同排；三主题沿用宿主角色，多巴胺保留暖底与结构描边。
- 采集状态、真实更新时间与采样间隔常驻底栏；正文独立滚动，网卡当前项和下拉列表完整显示已读取 IPv4/IPv6。
- 页面调度、DOM 呈现和网卡弹层分离；固定读数与旧值说明插槽，保留容量节点、焦点和展开状态，阻止旧连接控制错误污染新连接。
- 首次打开磁盘与设备卡展开，后续尊重已保存状态；完整诊断、历史缺口、容量告警和内存口径继续保留。

要求核心 2.12.0 的 API 2.2；未新增核心 API 或生产依赖，未改变后台采集和文件插件容量共享。先更新核心，再更新插件并重启；本轮核心不升版。

包来源 [95ec89b](https://github.com/BgaSol/soDeck/commit/95ec89b4416b6782f36230d4c7cc8b889ae3f70a)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/46000435679) 的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生归档、架构/资源、包内握手、生命周期和退出全部通过。发行 [system-status 0.7.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.7.0) 使用同一草稿的五份程序归档及更新清单，显式保持非 Latest；清单仅同步 notes。[永久附件与原生报告](release-evidence/v0.7.0-assets.json)保留来源和公开下载核对。

[同一来源 Check](https://github.com/BgaSol/soDeck/actions/runs/46000368859) 全部选中检查通过，覆盖五平台源码、格式/类型/工程脚本、Linux 浏览器 UI、Windows SSH、普通 Linux 业务和三插件通信。本机 234 项工程脚本、36 项插件 Rust 测试、真实 OpenSSH 采集及容量共享通过，2 项 Linux 容器专项按本机 Windows 环境忽略。源码、本机归档和最终 Actions Windows x86_64 归档均通过三主题七宽度 UI，包含宽字体 100% 读数、强制颜色、网卡地址、固定底栏、保存/默认展开、滚动恢复、失败旧值、历史缺口与迟到控制错误回归。

未执行 netem、正式旧版线上升级、全部远端系统矩阵或新一轮原生远程包组合；五平台原生包进程验收不等于卡片的原生 WebView 人工体验验收。物理 IME、混合 DPI、读屏、触控板和原生 popover/滚动专项继续由[原生设备计划](../../docs/plans/native-verification.md)保留。

# 0.6.2

- 使用当前 API 2.2 SDK，与核心网络故障契约保持一致，既有业务行为沿用。

要求核心 2.12.0 的 API 2.2，先更新核心，再更新所需插件并重启。未新增生产依赖。

包来源 [402883f](https://github.com/BgaSol/soDeck/commit/402883f3f5734617c811eca36570437d33fb675a)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/45981326216) 的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生归档、架构/资源、包内握手、生命周期和退出全部通过。正式发行 [system-status 0.6.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.6.2) 共六个附件，显式保持非 Latest；发布同一份原程序归档，更新清单仅同步 notes。[永久附件与原生报告](release-evidence/v0.6.2-assets.json)。

[本轮完整源码与业务 Check](https://github.com/BgaSol/soDeck/actions/runs/45982596258) 通过；包来源、SDK/锁文件及测试夹具修正的等价范围和初次失败记录统一见[核心版本说明](../../docs/releases/v2.12.0.md#验证与发行)。本组件不在原生远程包组合工作流中，源码普通业务和独立包验收分别记录，不推定全部远端系统/Engine 已验。

未执行 netem、物理 IME/DPI/读屏、真实注销登录、正式旧版实际升级或全部 Docker 远端组合。

# 0.6.1

- 使用唯一当前 API 2.1 SDK，与核心文件传输契约保持一致，业务行为沿用。

要求核心 2.10.0 的 API 2.1，先升级核心再升级插件并重启。

包来源 [`e2b0a10`](https://github.com/BgaSol/soDeck/commit/e2b0a108941387969c30357ce7a014c8387959f4)；[原始独立打包](https://github.com/BgaSol/soDeck/actions/runs/45951495968) 五平台原生构建与实际包生命周期/退出验证全部通过。[本次来源 Check](https://github.com/BgaSol/soDeck/actions/runs/45951435357) 的 SDK/插件源码与相关普通业务通过。正式发行 [system-status 0.6.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.6.1) 共六个附件，非 Latest；[附件摘要与来源](release-evidence/v0.6.1-assets.json)永久保留。

独立包和普通业务通过，不将核心/终端/文件/网络的原生组合结果算作本插件深度远程组合。

# 0.6.0

- 补齐远端 macOS 的内存使用率、已用/可用量与历史，以及磁盘设备选择和独立读写速率；内存可回收余量明确标记估算并解释口径。
- 显示 macOS 接口的 IPv4/IPv6 和链路状态；修复无硬件地址时网络计数错列、停用接口名称失配与默认接口误选。
- 补齐 APFS 类型、只读属性和系统挂载分组，保留根卷/Data 与真实容量告警；负载统一为三项数值。
- 平台解析、类型化采样与状态归并分离；各项失败保留旧值和成功时间，历史记录缺口。展示与文件插件容量共享使用同一挂载身份和关联结果。
- 修复断线重连复用视图时仍绑定旧连接的问题，切换到新连接后清理旧历史和计数基线，重新采集。

发行：[system-status 0.6.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.6.0)，保持非 Latest；同轮核心 [2.9.0](https://github.com/BgaSol/soDeck/releases/tag/v2.9.0) 提供连接分享与导入。包来源 [3f3be9c89ba28022ecb89197a6067f90689e6bac](https://github.com/BgaSol/soDeck/commit/3f3be9c89ba28022ecb89197a6067f90689e6bac)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/45842853647)；[来源 Check](https://github.com/BgaSol/soDeck/actions/runs/45842167835)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生归档、架构/资源及包内程序启动、视图挂载/释放与退出均通过。发布同一草稿归档，六个公开附件的大小与 SHA-256 核对见[永久发行证据](release-evidence/v0.6.0-assets.json)。

最终来源 Check 的五平台插件 Rust 测试、格式/类型/脚本、Linux 完整浏览器 UI、真实 SSH 状态采集与三插件通信通过。本地另通过 36 项 Rust 回归（2 项 Linux 容器专项按环境忽略）、Windows OpenSSH 实际采集、三主题七宽度 UI、失败旧值/历史缺口、连接代次重置、键盘和强制颜色回归。macOS 原生源码测试实际执行采集命令；未新增核心 API 或生产依赖。

物理 Apple M1 / macOS 26.7.3 通过 Windows 核心经 SSH 连续采集五分钟，获得 60 轮不同样本，覆盖内存/CPU/网络/磁盘/APFS、隐藏采集、暂停后单轮刷新、恢复及手选接口。该轮重连暴露旧 Context 绑定问题，修复后确定性回归通过；设备随后不可用，修复后的物理重连未复测，不记为通过。[设备证据](release-evidence/v0.6.0-device.json)保留范围与结果。

未执行其他 macOS 版本、外置/多磁盘和硬件移除、全部远端系统矩阵、人工 IME/DPI/读屏、netem 或正式旧版线上升级。macOS 可用内存仍为明确标注的可回收余量估算。临时测试公钥因设备不可用仍留在远端；本机文件删除被策略拒绝，临时私钥已用随机口令加密并丢弃口令，原有认证未改变。

# 0.5.0

- 迁移 API 2.0 完整会话目标、exec/环境探测、共享状态及页面 SDK，移除旧目标投影和能力降级。
- 保留采样、历史、文件系统容量及终端目录协作，远端服务不可用继续明确报告。
- 插件包携带自身 SVG 图标和 SDK 资源，独立分发；需要核心 API 2.0，API 1 核心无法加载。

发行：[system-status 0.5.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.5.0)，保持非 Latest；核心 2.0.0 为仓库默认入口。包来源 [e973109dcfc21d1f55a4ab1ba62245cf7406b0f4](https://github.com/BgaSol/soDeck/commit/e973109dcfc21d1f55a4ab1ba62245cf7406b0f4)；[原始独立打包](https://github.com/BgaSol/soDeck/actions/runs/45009311491)的 Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 原生构建、架构/资源、包内挂载/释放与退出均通过。直接发布同一草稿，六个公开附件匿名下载大小和 SHA-256 全部核对。

[源码及业务检查](https://github.com/BgaSol/soDeck/actions/runs/45010797487)通过；类型/格式、211 项脚本、核心 UI 和六插件回归、本地终端输入/十万行历史、文件编辑、状态图表、三插件协作、真实 SSH/Docker Engine/MCP pipe/PTY 与 1 GiB 上传覆盖受影响链路。本组件未参与终端/文件/网络的五平台原生远程组合，包内进程验收与真实远端/Engine 业务分别记录。

旧版 0.4.9 → 0.5.0 的[原始五平台升级](https://github.com/BgaSol/soDeck/actions/runs/45013661444)中 Linux 两架构与 macOS 通过；Windows 安装夹具假定临时目录导致安装后找不到程序，修正为明确当前用户安装并核对登记后，[x64](https://github.com/BgaSol/soDeck/actions/runs/45014572675)与[ARM64](https://github.com/BgaSol/soDeck/actions/runs/45014577999)补测通过。五平台确认旧 API 程序不执行、登记/启用意图/设置和数据标记保留，下载后切换到新版本并运行。先升级核心并重启，再更新插件并按提示重启。

[永久证据](release-evidence/v0.5.0-assets.json)保留包来源、五份原包报告、公开附件摘要及逐平台升级来源。netem、物理 IME/DPI/读屏、已认证 Codex CLI、全部远端系统/Engine 组合未执行；深度编辑器等既有专项继续单独维护。

# 0.4.9

- 正常采集和状态文字不再反复淡化，保留真实读数、告警样式与详情揭示；隐藏或卸载后不启动迟到动效。
- 复用现有 DOM、CSS 与 WAAPI，未新增生产依赖或核心 API。

包来源：[d88a62f05a841cde078dfa38e8f6ebb55303b7a5](https://github.com/BgaSol/soDeck/commit/d88a62f05a841cde078dfa38e8f6ebb55303b7a5)；[来源完整 Check](https://github.com/BgaSol/soDeck/actions/runs/43914640450)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/43914671346)。同一最终提交完整 Check（all，不含 netem）通过，覆盖五平台核心/插件源码、工程脚本、Linux 浏览器、Windows 桌面及 SSH、真实 SFTP/PTY、网络、系统状态、Docker 和组件通信。

Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生独立归档、架构/资源及包内程序握手、生命周期与退出通过。

发行：[system-status 0.4.9](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.4.9)，非仓库 Latest。发布原始 run 的同一草稿归档，不重建或覆盖正式版本程序包；更新清单 notes 与 Release 说明一致。[永久发行证据](https://github.com/BgaSol/soDeck/blob/main/plugins/system-status/release-evidence/v0.4.9-assets.json)保留来源、原生报告、附件摘要和匿名公开下载核验。

netem、正式旧版到本版的线上升级、原生文件剪贴板/默认应用/深度编辑器专项，以及新增真实 IME、DPI、读屏、触控板和多屏设备验证未执行。浏览器中间帧与原生业务通过不等于五平台人工逐帧体验验收。 系统状态未重做全部远端操作系统矩阵，不属于原生远程包组合入口。 GitHub hosted Runner 容量不足导致任务未启动时，只重试失败平台及后续汇总，保留其他成功产物；具体次数见发行证据。

# 0.4.7

- 详情展开、容量条和新出现的存储项目有短暂过渡，采集、断线、过期和空间告警变化有反馈。数值、采样时间和图表缺口不插值或补造。
- 统一控件和浮层节奏，减少动态效果与隐藏页面停止效果，未新增生产依赖。

包来源：[33f001452488c7d57f8014a98fee587599a46478](https://github.com/BgaSol/soDeck/commit/33f001452488c7d57f8014a98fee587599a46478)；[来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43847374906)；[原始独立打包与实际包验收](https://github.com/BgaSol/soDeck/actions/runs/43847500729)。

Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生归档、架构/资源、包内程序握手、生命周期与退出均通过；来源 Check 的五平台源码及相关业务和 UI 回归通过。

发行：[system-status 0.4.7](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.4.7)。使用上述原始 run 的同一草稿归档，不重建或覆盖正式版本的程序包；更新清单的 notes 与 Release 说明保持一致。永久来源、原生报告、附件摘要和公开下载核验见[发行证据](release-evidence/v0.4.7-assets.json)。

netem、旧版到本版的线上升级、原生文件剪贴板/默认应用/深度编辑器专项，以及新增真实 IME、DPI、读屏、触控板、多屏设备验证未执行，不计为通过。 系统状态未重做全部远端操作系统矩阵；不属于原生远程包组合入口。

# 0.4.6

- CPU 与内存合并为一张趋势图，共用五分钟时间轴和 0–100% 刻度；并排保留当前读数、CPU 峰值与内存容量。
- CPU 实线、内存虚线，指针与键盘游标同时读取同一观察时刻；缺失样本显示缺口，单项历史仍可查看，采集详情按共同时间列出两项数据。
- 三主题及 160–480px 面板保持刻度、线型与读数可辨，极窄面板缩减字号，标签可换行以容纳不同平台字体的 100% 读数；强制颜色模式不依赖颜色区分曲线。

未新增生产依赖，核心 API、远端采集和采样频率保持兼容。本机格式/类型、183 项脚本、30 项插件 Rust 测试、Windows 原生插件构建、真实 OpenSSH 采集和三插件联动通过。三主题七宽度 UI 回归通过，包括共同游标、错开时间、单项历史、全缺口、系统及宽字体下的 100% 读数、强制颜色及既有文件系统/网络/生命周期行为。

包来源：[a506cb27612cb10b2569762f3bb011eb61e8f855](https://github.com/BgaSol/soDeck/commit/a506cb27612cb10b2569762f3bb011eb61e8f855)；原始独立打包与验收：[43807659968](https://github.com/BgaSol/soDeck/actions/runs/43807659968)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生归档的架构、摘要、资源、初始化、视图创建/释放与退出全部通过。下载最终五份归档和验证报告，核对来源、run、SHA-256、Release 附件与更新清单；Windows x86_64 最终归档再次通过生命周期与三主题七宽度界面回归。

[最终来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43807639010) 的脚本、真实 Linux 采集、系统状态界面及三插件共享联动通过。相同后端与依赖的五平台 Rust 测试在[首次来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43806585597) 通过；该轮 160px 的 Linux 100% 读数溢出使 UI 失败，整轮不记为全绿。已用宽字体在本机复现并增加边界回归，修正仅涉及样式、测试和说明。首份[未发行候选](https://github.com/BgaSol/soDeck/actions/runs/43806601235) 已撤销，正式附件全部来自最终原始 run。

发行：[system-status 0.4.6](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.4.6)，按用户要求标为 Latest。发布前仅同步说明与更新清单的验收记录，五份程序归档沿用原始 run；启用中的插件升级在重启后生效。

未执行历史版本在线升级、netem、五平台远程包组合或人工 IME/DPI/Wayland 与生产服务器专项；源码、固定数据浏览器和包生命周期验证不代替这些设备验收。

# 0.4.5

- 文件系统默认显示根卷、主要存储和真实容量告警；正常 boot 分区与系统运行挂载收进“其他挂载”，容量偏紧时自动显示。
- 已确认只读 SquashFS 镜像的正常 100% 不再提示空间偏紧；运行挂载 0/0 显示容量不适用。未知元数据保守显示，普通只读数据盘不自动豁免。
- 改用两行容量概览和可展开详情，保留完整路径、实际观察时间、焦点与展开状态；分类先于分页，完整共享挂载不受界面隐藏影响。

不新增生产依赖，核心 API 与共享主题契约保持兼容。本机格式/类型、核心测试、183 项脚本、正式前端构建、30 项插件 Rust 回归、三主题 160–480px UI、真实 Windows OpenSSH 采集和三插件联动通过。另在隔离 Ubuntu 22.04 中挂载真实 core20 Snap 3015、ext4 数据盘/boot、tmpfs 和 ramfs，GNU 与 BusyBox 采集均验证了镜像中性展示、0/0 不适用和 boot 风险提升；共享夹具保留全部 14 项挂载与容量。

包来源：[191179de6d2d02ffb4e8395b7af0269e656b3e4a](https://github.com/BgaSol/soDeck/commit/191179de6d2d02ffb4e8395b7af0269e656b3e4a)；原始独立打包与验收：[43804139007](https://github.com/BgaSol/soDeck/actions/runs/43804139007)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生归档的架构、摘要、资源、初始化、视图创建/释放与退出全部通过。下载最终五份归档和验证报告，核对来源、run、SHA-256、Release 附件与更新清单；Windows x86_64 最终归档再次通过生命周期和三主题七宽度界面回归，包括后台风险提升时跨分组移动的详情节点与键盘焦点保留。

[最终界面来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43804136787) 的插件格式、真实 Linux 采集、系统状态界面及三插件共享联动通过。后端、核心与依赖在此前[源码 Check](https://github.com/BgaSol/soDeck/actions/runs/43802703300) 的五平台原生源码任务及普通业务任务通过；最终提交只补界面焦点及对应回归，后端和依赖文件没有变化。前轮终端搜索的中间批次断言失败，整轮不记为全绿，重试随后因界面提交取消。首个[未发行候选](https://github.com/BgaSol/soDeck/actions/runs/43802704923) 已撤销，正式附件均来自上述最终原始 run。

发行：[system-status 0.4.5](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.4.5)，按用户要求标为 Latest。发布前仅同步说明和更新清单的验收记录，五份程序归档沿用原始 run；启用中的插件升级在重启后生效。

未把 Linux 容器当作真实 OpenWrt/Dropbear、Windows Server/macOS/BSD 远端或人工 IME/DPI/Wayland 设备验证；未执行历史版本在线升级或 netem。

# 0.4.4

- 插件客户端使用标准库有界逐行读取，保留超长控制帧立即退出，Interrupted 自动重试；采集和视图生命周期保持原有契约。

未新增或升级生产依赖，核心 API 与 RPC 字段保持兼容。

包来源：[90d49f4c7ef509f89025696a71ddddebfec99d51](https://github.com/BgaSol/soDeck/commit/90d49f4c7ef509f89025696a71ddddebfec99d51)；原始独立打包与验收：[43083468147](https://github.com/BgaSol/soDeck/actions/runs/43083468147)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五平台原生归档的架构、摘要、资源、初始化、视图创建/释放与退出全部一次通过。

[来源 Check](https://github.com/BgaSol/soDeck/actions/runs/43083351828) 的五平台源码、普通远端采集/进程以及真实 CSSOM 三主题界面回归通过。

发行：[system-status 0.4.4](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.4.4)，非 Latest。六个附件沿用原始 run，发布前只同步说明与更新清单的验收记录，五份程序归档字节保持不变。未执行本版历史版本升级、五平台远程包组合、netem、生产服务器或真实 IME/DPI/Wayland 专项。

# 0.4.3

- 构建与实际归档验收分任务执行，失败复验保留原包。
- 原生归档统一检查资源、初始化、视图生命周期和退出；发布前绑定来源与摘要，拒绝覆盖不同内容的同版本附件。
- 插件 API 与在线更新协议保持兼容。

包来源：[a52157346409d4457c4b00b5bbd3364df86df36c](https://github.com/BgaSol/soDeck/commit/a52157346409d4457c4b00b5bbd3364df86df36c)；原始打包与验收：[42914271714](https://github.com/BgaSol/soDeck/actions/runs/42914271714)。Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 全部原生构建，最终归档的摘要、资源、初始化、视图释放和退出通过；上传与验收独立执行。

[来源提交 Check](https://github.com/BgaSol/soDeck/actions/runs/42914202961) 全部通过，包含五平台核心/插件/共享客户端源码测试及相关浏览器、SSH/SFTP、终端、网络、Docker、通信回归。

发行：[system-status 0.4.3](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.4.3)，非 Latest。[真实正式版升级 0.4.2 → 0.4.3](https://github.com/BgaSol/soDeck/actions/runs/42919816802) 五平台通过，宿主固定为核心 0.23.1，验证下载校验、升级前原进程保留、重启激活及设置/服务器资料保留。没有将源码或包生命周期测试算作生产服务器、真实 IME/DPI/Wayland 或所有设备兼容验收。

# 0.4.2

- 合并服务器概况和刷新/暂停操作，去掉插件内部重复的“系统状态”标题；网卡选择器改为全宽，当前项和每个选项显示全部 IP，长 IPv6 换行，移除曲线下单独的地址行。

该次本机核对通过类型/核心格式、正式前端、106 项脚本回归、插件格式和 23 项 Rust 测试；重新构建 Windows x86_64 独立包，其实际归档的初始化、挂载、暂停、释放和退出通过。包内固定数据 UI 覆盖三主题、160–480px、全部地址/长 IPv6、键盘选择与退出、重挂载、刷新保留焦点、44 接口滚动、设备移除/空列表和旧 Context 预热。

本版已独立发行，启用中的插件升级在重启后生效。既有采集器和远端平台限制保持。详细历史见[实施记录](https://github.com/BgaSol/soDeck/blob/8115fdcd5bed4108021a729da605fbde77afc2af/docs/implementation-system-status.md)。

包来源：[`fcf4f44`](https://github.com/BgaSol/soDeck/commit/fcf4f446d0e588c16da2187473c2c22a63d31f7c)；原始独立打包：[Package plugin #42883705770](https://github.com/BgaSol/soDeck/actions/runs/42883705770)；发行：[system-status 0.4.2](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.4.2)，本插件最新正式版本。五平台均为原生产物，下载原五份归档并核对 SHA-256、更新清单、包内版本、UI 入口及架构，直接发布同一草稿的六个附件。[Check #42885519869](https://github.com/BgaSol/soDeck/actions/runs/42885519869) 与 [Docker 补测 #42887442456](https://github.com/BgaSol/soDeck/actions/runs/42887442456) 对相同产品源码的五平台 Rust 及相关普通业务复验通过，后续仅修正测试，插件程序未改变。

五平台各自解包并验证实际程序初始化、挂载、暂停、释放及退出。系统状态不在远程包组合入口内；未重复真实 GNU/BusyBox 设备、Windows Server/macOS/BSD 远端、历史版本在线升级或全平台人工桌面专项。

发布标签触发的[重复打包 #42888190464](https://github.com/BgaSol/soDeck/actions/runs/42888190464) 已取消，不是发行来源；原六个附件的 ID、大小与摘要保持不变。

# 0.4.1

共享客户端使用固定 Base64 库，保持既有采集、设置和核心 API。

独立分发；启用中的插件升级在重启后生效，核心安装包不包含插件。

包来源：[0abaf3e8ccc2045e437dac723d898eca87759f6c](https://github.com/BgaSol/soDeck/commit/0abaf3e8ccc2045e437dac723d898eca87759f6c)。原始五平台打包：[42779063699](https://github.com/BgaSol/soDeck/actions/runs/42779063699)，均使用原生产物，包内进程启动、生命周期和退出通过。

[Check 42807748154](https://github.com/BgaSol/soDeck/actions/runs/42807748154) 复验相同插件业务源码的五平台测试和真实业务；后续核心修复不修改这份插件程序。下载原五份归档及清单，核对版本、原生架构、SHA-256 和更新地址；Windows x86_64 原归档再次通过实际包进程测试。直接发布原六个附件。

未重复历史版本在线升级、用户生产服务器或全平台人工界面操作。正式发行：[system-status 0.4.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.4.1)，非 Latest。

# 系统状态插件

## 0.4.0

接入核心 0.17.0 的工作台与 UI v2。系统状态可在侧栏、中央或独立窗口显示，移动与隐藏复用同一采集实例；候选只读，正式激活后接管界面输入，局部关闭返回其他有效工作台。

逻辑创建与界面读取分开，保留既有采集、历史和挂载容量发布。请先升级核心，再升级插件并重启；核心 API 主版本保持 1，没有新增生产依赖。

包来源：[`7a3747e`](https://github.com/BgaSol/soDeck/commit/7a3747e009bf0ee51ec5be5d1ba8c72dc678cf2d)；原始独立打包：[Package plugin #42573214753](https://github.com/BgaSol/soDeck/actions/runs/42573214753)；发行：[system-status 0.4.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.4.0)，非 Latest。五平台原生包与包内进程生命周期验收通过；本次五平台远程包组合只包含终端、文件和网络，系统状态与核心组合另在 Windows 四插件实包验证。源码、实际验证与跳过范围统一见[核心 0.17.0](../../docs/releases/v0.17.0.md)。远端 macOS/BSD、Windows Server/其他默认 shell 与 Linux Docker 采集专项未重复。

## 0.3.0

在既有后台采集中通过核心可选 `sharedState.v1` 发布挂载拓扑与容量，供文件侧栏标注。Linux 使用独立完整 mountinfo；Windows 固定本地卷、macOS/BSD df 声明部分覆盖。挂载身份变化撤销旧容量，容量保留自身采集时间；部分扫描缺项不会误报卸载。

共享发布使用有界缓存与最新意图 CAS 重试，不加快采样、不阻塞采集锁。修复 Windows EncodedCommand 超过 cmd.exe 字符上限的问题，改为发送当前采集组。原面板与采集可以独立工作，完整联动需核心 0.13.0 与文件 0.5.0，没有新增生产依赖。

本机 23 项源码、真实 Windows 采集和三插件组合通过；Linux Docker 专项未重复。五平台原生源码与包内 initialize、重复 mount、pause、dispose、shutdown 和资源通过；Linux x86_64 真实采集与文件挂载容量联动通过。另从草稿下载 Windows 包，随真实核心验证关闭取消与退出。

包来源：[`dfdb826b0cedbe07323450692acc21bdc657bfca`](https://github.com/BgaSol/soDeck/commit/dfdb826b0cedbe07323450692acc21bdc657bfca)；原始打包：[Package plugin #42506440128](https://github.com/BgaSol/soDeck/actions/runs/42506440128)；源码：[Check #42506353705](https://github.com/BgaSol/soDeck/actions/runs/42506353705)；发行：[system-status 0.3.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.3.0)，非 Latest。五平台远程包组合只包含终端、文件和网络，系统状态与核心组合另外在 Windows 实包验证；远端 macOS/BSD、Windows Server/其他默认 shell 与 Docker 专项未重复。

## 0.2.1

- 顶部系统名旁显示远端 CPU 架构，设备信息增加独立架构项；常见别名统一为 x86_64、ARM64、x86、ARMv7 等。
- Unix 从远端 `uname -m` 读取，macOS 另用 `hw.optional.arm64` 确认 Apple Silicon；Windows 复用 `Win32_Processor.Architecture`，修正单处理器查询结果被展开后丢失 CPU 信息的问题。
- 未读到架构时明确显示“架构未识别”，连接切换后显示待读取；保持既有三主题和窄侧栏布局。

沿用核心 API 1，不新增生产依赖。采集、界面和平台验收见[实施记录](https://github.com/BgaSol/soDeck/blob/8115fdcd5bed4108021a729da605fbde77afc2af/docs/implementation-system-status.md)。

包来源提交：[`a6b85eaebdf339d4099a4b101b834b70f9e6efcf`](https://github.com/BgaSol/soDeck/commit/a6b85eaebdf339d4099a4b101b834b70f9e6efcf)。原始打包：[Package plugin #42475823233](https://github.com/BgaSol/soDeck/actions/runs/42475823233)。发行链接：[system-status 0.2.1](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.2.1)。

Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五个原生归档完成包内程序生命周期与 UI 资源验证；同一来源的 [Check #42475801962](https://github.com/BgaSol/soDeck/actions/runs/42475801962) 通过五平台插件源码和实际本机身份采集、78 项脚本回归及 Linux x86_64 隔离 OpenSSH 与包内 UI。发布前另下载 GitHub Windows x86_64 归档，核对大小、SHA-256、更新清单五平台摘要，重复包内生命周期验证并核对四份生产 UI 源码。

本机 Windows 隔离 OpenSSH、GNU/BusyBox 容器专项、17 项插件源码回归、TypeScript/格式和正式前端构建通过；包内 UI 覆盖三主题、160–480px、ARM64、设备详情、架构缺失和连接切换无观测，独立局部复核通过。详细证据维护在实施记录中。

本次未重复核心包或完整宿主桌面套件，Check 的 desktop/netem 未选择。真实远端 Rosetta 会话、OpenWrt/Dropbear、BSD/其他 Unix 设备尚未验证；Windows Server/不同默认 SSH shell 等既有设备限制继续保留，五平台客户端包通过不代表所有远端系统已验证。

## 0.2.0

- 重新组织右侧状态面板：紧凑服务器摘要、清晰的 CPU/内存读数、网络收发和挂载剩余空间，设备与采集详情按需展开。
- 网络同时展示接收和发送趋势；三个图表支持鼠标悬停与方向键读取历史，采样缺口和断线后的空白不补零。
- 容量达到 85% 时以颜色与“空间偏紧”提示；保留各挂载和数据组真实的最后成功时间。
- 适配宿主浅色、深色和多巴胺主题及 160–480px 侧栏，刷新/暂停入口固定可见。
- 修正刷新失败提示被导航操作清除、首读失败不显示原因的问题；大于 JavaScript 精确整数范围的容量保持整数运算并正确显示单位。
- 连接切换后清空旧读数，按新连接各组成功观测恢复；最近五分钟无有效网络样本时不显示零峰值。

需要核心 0.10.0 起的既有能力；本次不修改核心版本、采集协议、动态周期或后台实例生命周期，不新增生产依赖。

包来源提交：[`cfbf7c9fd7faa868c8b0a066a8c75e0e9bce7ca2`](https://github.com/BgaSol/soDeck/commit/cfbf7c9fd7faa868c8b0a066a8c75e0e9bce7ca2)。原始打包：[Package plugin #42472880934](https://github.com/BgaSol/soDeck/actions/runs/42472880934)。发行链接：[system-status 0.2.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.2.0)。

Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五个原生归档完成 initialize、重复 mount、pause、dispose、shutdown 和包内 UI 资源验证；五份归档与更新清单的摘要一致。发布前另下载 GitHub Windows x86_64 归档核对大小、SHA-256，重复进程生命周期验证并核对四份生产 UI 源码。相同来源的 [Check #42472864180](https://github.com/BgaSol/soDeck/actions/runs/42472864180) 通过五平台插件源码、78 项脚本回归和 Linux x86_64 的真实隔离 OpenSSH 采集及包内界面。

本机 TypeScript/格式、正式前端构建、14 项插件源码回归、隔离 Windows OpenSSH 采集及实际包 UI 验证通过；界面覆盖宿主三主题、160–480px、双向历史与键盘、容量分页和大整数、错误保留、断线旧值、上下文切换无观测及过期/全缺口历史。独立复核评分两项修复已解决，设计规范已落盘。完整证据见[实施记录](https://github.com/BgaSol/soDeck/blob/8115fdcd5bed4108021a729da605fbde77afc2af/docs/implementation-system-status.md)。

本次没有重复 Docker GNU/BusyBox 专项（源码容器专项保持忽略）、远端平台设备验收、核心包或完整宿主桌面套件；Check 的 desktop/netem 未选择。既有采集器平台限制继续保留，五平台客户端包通过不代表所有远端系统已验证。

## 0.1.0

- 新增默认右侧展开的只读系统状态面板，隐藏时后台继续采集。
- 设备规格、动态指标、拓扑及容量分别调度，支持暂停、刷新和五分钟趋势。
- 添加 Linux/OpenWrt、Windows、macOS、BSD 及通用 Unix 的分级采集路径；未知指标明确显示不可用。

需要核心 0.10.0 的 `session.exec.v1` 和 `ui.background.v1`，先升级核心再安装插件。核心安装包不包含插件。

包来源提交：[`fdbd2833631be83a6b45841c7535a356870456ec`](https://github.com/BgaSol/soDeck/commit/fdbd2833631be83a6b45841c7535a356870456ec)。原始打包：[Package plugin #42423046397](https://github.com/BgaSol/soDeck/actions/runs/42423046397)。正式发行：[system-status 0.1.0](https://github.com/BgaSol/soDeck/releases/tag/plugin-system-status-v0.1.0)。

Windows x86_64/ARM64、Linux x86_64/ARM64、macOS ARM64 五个原生归档均完成包内程序 initialize、重复 mount、pause、dispose、shutdown 和 UI 资源验证；发布前另外下载 GitHub Windows x86_64 归档核对大小、SHA-256 并重复包内验证。同一来源提交的 [Check #42423017061](https://github.com/BgaSol/soDeck/actions/runs/42423017061) 全部通过。本机隔离 Windows OpenSSH 与 GNU sh/BusyBox 容器采集通过，完整源码和界面证据见[实施记录](https://github.com/BgaSol/soDeck/blob/8115fdcd5bed4108021a729da605fbde77afc2af/docs/implementation-system-status.md)。

真实 OpenWrt/Dropbear、Windows Server/不同默认 SSH shell、macOS/BSD/其他 Unix 仍待设备验收；macOS/BSD 总内存百分比与部分磁盘 I/O 暂不可用，Windows 网络未映射物理网卡。五平台客户端包通过不代表所有远端系统已验证。
