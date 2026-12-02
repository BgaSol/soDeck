# Linux RPM 发行包

状态：核心 2.14.0 实现已接入，原生包验收与发行待完成。核对日期：2026-12-03；实现基于 `4bfc746`（核心 2.13.3）。

## 目标与验收

为核心增加 Linux x86_64 和 ARM64 的 RPM 安装包，保留 DEB 与 AppImage。仍为五个系统与架构组合；RPM 是两个现有 Linux 目标增加的包格式。核心独立发行，六个插件继续使用现有归档与版本。

交付行为：

- 下一核心版本的同一 GitHub Release 同时提供两个原生 RPM；应用版本仍只由 `src-tauri/tauri.conf.json` 定义。RPM 的标准 release 字段固定为 `1`，随应用版本升级，不另建发行批次。
- 安装使用 `dnf install ./SoDeck-<版本>-1.<架构>.rpm`，由包管理器解析实际运行依赖。安装后具有桌面入口、图标、核心资源及 LICENSE/NOTICE，普通用户能够启动、保存资料、重开并正常退出。
- RPM 的核心升级与 DEB 相同：界面说明通过系统安装方式升级，打开对应 Release；插件保持现有更新方式。Linux 应用内核心更新清单继续指向 AppImage。
- RPM 在同架构的 Fedora 环境中完成实际安装、包内程序运行和卸载，不能仅在 Ubuntu 解包后运行。ARM64 构建和验证都使用原生 ARM64，不以 QEMU 或交叉编译代替。
- 既有版本与 Artifact 的复验继续可用。新源码声明 RPM 后，缺包、缺签名、验收缺失或字节变化必须阻止准备发行草稿。

本次不建设 DNF/APT 软件源，不增加 RPM GPG 签名体系，不改变插件 API、安装目录或用户数据目录。RPM 格式本身不代表所有使用 RPM 的发行版都已兼容。

## 现状与已核实依据

1. [核心配置](../../src-tauri/tauri.conf.json)使用 `bundle.targets = "all"`，但 [Package SoDeck](../../.github/workflows/build.yml)的两个 Linux 构建目标显式传入 `deb,appimage`，正式流水线没有生成 RPM。
2. [core-artifacts.mjs](../../scripts/core-artifacts.mjs)明确列举允许的包与签名；[collect-core.mjs](../../scripts/collect-core.mjs)据此收集产物。[发行脚本](../../scripts/core-release.mjs)严格检查附件、来源与摘要，不能只改工作流的 bundle 参数。
3. [实际包验收](../../scripts/test-core-package.mjs)的 Linux 分支目前只执行 DEB 解包烟测和 AppImage 烟测；[报告汇总](../../scripts/verification-report.mjs)将五平台结果绑定到确切包字节。
4. [原生验收输入解析](../../scripts/resolve-native-inputs.mjs)读取指定提交的核心配置，但包名列表目前来自当前脚本的 `coreNames`。直接让所有版本都必须含 RPM，会破坏旧 Release、固定输入快照及历史 Artifact 的读取。
5. [更新适配](../../src-tauri/src/desktop_updates.rs)已经按 AppImage 环境决定 Linux 是否支持应用内核心安装，RPM 可以复用现有系统安装提示。[登录启动](../../src-tauri/src/login_startup/linux.rs)已接受 `/usr/bin/sodeck`，但失败提示仍只提 DEB。
6. 锁定的 Tauri CLI 2.12.6 已支持标准 RPM：文件名为 `SoDeck-<版本>-1.x86_64.rpm` / `SoDeck-<版本>-1.aarch64.rpm`；从 GTK、WebKitGTK、托盘链接库生成 SONAME 依赖；正式构建的 `createUpdaterArtifacts` 同时为 RPM 生成 `.sig`。依据为该版本的 [RPM 打包实现](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.12.6/crates/tauri-bundler/src/bundle/linux/rpm.rs)、[依赖转换](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.12.6/crates/tauri-cli/src/interface/rust.rs)和[签名入口](https://github.com/tauri-apps/tauri/blob/tauri-cli-v2.12.6/crates/tauri-cli/src/bundle.rs)。不需要新增生产依赖或引入另一套打包器。

## 实施设计与涉及文件

### 1. 构建配置及包清单

- `src-tauri/tauri.conf.json`：显式声明 `bundle.linux.rpm`，固定 `release: "1"`。优先使用 Tauri 自动生成的共享库依赖；仅在真实安装证明有遗漏时补充必要的 `depends`，不照搬 DEB 的发行版包名。
- `.github/workflows/build.yml`：两个 Linux package 目标改为 `deb,rpm,appimage`，同步 verify 中的格式说明。继续复用现有 Ubuntu 22.04 两种原生 runner、一次核心编译及 `core-release-v2` 缓存；RPM 打包使用 Tauri 内置实现，不预先安装 `rpmbuild` 或新增编译矩阵。
- `scripts/core-artifacts.mjs`：新增 RPM 及其 `.sig` 的规范名称、大小与 SHA-256 检查。预期格式按包来源提交的配置确定：旧配置未声明 RPM 时沿用原包列表，新配置声明后必须完整提供 RPM。复用现有来源配置和产物元数据，不建立第二份发行名单，也不以“文件存在才校验”放宽新版本要求。
- `scripts/collect-core.mjs`：从标准 `bundle/rpm/` 收集同名产物，传入本次构建配置生成完整 `core-artifact.json`；保留已有 macOS 文件名映射。

正式构建预计增加两个 RPM 与两个分离签名，Release 附件由 16 个变为 20 个。这里的 `.sig` 是现有 Tauri 分离签名，不等于 RPM 包管理器的 GPG 签名，也不表示 RPM 可以走应用内安装。

### 2. RPM 实际安装与原生包验收

- 在 `scripts/test-core-package.mjs` 的 Linux 分支增加 RPM 验收，建议新增职责单一的 `scripts/test-rpm-package.mjs` 处理 RPM 环境内的安装、运行和清理。复用 `scripts/smoke.mjs`、`scripts/verify-binary.mjs` 及原生 WebView 回归，不再编译产品或安装 npm/Rust 构建依赖。
- 两个 Linux verify job 在本机原生架构运行固定版本和摘要的 Fedora 容器；初始建议 Fedora 44。已确认官方镜像提供 amd64/arm64，但尚未运行产品。实施时固定镜像摘要及仓库 `.node-version` 对应的同架构 Node 运行时，并检查宿主、容器和包的架构一致。
- 容器安装系统验收工具和桌面运行环境，使用 `dnf` 安装原始 RPM，并确认 GTK/WebKitGTK/托盘等依赖通过包声明得到满足。Node、Xvfb、D-Bus 和窗口管理器属于验收工具，不得预装产品共享库来掩盖漏声明的依赖；安装后检查动态链接无缺失。
- 检查 RPM 名称、应用版本、release、架构、依赖、桌面文件、图标及资源；以普通用户运行 `/usr/bin/sodeck`，执行资料保存/重开、更新方式、桌面基础流程和退出；卸载后确认包登记、程序与系统入口清理，用户数据保留。更高层的真实登录、Wayland、多屏和物理输入不由 Xvfb 结果外推。
- 为 RPM 保存独立格式回执，包含原包 SHA-256、Fedora 镜像来源、架构、依赖/安装/运行/重开/卸载结果。`scripts/verification-report.mjs` 在新配置声明 RPM 时要求对应回执通过且与原包一致，两个 Linux 平台报告仍沿用现有 Artifact 名称。任一包验收失败都不能汇总为平台通过。

Fedora 44 是本次拟定的首个 RPM 运行基线。RHEL、Rocky、AlmaLinux、openSUSE 等需分别证明系统库和安装兼容后才能列为已验证目标；不通过放宽依赖或跳过原生运行来宣称支持。

### 3. 发布、复验与升级兼容

- `scripts/resolve-native-inputs.mjs`、`scripts/prepare-native-packages.mjs`：将来源配置中的 RPM 声明传递到预期包校验及固定输入检查。历史来源不要求新附件，新来源缺 RPM 则失败；输入不能被当前工作目录配置替换。
- `scripts/core-release.mjs`：让产物校验消费对应来源的配置。既有上传、摘要一致性及禁止覆盖正式版的实现继续复用，不增加独立 RPM 发布工作流。
- `scripts/release-metadata.mjs`：保留 Linux updater 只选择 AppImage 的逻辑，增加 RPM 共存回归；不向核心更新清单增加伪平台或 RPM 安装入口。
- `scripts/test-release-upgrade.mjs`、`.github/workflows/release-upgrade.yml`：本次无需修改，现有 AppImage/DEB 公开版本对验证保持可执行。首个 RPM 版本验证首次安装、同版重装与资料保留，不编造旧版 RPM；出现第二个正式 RPM 版本时，再接入真实版本对的系统升级专项，届时复用 RPM 安装/重开步骤。
- `.github/workflows/remote-integration.yml` 仍可选择 DEB 作为现有远程业务组合的宿主；本次补包不要求把同一组插件业务按三种 Linux 格式重复执行。其输入解析必须兼容包含 RPM 的新 Release，也必须保留旧 Release 的复验。

下一版本沿用现有 `package → verify → metadata → 草稿`；正式发布前重新完成该核心版本的五平台验收，六个插件不联动发行。已经正式发行的 2.13.3 及其附件不覆盖、不回填，版本号在实际实施和发行时确定。

### 4. 用户提示与正式文档

- `src-tauri/src/login_startup/linux.rs`：将安装位置提示同步为 DEB/RPM；沿用已有稳定安装路径判断。
- `README.md`：只更新 Linux 安装格式与系统包更新说明，属于本次安装方式变化。
- `docs/distribution.md`：补 RPM 两架构、实际验证的发行版基线、依赖、签名含义、验收范围和同 Release 附件规则。
- `docs/development.md`：Linux 本地命令改为 `npm run build -- --bundles deb,rpm,appimage -- --locked`，说明固定 Fedora 验收环境与新增脚本的使用条件。
- `docs/usage.md`、`docs/features/updates.md`、`docs/features/settings.md`：分别同步首次安装导航、DEB/RPM 系统更新及稳定安装位置说明；完整发行规则仍只维护在 distribution 文档。
- `docs/releases/v<实际版本>.md` 及其必要证据：保存包来源提交、原始 run、Release、RPM 原生报告与摘要，以及实际执行和跳过范围。现有 `docs/README.md` 已通过 `plans/` 导航到本计划；实施后仅在新增正式入口时修改索引。

## 实施顺序与验证

1. 在现有 Linux 构建入口先生成两架构 RPM，确认标准名称、资源布局、依赖和签名；用固定 Fedora 环境证明两个原包可由 DNF 安装并以普通用户运行，再固化配置与验收脚本。
2. 接入收集、来源配置传递、历史兼容、原生格式回执和草稿汇总；同步工程入口与工作流，避免只有 CI 能打包。
3. 补充现有工程脚本测试：
   - `collect-core.test.mjs`：两个 Linux 架构的 RPM 与签名从标准目录收集。
   - `core-release.test.mjs`：旧配置仍为 16 个 Release 附件，新配置为 20 个；新配置缺 RPM/签名、摘要变化或格式回执缺失时失败；草稿重试仍复用同一字节。
   - `release-metadata.test.mjs`：DEB、RPM 与各自签名共存时，Linux 更新地址和签名仍属于 AppImage。
   - `resolve-native-inputs.test.mjs`、`prepare-native-packages.test.mjs`：旧正式版/Artifact/固定快照继续可读；新来源严格要求 RPM，不允许配置或来源被替换。
   - `verification-report.test.mjs`：RPM 回执失败、架构错误、原包摘要不一致不能通过。RPM 安装、同版重装、资料重开和卸载由真实 Fedora 集成验收证明。
4. 运行 `npm run check`、`npm run scripts:test`、相关 Rust 测试、工作流 actionlint、文档检查及 `git diff --check`；由改动范围选择现有 Check。新增脚本若需要调整检查映射，同时维护 `scripts/select-checks.mjs` 及其测试，不为本次包格式改动建立新检查框架。
5. 同步正式文档后，为新核心版本运行一次现有五平台打包和实际包验收；Linux 两架构必须包含 Fedora RPM 安装验收，其他三目标完成原有包回归。草稿汇总核对 20 个附件与来源、五份平台报告及 RPM 格式回执；发布复用同一批原包。

当前本机类型/格式检查和 261 项工程脚本测试通过，已接入两架构 RPM 收集、来源配置兼容、AppImage 清单保持及 Fedora 安装回执校验。Fedora 镜像可下载，实际产品安装与五平台 CI、发行公开附件验收尚待本轮完成，不能以本计划或既有版本结果代替。

## 回写与收束

实现过程中按已完成行为同步上列正式文档，发行证据进入实际版本记录；未完成的验证仍保留在本计划。约定范围完成后修复相关引用并删除本计划，不另建完成计划归档。若首次实现与本文的镜像、依赖或兼容判断不同，先核对真实包与产品行为，再更新方案和对应正式规则。
