# onebot-im

自有 IM 平台（Rust 服务端 + 安卓客户端 + Web 客户端），对外提供 **OneBot v11** 接口，
让 NoneBot / Koishi / MaiBot 等成熟 bot 生态可直接接入。

## 目标

把平台做成一个合规的 **OneBot v11 实现端**——补齐接口即等于接入整个 bot 生态。

## 交付物

| 组件 | 技术栈 | 状态 |
|---|---|---|
| 服务端 | Rust | 设计阶段 |
| 安卓客户端 | Kotlin | 规划中 |
| Web 客户端 | TypeScript | 规划中 |

## 文档

- [总体设计](docs/architecture.md) — 双协议架构、内部领域模型、接口层范围
- [v11 映射规格](docs/onebot-v11-mapping.md) — 字段映射、ID 降级、段翻译表
- [一致性测试用例](docs/onebot-v11-conformance.md) — 55 条金标准用例（36 条 P0）

## 设计要点

1. **OneBot 是对外适配层，不是内部模型**。内部模型按 v12 形状设计（多平台 self、
   detail_type、段数组），v11 在其上做投影——避免被标准绑死登录/同步/漫游等 IM 能力。
2. **ID 全字符串**，投影到 v11 时转数字；`message_id` 因 v11 规定 int32，需掩码 + 反查表。
3. **明确不实现 QQ 特有接口**（`get_cookies` 等），返回 `10002` 而非假装成功。

## 开发

本阶段仅规格文档。Rust 代码落地后 CI 会自动启用 fmt / clippy / test 任务
（工作流通过检测 `Cargo.toml` 存在与否决定是否运行）。

```bash
# 文档校验
grep -oE '^### (ID|SEG|EVT|API|CONN)-[0-9]+' docs/onebot-v11-conformance.md | sort | uniq -d
```

## 参考

- [OneBot 11 标准](https://11.onebot.dev)
- [v11 ↔ v12 对照](docs/reference/onebot-v11-v12-compat.md) — 两版差异与适配层写法
- [MaiBot 官方实现研读](docs/reference/maibot-implementation-notes.md) — 适配器架构与源码级发现
