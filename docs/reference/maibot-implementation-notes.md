# MaiBot 适配器生态调研 — 对自有 IM 平台的借鉴

> 2026-12 调研，来源：Mai-with-u org 各仓库、官方文档站 zh/develop/adapters/

## MaiBot 是什么

- LLM 驱动的「数字生命」bot 框架，Python 3.12+，主仓库 ★7214，日更活跃
- 有装机遥测站 status.maibot.top：在线实例 / 累计装机 / DAU / 上架插件数——**生态健康度可视化**，值得抄
- 架构：本体零平台逻辑，只认一套统一消息格式；平台接入全靠适配器

## 适配器体系（核心借鉴点）

1. **一套统一消息格式**（maim_message 库）
   - `message_info`{platform, message_id, time, user_info, group_info, additional_config}
   - `message_segment` 嵌套 Seg：text / image / emoji / voice / file / at / reply / dict / seglist
   - 必填字段强断言（user_id/user_nickname 非空，群消息要求 group_id/group_name），缺了直接丢弃——文档里明写「会静默失败的地方」
2. **两条 WS 通道**（同一端口）
   - 经典版：裸消息对象 + authorization 头 token + 路径 /maim/{bot_id}/ws，同平台单连接顶旧
   - API 版：信封 {msg_id, type, meta, payload} + API Key + 多连接 + ACK + 断线重发
3. **五条接入路线**：OneBot v11 适配器（官方维护）、QQ 开放平台、内置 Telegram、内置微信 ClawBot、自建适配器（外部进程跨语言 / 插件网关 Python）
4. **路由与策略分层**：Platform IO 按 platform/account_id/scope 驱动出站 + 入站去重；adapter_policy.toml 控制谁放行
5. **文档质量 = 生态门槛**：protocol.md 精确到握手头、关闭码、心跳间隔、单帧上限、断言条件——第三方才写得出来
6. **客户端配套**：MaiDroid（安卓）、MaiBot-Dashboard（WebUI）、Maimchat（安卓适配器）、插件商店 V3（React/Vite）

## 映射到你们的产品

| MaiBot 角色 | 你们产品对应 |
|---|---|
| MaiBot 本体（maimcore） | Rust 服务端 |
| 平台侧（QQ/TG/微信） | **你们平台自己**（安卓客户端 + Web 客户端） |
| OneBot v11 适配器 | Rust 服务端内置的 OneBot 接口层 |
| 统一消息格式 maim_message | 你们自定协议（形状可参考 OneBot v12 / Milky） |
| 第三方适配器开发者 | 接你们平台的 bot 开发者 |

## 源码级研读（官方实现一手代码）

### maim_message/message_base.py — 数据模型
- 全 dataclass：`MessageBase` = message_info + message_segment(Seg) + raw_message
- `Seg` 递归结构：`type:"seglist"` 时 data 是 Seg 列表；text/image/emoji/at/reply/dict
- 手写 to_dict/from_dict，None 字段剔除后再序列化（JSON 里没有 null 字段）

### MaiBot-Napcat-Adapter/codecs/inbound/message_codec.py — OneBot→统一格式
- 段翻译表：text→text；at→at 且**反查目标昵称/群名片**（query_service 反查 + at_target_cache 缓存）；reply→reply 并反查原消息生成预览文本；face→文本化；image/record→拉取转 base64；video/file→`[视频]/[文件]` 占位文本；json→拆平台卡片；forward→展开转发节点；xml/share→占位
- is_at 判定 = at 段 target_user_id == self_id
- 必填兜底：group_name 空→`group_{id}`、nickname 空→user_id、message_id 空→uuid
- 路由信息塞 `additional_config.platform_io_target_group_id/user_id`，出站按它回程

### codecs/outbound/segment_encoder.py — 统一格式→OneBot
- 策略表模式：`Dict[段类型, builder函数]`，每个 builder 只管一种段
- 未知段→`[unsupported:type]` 文本段降级，绝不丢整条消息
- url 变体段（imageurl/voiceurl/videourl）与内容段分开建模

### transport.py — WS 客户端连接管理
- echo 分发：带 echo 的消息匹配 pending action，其余丢后台任务
- 断线即 fail pending actions（调用方不悬挂），reconnect_delay_sec 循环重连
- 心跳用 WS 协议层 ping/pong，不用 JSON 心跳

### MaiDroid — 不是聊天客户端
- Kotlin + PRoot 内嵌 Debian + WebView 嵌 WebUI，是「手机跑服务端」部署器
- 整个 MaiBot 生态没有原生聊天客户端 → 你们安卓/Web 客户端是空白市场

## 建议交付清单（生态就绪的最低配置）

1. Rust 服务端实现 OneBot v11 四种通信方式 + access_token 鉴权（bot 入口）
2. 内部统一消息模型（v12 形状：self{platform,user_id}、detail_type、段数组、alt_message）
3. 自有客户端（安卓/Web）走第一方协议：登录、多设备同步、消息漫游——OneBot 不覆盖这些，别硬套
4. 协议文档照 MaiBot 的 protocol.md 标准：握手、鉴权、字段断言、错误码、静默失败清单
5. 适配器 SDK（Rust/TS 各一）+ 生态遥测 + 插件/适配器市场页面
6. 首发自带 1-2 个示范 bot（比如 MaiBot 式的陪聊）验证接口闭环
