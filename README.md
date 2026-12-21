# onebot-im

自有 IM 平台（Rust 服务端 + 安卓客户端 + Web 客户端）的建设目标是对外提供 **OneBot v11** 接口，
让 NoneBot / Koishi / MaiBot 等成熟 bot 生态可直接接入。另设独立的 WebUI 管理端，不与 bot 接入通道混用。

## 目标

把平台做成一个合规的 **OneBot v11 实现端**——补齐接口即等于接入整个 bot 生态。

## 交付物

| 组件 | 技术栈 | 状态 |
|---|---|---|
| 服务端 | Rust | 核心/传输 crate 已有；完整 IM 服务端待实现 |
| 安卓客户端 | Kotlin | 规划中 |
| Web 客户端 | TypeScript | 规划中 |
| WebUI 管理端 | TypeScript | 协议规格已写；实现待做 |

## 文档

- [总体设计](docs/architecture.md) — 双协议架构、内部领域模型、接口层范围
- [v11 映射规格](docs/onebot-v11-mapping.md) — 字段映射、ID 降级、段翻译表
- [一致性测试用例](docs/onebot-v11-conformance.md) — 67 条金标准用例（48 条 P0）
- [WebUI 管理端协议](docs/admin-protocol.md) — 独立管理 API、安全模型、RBAC、荣誉注册与 token 生命周期
- [WebUI 管理端验收用例](docs/admin-conformance.md) — 74 条管理端验收用例（66 条 P0）

## 设计要点

1. **OneBot 是对外适配层，不是内部模型**。内部模型按 v12 形状设计（多平台 self、
   detail_type、段数组），v11 在其上做投影——避免被标准绑死登录/同步/漫游等 IM 能力。
2. **ID 全字符串**，v11 投影按字段类型处理；普通消息/API 的 `message_id` 必须由服务端持久层提供稳定 int32 alias，撤回通知使用独立 int64 语义，不用掩码/hash 冒充可逆映射。
3. **明确不实现 QQ 特有接口**（`get_cookies` 等），返回 `10002` 而非假装成功。

## 开发

当前已有 Rust 核心与传输 crate；完整 IM 服务端、Android/Web 聊天客户端和 WebUI 管理端尚待实现。CI 检测到根目录 `Cargo.toml` 后会运行 fmt / clippy / test。

```bash
# 文档校验
grep -h -oE '^### (ID|SEG|EVT|API|CONN|ADM)-[0-9]+' docs/onebot-v11-conformance.md docs/admin-conformance.md | sort | uniq -d
```

## 参考

- [OneBot 11 标准](https://11.onebot.dev)
- [v11 ↔ v12 对照](docs/reference/onebot-v11-v12-compat.md) — 两版差异与适配层写法
- [MaiBot 官方实现研读](docs/reference/maibot-implementation-notes.md) — 适配器架构与源码级发现
