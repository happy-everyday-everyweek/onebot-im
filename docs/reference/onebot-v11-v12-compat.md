# OneBot v11 ↔ v12 兼容性对照

> 来源：botuniverse/onebot-11（11.onebot.dev）、botuniverse/onebot（12.onebot.dev）规范原文，2026-12 核实

## 总体结论

**两版互不兼容（字段名/类型都有破坏性变更），但结构同源，可写薄适配层互转。**

## 字段映射

### 事件外层

| v11 | v12 | 说明 |
|---|---|---|
| `time` int64 | `time` float64 | 都是 Unix 秒 |
| `self_id` int64 | `self` object `{platform, user_id}` | v12 支持多平台多账号 |
| `post_type` | `type` | 值域：`meta_event`→`meta`，其余同名 |
| （无） | `id` uuid / `detail_type` / `sub_type` | v12 新增 |
| （无） | `alt_message` string | v12 新增：纯文本替代表示 |

### 消息段

| v11 | v12 |
|---|---|
| `text` | `text`（不变） |
| `at` | `mention`；新增 `mention_all` |
| `face` | **无标准对应**（走 `qq.face` 类平台扩展段） |
| `image` `file` | `image` `file_id` |
| `record` | `voice`；新增 `audio`（音乐文件） |
| `video` / `location` / `reply` | 同名保留，参数微调 |
| （无） | `file`（通用文件段） |
| CQ 码字符串格式 | **已移除**，仅保留段数组 |
| QQ 专属段（红包/骰子/猜拳/戳一戳等） | 移除，走平台扩展 |

### 动作

| v11 | v12 |
|---|---|
| `send_private_msg` / `send_group_msg` | `send_message`（`detail_type`=private/group/channel） |
| `delete_msg` | `delete_message` |
| `get_login_info` | `get_self_info` |
| `get_image` / `get_record` | `get_file` / `get_file_fragmented`、`upload_file` |
| `can_send_image` / `can_send_record` | 无对应（用 `get_supported_actions`） |
| `_async` / `_rate_limited` 后缀 | **已移除** |
| 快速操作（HTTP POST 响应） | Webhook 响应可返回动作请求列表 |
| `get_friend_list` 等 | 同名保留 |

### 响应

| v11 | v12 |
|---|---|
| `status`: ok / failed / **async** | `status`: ok / failed |
| `retcode`: 0/1 布尔式 | 结构化错误码：0 成功，1xxxx 请求错，2xxxx 处理器错，3xxxx 执行错 |
| `echo` 仅 WS 有 | 所有通信方式统一 `echo` |

## 通信方式对应

| v11 | v12 | 变化 |
|---|---|---|
| HTTP | HTTP | 新增可选 MessagePack（`application/msgpack`） |
| HTTP POST | HTTP Webhook | 新增 `X-OneBot-Version` / `X-Impl` 头 |
| 正向 WebSocket | 正向 WebSocket | WS 事件统一 JSON；text=JSON、binary=MessagePack |
| 反向 WebSocket | 反向 WebSocket | 同上 |

## 生态（2026-12 实测）

- v11 实现端：NapCatQQ ★12.9k、Lagrange.Core ★3.1k、go-cqhttp ★10.6k（几乎全在 v11）
- v12 实现端：walle-q（145★ 已归档）、go-libonebot（61★）——标准先行、生态滞后
- SDK：NoneBot adapter-onebot 同时挂 v11/v12 徽章；Koishi 主打 v11

## 做适配层的建议

1. 内部统一模型以 **v12 形状**为基准（更通用），v11 由适配器转入
2. 所有 ID 一律按 **string** 存（v11 int64 → `String(id)`，避免 JS 精度丢失）
3. v11→v12 事件：`post_type`→`type`、`meta_event`→`meta`、`self_id`→`self.user_id`（platform 填 `qq`）
4. v11→v12 段转换：`at`→`mention`、`record`→`voice`、`file`→`file_id`；`face` 原样透传到扩展段
5. 动作转发：`send_message` 按 `detail_type` 分派到 v11 的 `send_private_msg`/`send_group_msg`
6. v12 专属能力（多平台 self、结构化 retcode）在 v11 侧降级为默认值
