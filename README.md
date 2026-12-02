<p align="center">
  <img src="src-tauri/icons/128x128.png" width="88" height="88" alt="SoDeck 应用图标">
</p>

<h1 align="center">SoDeck</h1>

<p align="center">
  <strong>面向运维人员的跨平台服务器工作台。</strong>
</p>

<p align="center">
  在一个工作台中管理服务器连接，按需使用终端、文件、网络隧道、系统状态和 Docker。
</p>

<p align="center">
  <a href="https://github.com/BgaSol/soDeck/releases/latest">下载安装</a> ·
  <a href="docs/usage.md">使用指南</a> ·
  <a href="docs/README.md">查看文档</a> ·
  <a href="#本地开发与贡献">参与贡献</a>
</p>

核心负责桌面工作台、连接会话和插件管理。**核心安装包不包含业务插件**，具体功能通过外置插件按需安装；核心与插件独立安装、独立更新。

## 主要能力

- **服务器管理**：管理、搜索和分组服务器，使用密码或私钥连接 SSH，支持 SSH 与 SOCKS5 混合跳板。
- **多窗口工作台**：按服务器组织工作区，支持标签、分屏、两侧组件栏和工作区拆出、合并。
- **插件管理**：下载官方插件或添加本地插件目录，统一管理启用状态、更新、日志和重要消息。
- **外观与语言**：支持跟随系统、浅色、深色和多巴胺主题；简体中文与 English 可即时切换。

| 官方插件 | 用途 |
| --- | --- |
| 终端 | 复用连接，打开多个远程终端 |
| 文件 | 浏览和管理远程文件，上传下载文件与文件夹，编辑小文本文件 |
| 网络隧道 | 按服务器管理 TCP 转发和 SOCKS5 代理 |
| 系统状态 | 查看服务器设备信息与运行指标 |
| Docker | 查看 Linux Docker Engine 容器、日志与资源快照，执行单容器维护 |
| Agent MCP | 让本机 Codex 等 MCP 客户端连接已保存的服务器，执行调查命令并保存证据 |

## 下载与使用

从 [GitHub Releases 下载核心安装包](https://github.com/BgaSol/soDeck/releases/latest)。

| 系统 | 架构 | 安装包 |
| --- | --- | --- |
| Windows | x86_64、ARM64 | EXE（[安装范围说明](docs/distribution.md#windows-安装范围与图标)） |
| Linux | x86_64、ARM64 | DEB、RPM、AppImage |
| macOS | Apple Silicon ARM64 | DMG |

1. **安装核心**：下载对应系统和架构的安装包，安装并启动 SoDeck。
2. **准备工作台**：没有安装插件时会自动进入插件管理并安装官方插件，完成后点击“重启并开始使用”。已有插件时可在插件页按需管理。
3. **连接服务器**：添加服务器，填写地址、用户名和 SSH 认证资料；连接时核对主机指纹，成功后进入工作台。

插件启用、关闭及已启用插件升级在重启后生效。核心与插件可分别更新；Linux 的应用内升级使用 AppImage，DEB/RPM 使用系统包管理器。

> **凭据存储**：选择记住的密码和私钥口令以明文保存在本机应用数据目录，私钥仅保存路径。详细操作与数据存储说明见 [使用指南](docs/usage.md)。

## 本地开发与贡献

欢迎 [反馈问题](https://github.com/BgaSol/soDeck/issues)、改进文档、验证不同平台的兼容性，或通过 [插件 API](docs/plugin-api.md) 开发需要的插件。

按仓库的 [.node-version](.node-version)、[rust-toolchain.toml](rust-toolchain.toml) 安装工具链，并准备 [Tauri 系统构建依赖](https://v2.tauri.app/start/prerequisites/)。

```sh
npm ci
npm run dev
```

检查、测试与独立打包入口见 [开发指南](docs/development.md)。

## 文档

- [使用指南](docs/usage.md)：安装插件、连接服务器、工作台操作和数据存储。
- [开发指南](docs/development.md)：开发环境、检查、测试和打包。
- [插件 API](docs/plugin-api.md)：核心能力、插件协议和兼容要求。
- [分发文档](docs/distribution.md)：平台产物、在线更新和发布流程。
- [文档索引](docs/README.md)：产品、架构、当前功能、临时计划与版本记录。

## 开源协议

本仓库自有代码和文档（包括核心、官方插件及共享 SDK）采用 [Apache License 2.0](LICENSE)，版权声明见 [NOTICE](NOTICE)。第三方依赖、字体及其他引入资源保留各自的许可证。
