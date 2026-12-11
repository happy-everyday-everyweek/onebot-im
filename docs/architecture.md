# OneBot IM 平台 · 总体设计

> 版本：v0.1（草案）· 状态：待评审

## 1. 产品定义

自有 IM 平台（类 QQ），同时作为 **OneBot v11 实现端**对外提供机器人接口，
使 NoneBot / Koishi / MaiBot 等成熟 bot 生态可直接接入。

## 2. 交付物

| 组件 | 技术栈 | 职责 |
|---|---|---|
| 服务端 | Rust | 消息路由、存储、第一方客户端协议、OneBot 接口层 |
| 安卓客户端 | Kotlin | 原生聊天界面、推送、多设备同步 |
| Web 客户端 | TypeScript | 浏览器聊天界面 |

## 3. 双协议架构

平台对外暴露**两套协议**，服务端内部共用一套领域模型：

```
┌─────────────┐  ┌─────────────┐
│ 安卓客户端   │  │ Web 客户端   │
└──────┬──────┘  └──────┬──────┘
       │  第一方协议     │
       │  (私有, 全功能) │
       └────────┬───────┘
                ▼
        ┌───────────────┐
        │  Rust 服务端   │
        │  领域模型      │
        └───────┬───────┘
                │  OneBot v11 接口层
                │  (标准, 仅 bot 所需)
        ┌───────┴───────┐
        │  bot 生态      │
        │ NoneBot/Koishi │
        └───────────────┘
```

**关键决策**：OneBot 是**对外适配层**，不是内部模型。内部模型按 OneBot v12 形状设计
（多平台 self、detail_type、段数组），v11 在其上做投影。

**理由**：OneBot 不覆盖登录、多设备同步、消息漫游、已读回执等 IM 必需能力，
内部模型若直接采用 v11 形状，后续扩展会被标准绑死。

## 4. 内部领域模型

### 4.1 标识

| 字段 | 类型 | 说明 |
|---|---|---|
| `platform` | string | 固定 `"onebot-im"`，为未来联邦预留 |
| `user_id` | string | 用户 ID，**字符串**（不透明，勿假设数字） |
| `group_id` | string | 群 ID，字符串 |
| `message_id` | string | 消息 ID，字符串 |

**ID 策略**：内部一律 string。投影到 OneBot v11 时转数字，超出 int64 范围或非数字
的 ID 需降级处理（见 `onebot-v11-mapping.md` §5）。

### 4.2 消息段

内部模型与 OneBot v12 段对齐：

| 类型 | data 字段 | 说明 |
|---|---|---|
| `text` | `{ text }` | 纯文本 |
| `mention` | `{ user_id }` | @ 某人 |
| `mention_all` | `{}` | @ 全体 |
| `image` | `{ file_id, url?, width?, height? }` | 图片 |
| `voice` | `{ file_id, url?, duration? }` | 语音 |
| `video` | `{ file_id, url?, duration? }` | 视频 |
| `file` | `{ file_id, name, size? }` | 文件 |
| `reply` | `{ message_id, user_id? }` | 引用回复 |
| `face` | `{ id, name? }` | 平台表情（自有平台能力，非标准段） |
| `location` | `{ latitude, longitude, title?, content? }` | 位置 |

未知段类型必须**原样透传**，不得丢弃（对应 OneBot 实现应返回 `10005`）。

### 4.3 事件

内部事件统一信封：

```json
{
  "id": "uuid",
  "time": 1700000000.0,
  "type": "message | notice | request | meta",
  "detail_type": "private | group | ...",
  "sub_type": "",
  "self": { "platform": "onebot-im", "user_id": "..." },
  "body": { ... }
}
```

## 5. OneBot v11 接口层范围

### 5.1 必须实现（P0）

- 通信：HTTP、HTTP POST、正向 WebSocket、反向 WebSocket（四种全上）
- 鉴权：`access_token`，HTTP POST 额外 HMAC-SHA1 `X-Signature`
- 事件：消息事件（私聊/群）、通知事件（群成员增减、撤回、戳一戳）、
  请求事件（加好友/加群）、元事件（生命周期/心跳）
- 动作：`send_private_msg`、`send_group_msg`、`send_msg`、`delete_msg`、
  `get_login_info`、`get_group_list`、`get_group_member_list`、`get_friend_list`、
  `get_status`、`get_version_info`

### 5.2 明确不实现（P2，返回 `10002 Unsupported Action`）

QQ 平台特有：`get_cookies`、`get_csrf_token`、`get_credentials`、`set_restart`、
`clean_cache`、`set_group_anonymous*`、`send_like`、群荣誉相关。

**理由**：这些接口语义绑定 QQ，自有平台无对应概念。返回明确错误码优于假装成功。

## 6. 文档清单

| 文档 | 内容 |
|---|---|
| `onebot-v11-mapping.md` | 内部模型 ↔ v11 字段映射、ID 降级策略、段翻译表 |
| `onebot-v11-conformance.md` | 一致性测试用例表（金标准输入/输出） |
| `first-party-protocol.md` | 第一方客户端协议（待写） |

## 7. 待定问题

1. 用户 ID 是否用雪花 ID？影响 v11 投影的可逆性
2. 群成员上限、消息体大小上限需定值（影响 WS 单帧上限）
3. 是否支持 OneBot v12 同时对外（v11 为主，v12 可选）
