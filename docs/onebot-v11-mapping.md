# 内部模型 ↔ OneBot v11 映射规格

> 版本：v0.1 · 依据：botuniverse/onebot-11 规范原文

## 1. 类型冲突总表

| 概念 | v11 类型 | 内部类型 | 冲突 | 处理 |
|---|---|---|---|---|
| `user_id` | number (int64) | string | 是 | 见 §2 |
| `group_id` | number (int64) | string | 是 | 见 §2 |
| `message_id` | number (**int32**) | string | **是** | 见 §3 |
| `self_id` | number (int64) | string | 是 | 见 §2 |
| `time` | number (int64) 秒 | float64 秒 | 否 | 取整 |
| `message` | string \| 段数组 | 段数组 | 否 | 见 §4 |
| `retcode` | number | — | 否 | 见 §6 |

## 2. 用户/群 ID 映射

**内部 ID 必须是纯十进制数字字符串**，且在 int64 范围内。

- 内部 `user_id = "123456789"` → v11 `user_id = 123456789`
- 反向：v11 数字 → 内部 string，直接 `to_string()`

**约束**：内部 ID 生成器（雪花 ID）必须保证 < 2^63-1。

**若未来引入非数字 ID**：需在 OneBot 层建立稳定映射表（内部 ID ↔ 数字别名），
不可直接暴露非数字，否则 bot 侧 SDK 解析失败。当前版本不实现此映射，直接拒绝。

## 3. message_id 映射（最严格）

v11 规定 `message_id` 是 **int32**（±2^31），比 user_id 窄得多。

**策略**：内部 message_id 用 int64 雪花，投影到 v11 时取**哈希压缩**：

```
v11_message_id = (internal_id & 0x7FFFFFFF) as int32
```

**必须维护反查表**：`v11_message_id → internal_message_id`，因为 bot 会拿
v11 的 message_id 调 `delete_msg` / `get_msg`，必须能反解回内部 ID。

- 表容量：按最近 N 条（建议 N=100000）LRU，超期返回 `100 Bad Param`
- **碰撞检测**：写入时若该 int32 已被占用且未过期，顺延 +1 直到空位

## 4. 消息段映射

### 4.1 内部 → v11（出站，bot 发消息）

| 内部段 | v11 段 | 转换细节 |
|---|---|---|
| `text` | `text` | 直传 |
| `mention` | `at` | `{ user_id }` → `{ qq: "数字" }` |
| `mention_all` | `at` | `{ qq: "all" }` |
| `image` | `image` | `file_id` → `file`；若有 url 优先 `file: url` |
| `voice` | `record` | 同上 |
| `video` | `video` | 同上 |
| `file` | `file` | `{ file, name }` |
| `reply` | `reply` | `message_id` 走 §3 投影 |
| `face` | `face` | `{ id }` 直传（v11 有此段） |
| `location` | `location` | 字段名一致，直接映射 |
| 未知段 | — | 返回 `10005 Unsupported Segment` |

### 4.2 v11 → 内部（入站，bot 收到事件）

| v11 段 | 内部段 | 转换细节 |
|---|---|---|
| `text` | `text` | 直传 |
| `at` | `mention` / `mention_all` | `qq == "all"` 时转 `mention_all` |
| `image` | `image` | `file` 字段 → `file_id` |
| `record` | `voice` | 同上 |
| `video` | `video` | 同上 |
| `face` | `face` | 保留 id |
| `reply` | `reply` | v11 message_id → 内部 ID（走反查表，查不到则丢弃该段） |
| `json` / `xml` | `text` | 降级为占位文本 `[json]` / `[xml]` |
| `forward` | `text` | 降级 `[合并转发]`（P0 不展开） |
| 未知段 | 原样透传 | 保留 `{type, data}` 不动 |

**注意**：v11 的 `at` 段里 `qq` 可能是 `"all"` 字符串，也可能是数字。
解析时必须先 `to_string()` 再比较。

## 5. 事件映射

### 5.1 消息事件

v11 私聊：
```json
{
  "time": 1700000000, "self_id": 10000,
  "post_type": "message", "message_type": "private",
  "sub_type": "friend", "message_id": 1234,
  "user_id": 10001, "message": [...], "raw_message": "...",
  "font": 0, "sender": { "user_id": 10001, "nickname": "..." }
}
```

内部：
```json
{
  "id": "uuid", "time": 1700000000.0,
  "type": "message", "detail_type": "private", "sub_type": "friend",
  "self": { "platform": "onebot-im", "user_id": "10000" },
  "body": {
    "message_id": "internal-id", "user_id": "10001",
    "message": [...], "alt_message": "...", "sender": {...}
  }
}
```

### 5.2 必填字段兜底

| 字段 | 缺失时 |
|---|---|
| `message_id` | 生成 UUID，日志告警 |
| `user_id` | **拒绝事件**（无法路由） |
| `group_id`（群消息） | **拒绝事件** |
| `sender.nickname` | 用 `user_id` 填充 |
| `time` | 服务端当前时间 |

## 6. 响应格式

### 6.1 成功

```json
{ "status": "ok", "retcode": 0, "data": { ... }, "echo": "<原样返回>" }
```

### 6.2 失败

```json
{ "status": "failed", "retcode": 100, "data": null, "message": "错误描述", "echo": "..." }
```

**retcode 取值**（v11 规范未强制，此处定死）：

| retcode | 含义 |
|---|---|
| 0 | 成功 |
| 100 | 参数错误 / 目标不存在 |
| 102 | 操作失败（权限、被禁言等） |
| 103 | 频控触发 |
| 1400 | 内部错误 |

### 6.3 echo 规则

- 请求带 `echo` 且非空 → 响应必须原样返回
- 请求无 `echo` → 响应不带该字段（不是 `null`）
- WS 场景下 echo 是唯一请求响应配对手段，**不可省略**

## 7. 动作语义映射

本节写明自有平台实现的 v11 动作的自有语义与字段映射。设计原则：**能定义自有
语义的一律实现**（见 architecture.md §5.2）。

### 7.1 `get_group_honor_info` 群荣誉（注册表投影）

请求参数（v11）：

| 字段 | 类型 | 说明 |
|---|---|---|
| `group_id` | number (int64) | 群号，内部投影为字符串 |
| `type` | string | `talkative` / `performer` / `legend` / `strong_newbie` / `emotion` / `all` / `custom.<key>` |

**内部模型**：见 architecture.md §4.2 荣誉注册表。荣誉数据按群存储，
`{ user_id, nickname, time, honor_type_key }`。

**投影规则**：

- `type` 为内置五种之一 → 返回对应荣誉数据
- `type = "all"` → 返回**全部内置五种**的字段（v11 SDK 约定）
- `type = "custom.<key>"` → 返回该自定义类型的荣誉数据（v11 SDK 不识别，忽略）
- `type` 为未注册的 key → retcode `100`

**响应结构**（按 v11 原文字段名，保证 bot 侧 SDK 解析）：

| 字段 | 类型 | 说明 |
|---|---|---|
| `group_id` | number (int64) | 群号 |
| `current_talkative` | object \| null | 当前龙王（type=talkative/all） |
| `talkative_list` | array | 历史龙王（type=talkative/all） |
| `performer_list` | array | 群聊之火（type=performer/all） |
| `legend_list` | array | 群聊传奇（type=legend/all） |
| `strong_newbie_list` | array | 活力新星（type=strong_newbie/all） |
| `emotion_list` | array | 全能玩家（type=emotion/all） |
| `custom_<key>_list` | array | 自定义荣誉（type=custom.<key>/all） |

**空数据规则**：请求类型未覆盖的字段返回**空数组**或**空对象**（不得返回 null，
v11 SDK 对 null 字段处理不一致）。

**自定义荣誉的投影**：自定义类型 key 为 `custom_<key>`，如 `custom_star_contributor`。
内置五种的字段名保持 v11 原文不变，自定义类型仅追加，不改变标准字段。

### 7.2 `send_like` 好友赞

- 参数：`user_id` (number)、`times` (number，默认 1，**每日上限 10**)
- 响应：无 data，成功 retcode 0
- 频控：超上限返回 retcode `103`
- 自有语义：平台点赞计数，按用户按日累计

### 7.3 `set_group_anonymous` / `set_group_anonymous_ban`

- 参数：`group_id` (number)、`enable` (boolean，默认 true)
- 响应：无 data
- 自有语义：群匿名开关 / 匿名用户禁言开关，存储于群设置

### 7.4 `set_group_special_title` 群专属头衔

- 参数：`group_id`、`user_id` (number)、`special_title` (string，空串=删除)、
  `duration` (number，默认 -1 永久)
- 响应：无 data
- 自有语义：群成员头衔，存于成员资料，`duration` 换算到期时间

### 7.5 群管理与信息查询

群管理（kick / ban / whole_ban / admin / card / name / leave / 请求处理）与
信息查询（stranger_info / group_info / member_info / forward_msg / msg /
record / image / can_send_*）直接映射到内部模型对应操作，字段名按 v11 原文，
内部 ID 投影见 §2。各动作的必填参数缺失时返回 retcode `100`。

## 8. 通信层差异

| 项 | HTTP | HTTP POST | 正向 WS | 反向 WS |
|---|---|---|---|---|
| 鉴权 | `Authorization: Bearer` | HMAC-SHA1 `X-Signature` | `Authorization`（upgrade 前） | `Authorization` |
| 事件推送 | 否 | 是（POST 到用户 URL） | 是 | 是 |
| 动作调用 | 是（HTTP 请求） | 否（快速操作用响应体） | 是（WS 消息） | 是 |
| echo 配对 | URL 路径即动作 | 不适用 | **必须** | **必须** |
| 心跳 | 无 | 无 | 可选 JSON 心跳 | 同左 |

**HMAC-SHA1 签名**（HTTP POST）：
```
signature = "sha1=" + hex(hmac_sha1(secret, body_bytes))
```
放在 `X-Signature` 头。注意是**原始 body 字节**，不是解析后重新序列化的 JSON。

## 9. 已知坑位（实现时必查）

1. **int32 溢出**：message_id 投影必须掩码，否则负数字段导致 SDK 异常
2. **at 的 qq 字段**：可能是 `"all"` 字符串或数字，统一转 string 再判断
3. **echo 空字符串**：v11 规定 `echo: ""` 视为无 echo，不返回该字段
4. **raw_message**：CQ 码格式，需从段数组反序列化生成，注意转义 `[` `]` `&`
5. **HTTP POST 响应体**：可返回快速操作数组，不是标准动作响应
6. **WS 单帧上限**：图片 base64 内联会导致超大帧，建议走 file_id/url
7. **心跳间隔**：v11 无强制值，默认 5s，需可配置
