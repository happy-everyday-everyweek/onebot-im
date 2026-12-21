# 内部模型 ↔ OneBot v11 映射规格

> 版本：v0.1 · 依据：botuniverse/onebot-11 规范原文

## 1. 类型冲突总表

| 概念 | v11 类型 | 内部类型 | 冲突 | 处理 |
|---|---|---|---|---|
| `user_id` | number (int64) | string | 是 | 见 §2 |
| `group_id` | number (int64) | string | 是 | 见 §2 |
| `message_id`（消息事件/API） | number (int32) | string/opaque | 是 | 见 §3.1 |
| `message_id`（撤回通知） | number (int64) | string/opaque | 是 | 见 §3.2 |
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

## 3. message_id 类型与内部映射

OneBot v11 **不是所有位置都统一使用 int32**：

| 出现位置 | v11 类型 | 备注 |
|---|---|---|
| 消息事件的 `message_id` | number (int32) | 普通消息事件 |
| `send_*_msg`、`delete_msg`、`get_msg` 的消息 ID | number (int32) | 与消息事件 ID 对应 |
| 撤回通知中的 `message_id` | number (int64) | 按通知事件原文，不得压成 int32 |

v11 只规定了这些字段的 JSON 整数类型，**没有规定内部 ID 如何投影**。不得把 mask/hash/FIFO/LRU 算法描述成 OneBot 要求。

### 3.1 持久化 alias 要求

如果内部 opaque/string message ID 不能直接表示为 v11 int32，必须由服务端持久层提供稳定 alias：

- 同一内部消息在创建/发出时获得一个合法 v11 int32 alias；alias 与内部 ID 双向映射需持久保存
- `reply`、消息事件、`send_*_msg` 的返回值、`get_msg`、`delete_msg` 必须通过同一 alias store
- 撤回通知字段按 v11 int64 映射，单独区分，不复用 int32 alias
- alias 不得因进程重启或内存缓存淘汰失效；碰撞必须检测，空间耗尽必须显式报错
- in-memory bounded map 只能是缓存，不能作为 alias 的唯一真相来源

本 crate 中的 `MessageIdMapper`（若保留）仅为测试/临时实现，不代表持久化方案；生产 alias store 由服务端数据库实现后再标记完整支持。不得通过掩码截断来声称“可逆”。

### 3.2 JSON/JavaScript 安全边界

v11 要求 int64 字段序列化为 JSON number；JavaScript `Number` 对大于 `2^53-1` 的整数不精确。核心模型必须保留整数精度，面向常见 JS SDK 的 bot-facing user/group/self ID 建议选择 `<= 2^53-1` 的稳定数字 ID，并在产品约束中明确。若要支持完整 int64，需要 alias 或明确接受部分 JS SDK 精度风险；JSON string 不是 v11 number 的兼容替代。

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
| `reply` | `reply` | `message_id` 必须走 §3 的稳定 alias store |
| `face` | `face` | `{ id }` 直传（v11 有此段） |
| `location` | `location` | 内部 `latitude`/`longitude` → v11 `lat`/`lon` |
| 未知段 | — | 返回实现扩展错误（见 §6；非 OneBot v11 标准 retcode） |

### 4.2 v11 → 内部（入站，bot 收到事件）

| v11 段 | 内部段 | 转换细节 |
|---|---|---|
| `text` | `text` | 直传 |
| `at` | `mention` / `mention_all` | `qq == "all"` 时转 `mention_all` |
| `image` | `image` | `file` 字段 → `file_id` |
| `record` | `voice` | 同上 |
| `video` | `video` | 同上 |
| `face` | `face` | 保留 id |
| `reply` | `reply` | v11 int32 message ID → §3 稳定 alias store；找不到时作为坏参数处理，不得悄悄 stringify 成内部 ID |
| `json` / `xml` | `text` | 降级为占位文本 `[json]` / `[xml]` |
| `forward` | `text` | 降级 `[合并转发]`（P0 不展开） |
| 未知段 | 原样透传 | 保留 `{type, data}` 不动 |

**注意**：v11 的 `at` 段里 `qq` 可能是 `"all"` 字符串，也可能是数字。
解析时必须先 `to_string()` 再比较。

## 5. 事件映射

### 5.1 消息事件

v11 普通消息事件的 `message_id` 是 number (int32)，需经过 §3 的持久化 alias store；好友与群撤回通知（`friend_recall` / `group_recall`）的 `message_id` 按 v11 notice schema 是 int64，不能共用这个 int32 投影。事件 `message` 内容可按实现配置使用 CQ 字符串或消息段数组；内部统一转成段数组。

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
| `message_id`（消息事件） | stable alias store 查找并映射；不得临时生成无法回查的 ID |
| `message_id`（撤回通知） | `friend_recall` / `group_recall` 按 int64 数值校验并独立映射，不复用 int32 消息 alias |
| `user_id` | **拒绝事件**（缺失、类型非法或非正数） |
| `group_id`（群消息） | **拒绝事件**（缺失、类型非法或非正数） |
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

**动作 retcode**：OneBot v11 API 概述对通用 `retcode`/`message` 数值未给出统一完整分配表；本项目如用 `100` 参数错误、`102` 操作失败、`103` 频控、`10002` 未支持动作、`10005` 未支持消息段，均属于**实现扩展码**，不可称为 v11 标准码。HTTP action 请求格式错误/未知动作优先按 v11 HTTP 状态码响应；已执行的动作结果按 HTTP 200 + JSON 响应返回。`status=async`、`_async` 与 `_rate_limited` 是 v11 支持的形式，MVP 如暂不实现必须通过明确能力说明拒绝/不宣称完整一致性。

v11 WebSocket 文档的协议/HTTP 错误映射为：1400→400、1401→401、1403→403、1404→404；因此 **1400 不是通用“内部错误”码**。`response::Internal` 等私有错误若保留，需另用文档标明的实现扩展码，不能占用/误释 1400。

### 6.3 echo 规则

- v11 正向 WebSocket 动作请求可带任意 JSON 类型的 `echo`，响应必须原样回传；空字符串、`null`、数字、布尔值和数组/对象都不可丢弃或改型
- 请求完全没有 `echo` 字段 → 响应不带该字段
- WebSocket 场景下 echo 是请求响应配对标识；不得仅按字符串处理或把 `null` 当成字段缺失

## 7. 动作语义映射

本节写明自有平台实现的 v11 动作的自有语义与字段映射。设计原则：**能定义自有
语义的一律实现**（见 architecture.md §5.2）。

### 7.1 `get_group_honor_info` 群荣誉（OneBot v11 标准投影）

WebUI/第一方 API 可以支持任意管理员自定义的荣誉体系；此 v11 action **严格只接受** `talkative`、`performer`、`legend`、`strong_newbie`、`emotion` 或 `all`。`custom.<key>` 和 `custom_<key>_list` 不属于 OneBot v11 规范，不由此 action 暴露。未来如需 bot 读取自定义荣誉，另建明确标为非标准扩展的 action/capability。

请求参数：`group_id` (int64)、`type`（上述五种之一或 `all`）。

标准响应字段：`group_id`、`current_talkative`、`talkative_list`、`performer_list`、`legend_list`、`strong_newbie_list`、`emotion_list`。未请求的 list 按本实现 profile 返回空数组，不得添加自定义 list 字段。

标准对象 schema（按 OneBot v11 原文）：

- `current_talkative`: `{ user_id: int64, nickname: string, avatar: string, day_count: int32 }`
- 其它 `*_list` 项：`{ user_id: int64, nickname: string, avatar: string, description: string }`
- 内部 registered honor 必须经 schema projection 生成标准对象，不得直接复制任意 JSON；缺 ID / ID 非法时动作失败，不得输出空字符串 ID。
- WebUI 配置、内部注册表可以扩展规则、展示名、图标与计算参数，但这不扩展标准 v11 响应 schema。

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

## 8. OneBot v11 通信方式与鉴权

| 方式 | OneBot 角色 | 方向/路径 | 行为 |
|---|---|---|---|
| HTTP | server | `/:action` 或 `/:action/` | GET query；POST JSON 或 urlencoded。无 `action/params` envelope，也无 HTTP echo |
| HTTP POST | client | 对应用配置 URL POST JSON event | 可选 secret 时由 OneBot 对原始出站 body 做 HMAC-SHA1，设 `X-Signature`；响应体是事件特定 quick operation，不是通用 action 响应 |
| 正向 WebSocket | server | `/api`、`/event`、`/`（路径可带结尾 `/`） | `/api` 收 action/params/可选 echo；`/event` 仅推送事件且忽略 response body；`/` 同时做两者；JSON text frame |
| 反向 WebSocket | client | 主动连接应用 URL；API/Event 可分别连，Universal 单连接兼具两者 | 握手 `X-Self-ID`、`X-Client-Role: API|Event|Universal`；连接建立后协议行为与正向 WS 对应；断线按配置重连 |

### 8.1 HTTP 状态码

- token 未配置时不强制鉴权；配置 token 后 header `Authorization: Bearer ...` 或 HTTP query `access_token=...` 可用
- 需要 token 但请求缺少：401；token 无效：403
- POST Content-Type 不支持：406；正文格式错误：400；action 不存在：404
- 已到 action handler 的业务结果（成功或业务失败）通过 HTTP 200 + OneBot response body 返回

### 8.2 鉴权方向

- HTTP/正向 WS：客户端向 OneBot 发送 Authorization header；HTTP 还支持 query fallback
- 反向 WS：OneBot implementation 在**出站握手**向应用 server 发送 Authorization header
- HTTP POST：用户应用验证 OneBot 发来的 `X-Signature`；本实现侧职责是对 event body **签名并发送**，不是接收并验证该 signature

### 8.3 WebSocket echo

- 仅 WS action request/response envelope 使用 echo；echo 是可选的任意 JSON 值，请求带有字段时逐值原样回传
- 缺少 echo 字段才不带 response.echo；`null`、`""`、false、0、array/object 都是已提供值
- WebSocket event push 不是 action response，不要求也不生成 echo

### 8.4 HTTP POST 快速操作

HTTP POST event receiver 的 JSON response 是事件类型相关 quick operation，各字段可选；例如 message event 可指定 reply，request event 可处理请求。它不是标准 action response，也不等价于 WS `/event`（后者只推送、不消费 response body）。

### 8.5 HTTP POST HMAC-SHA1 出站签名

OneBot 以 configured `secret` 为 key，对**即将发送的原始 HTTP body bytes** 计算 `sha1=<lowercase hex>`，放入 `X-Signature`。不得 parse JSON 后重序列化再签名。`onebot-core::sign::sign` 是 signer，不是 verifier。

## 9. 已知坑位（实现时必查）

1. **message ID 上下文**：普通消息/API 的 message_id 是 int32；撤回通知的 message_id 是 int64，不能一概 mask
2. **alias 持久化**：v11 没有规定 mask/hash/LRU；生产 alias 必须在持久层稳定保存，不能把内存缓存作为唯一真相
3. **at 的 qq 字段**：可能是 `"all"` 字符串或整数，统一转 string 再比较；缺失/非法值必须报错，不生成空用户 ID
4. **location 字段**：v11 使用 `lat`/`lon`，内部 `latitude`/`longitude` 必须转换
5. **echo**：任意 JSON 值都要原样回传；空字符串/null 不是“未提供”，只有缺字段才省略
6. **raw_message**：CQ 码格式，需从段数组反序列化生成，注意转义 `[` `]` `&`
7. **HTTP POST 响应体**：可返回事件特定快速操作，不是标准 action response
8. **WS 单帧上限**：图片 base64 内联会导致超大帧，建议走 file_id/url
9. **心跳间隔**：v11 无强制值，默认 5s，需可配置
