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
| WebUI 管理端 | TypeScript | 平台管理：接入 token、荣誉体系配置、群与用户管理、遥测、插件 |

**管理端与客户端分离**：WebUI 管理端走独立管理通道（管理员权限、独立于机器人
接入通道），不通过第一方聊天协议暴露管理能力。这是平台运营的刚需：荣誉体系、
接入凭证、群管理必须可在不接触聊天协议的情况下配置。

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

**ID 策略**：内部一律 string。用户/群/机器人 ID 投影到 OneBot v11 时按 int64 范围校验；普通消息/API 的 `message_id` 通过持久化 int32 alias 映射，群撤回通知的 `message_id` 按 int64 独立处理。具体见 `onebot-v11-mapping.md` §2–3。

### 4.2 群荣誉注册表

群荣誉是**可自定义的体系**，不是硬编码的五种类型。内部用注册表模型管理：

```json
{
  "honor_type": {
    "key": "talkative",            // 内部唯一标识，v11 投影用
    "name": "龙王",
    "description": "当日发言最多的成员",
    "icon": "medal_dragon",
    "sort_order": 1,
    "rule": "daily_top_messages",  // 计算规则标识，由服务端规则引擎解释
    "rule_params": { "top_n": 1, "window": "day" },
    "builtin": true                // 内置预设 vs 管理员自定义
  }
}
```

**内置预设**（与 v11 `get_group_honor_info` 的 `type` 参数对齐，保证 bot 生态兼容）：

| key | v11 type | 默认规则 |
|---|---|---|
| `talkative` | `talkative` | 当日发言数第一（龙王） |
| `performer` | `performer` | 连续活跃天数达标（群聊之火） |
| `legend` | `legend` | 长期贡献积分（群聊传奇） |
| `strong_newbie` | `strong_newbie` | 新人活跃度（活力新星） |
| `emotion` | `emotion` | 综合活跃度（全能玩家） |

**自定义性**：

- WebUI 管理端维护荣誉注册表：内置类型的 key 不可改、不可删除，可配置展示字段、计算规则与启停；管理员可新增自定义类型，并管理其字段、规则和状态
- `key` 命名约束：`[a-z][a-z0-9_]{0,31}`，自定义 key 不得与内置或已存在冲突
- **计算规则**是规则引擎可解释的标识 + 参数（如 `daily_top_messages`、
  `consecutive_active_days`、`contribution_score`），规则实现由服务端提供，
  注册表声明用哪条规则
- **OneBot v11 投影**：内置五种 `key` 映射为标准 v11 `type`；管理员自定义荣誉仍保存在内部注册表，并由 WebUI/第一方 API 完整管理。v11 标准 `get_group_honor_info` 只接受五种预设及 `all`，**不添加自定义 response 字段**。未来 bot 如需读取自定义荣誉，另定义明确标为非标准的扩展 action 与能力发现机制。
- 删除自定义荣誉类型时采用软删除/停用：历史记录保留，仅停止新计算；内置类型不可删除
- 荣誉计算结果：`{ user_id, nickname, time, honor_type_key }`，按群存储；内置五种可按标准 schema 投影到 v11 `get_group_honor_info`，自定义类型仅由 WebUI/第一方 API 管理与查询

### 4.3 消息段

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
| `face` | `{ id, name? }` | 平台表情；内部扩展段，投影为 v11 标准 `face` 段 |
| `location` | `{ latitude, longitude, title?, content? }` | 位置 |

v11 入站未知段必须原样保留；未知的内部出站段不能静默丢弃，应按映射规格返回实现扩展错误（目前为 `10005`，非 v11 标准码）。

### 4.4 事件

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
- 鉴权：`access_token`；HTTP POST 可配置 `secret`，启用时以 HMAC-SHA1 设置 `X-Signature`
- 事件：消息事件（私聊/群）、通知事件（群成员增减、撤回、戳一戳）、
  请求事件（加好友/加群）、元事件（生命周期/心跳）
- 动作：`send_private_msg`、`send_group_msg`、`send_msg`、`delete_msg`、
  `get_login_info`、`get_group_list`、`get_group_member_list`、`get_friend_list`、
  `get_status`、`get_version_info`

### 5.2 平台自有功能（P1，可实现，定义自有语义）

以下 v11 动作语义绑定 QQ，但自有平台可以定义对应概念，**全部实现**：

| 动作 | 自有语义 |
|---|---|
| `get_group_honor_info` | 群荣誉，见 §4.2 注册表模型 |
| `send_like` | 好友赞，每日 10 次上限（与 v11 一致） |
| `set_group_anonymous` / `set_group_anonymous_ban` | 匿名聊天开关 / 匿名禁言 |
| `set_group_special_title` | 群专属头衔（含 `duration`，`-1` 为永久） |
| 群管理 | `set_group_kick`、`set_group_ban`、`set_group_whole_ban`、`set_group_admin`、`set_group_card`、`set_group_name`、`set_group_leave`、`set_friend_add_request`、`set_group_add_request` |
| 信息查询 | `get_stranger_info`、`get_group_info`、`get_group_member_info`、`get_forward_msg`、`get_msg`、`get_record`、`get_image`、`can_send_image`、`can_send_record` |
| 服务管理 | `set_restart`、`clean_cache` |

**设计原则**：能定义自有语义的，一律实现并写明映射，而不是返回未支持。
荣誉体系等可运营的功能做成**可配置注册表**（见 §4.2），由 WebUI 管理端配置。

### 5.3 不实现（P2，返回 `10002 Unsupported Action`）

仅以下三个：`get_cookies`、`get_csrf_token`、`get_credentials`。

**理由**：这些是 QQ 客户端的登录凭证与 CSRF 令牌，自有平台无对应概念，
无法给出有意义的自有语义。返回明确错误码优于假装成功。

### 5.4 功能分类规则（新动作纳入时）

判断一个 v11 动作是否实现，按此规则：

1. **有对应概念** → 实现，在映射文档写明自有语义与字段映射
2. **无对应概念但可定义** → 实现，给出自有语义（如群荣誉、匿名）
3. **无对应概念且不可定义**（绑定其他平台内部实现） → 不实现，返回 `10002`

## 6. 文档清单

| 文档 | 内容 |
|---|---|
| `onebot-v11-mapping.md` | 内部模型 ↔ v11 字段映射、ID 类型与持久 alias、段翻译表、动作语义 |
| `onebot-v11-conformance.md` | OneBot v11 一致性测试用例表（金标准输入/输出） |
| `admin-protocol.md` | WebUI 管理端协议（独立管理员通道，MVP 规格） |
| `admin-conformance.md` | WebUI 管理端验收用例 |
| `first-party-protocol.md` | 第一方客户端协议（安卓/Web 聊天客户端，待写） |
| `honor-system.md` | 群荣誉注册表与规则引擎设计（可配置项，后续展开） |

## 7. 待定问题

1. 用户 ID 是否用雪花 ID？影响 v11 投影的可逆性
2. 群成员上限、消息体大小上限需定值（影响 WS 单帧上限）
3. 是否支持 OneBot v12 同时对外（v11 为主，v12 可选）
