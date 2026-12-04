# Docker 端口隧道剩余验收

状态：2026-12-04。端口映射分组、统一计数和分页、整组规则复用、有限双栈地址选择、详情／复制／重新检查和有界选择恢复已经实现。正式行为与契约已迁入 [Docker](../features/docker.md#容器端口隧道)、[网络隧道](../features/network-proxy.md#其他插件的快捷入口)和[插件 API](../plugin-api.md#网络隧道协作契约)。源码和包验证范围进入 Docker／网络隧道各自 CHANGELOG；本文只保留未完成范围，不保留完成方案归档。

## 本次待完成的验收

- 对最终来源提交运行相关源码、集成检查，以及两个插件各自五个平台的原生 package／verify；本地 Windows x86_64 结果不能替代其他目标。
- 真实 Windows OpenSSH／Docker Desktop 流程及隔离 Linux Engine 验证，核对完整容器与组成员、实际 HTTP 字节、复用、来源关闭和资源释放。
- 新旧组件组合的真实包兼容验证；ensure.v1 回归和缺少能力的界面回归不能单独证明所有旧包组合。

本次最需要关注的是临时地址检查：只有实际确认临时 Run 的流、监听和名额退出后，才尝试下一地址或创建普通规则。RPC 未知不自动备选；双目标均明确失败保留首选目标的一条普通规则。它复用原有 Run／tick，并没有另一套监听生命周期。新建前的 Docker 核对不与远端 Engine 构成跨进程原子事务。

## 沿用的远端与设备专项

1. 在真实 IPv6 发布入口、指定非回环网卡发布、rootless Engine 上验证实际字节传输。地址推导、受控核心的进程测试和本机临时端口回收不能替代这些远端环境。
2. Windows Server Windows Engine 与其他 Docker 远端组合沿用[Windows 远端剩余验收](docker-windows.md)，不把客户端五平台包验收视为该远端矩阵通过。
3. 在原生 WebView 中复核跨窗定位、真实键盘／读屏／混合 DPI 和隐藏来源关闭的交互；通用设备范围沿用[原生验收计划](native-verification.md)。浏览器和实际包内进程启动不能替代设备操作。

历史基础功能的发行记录见 [Docker CHANGELOG](../../plugins/docker/CHANGELOG.md#070) 和[网络隧道 CHANGELOG](../../plugins/network-proxy/CHANGELOG.md#050)。历史结果不能代替当前提交的验证。取得环境后将实际结果迁入相关插件 CHANGELOG 并缩减本文；全部完成后删除本文，历史方案通过 Git 查询。

返回[文档索引](../README.md)。
