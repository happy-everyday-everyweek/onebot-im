# OneBot v11 一致性测试用例表

> 版本：v0.1 · 用途：作为 `crates/` 下测试代码的金标准，每条用例对应一个测试函数

## 约定

- 用例 ID 格式：`<分类>-<序号>`，如 `SEG-001`
- 每条用例给出：输入 → 期望输出（或期望错误码）
- 标注 `[P0]` 的为必须通过，`[P1]` 为建议

---

## ID-xxx 标识投影

### ID-001 [P0] 普通用户 ID 投影
- 输入：内部 `user_id = "123456789"`
- 期望：v11 `user_id = 123456789`（JSON number）

### ID-002 [P0] int64 边界
- 输入：内部 `user_id = "9223372036854775807"`（int64 max）
- 期望：投影成功，v11 值为 9223372036854775807
- 注意：JSON 序列化不能丢精度

### ID-003 [P0] 非数字 ID 拒绝
- 输入：内部 `user_id = "user_abc"`
- 期望：返回 retcode `100`，错误信息含 "non-numeric id"

### ID-004 [P0] message alias int32 边界校验
- 输入：持久层为内部消息分配 alias `2147483647`；另测 `2147483648`
- 期望：`2147483647` 可按 int32 使用；超出范围显式拒绝，不掩码、不静默截断

### ID-005 [P0] message alias 冲突拒绝
- 输入：两个内部 message ID 试图绑定相同 v11 int32 alias
- 期望：持久层原子拒绝冲突；不覆盖已有双向映射，不自动进行有损 mask/hash

### ID-006 [P0] 未知 alias 反查失败
- 输入：`delete_msg` 传入持久映射中不存在的 v11 message_id
- 期望：按实现已记录的参数/资源错误处理，不崩溃，不猜测内部 ID

### ID-007 [P1] alias 重启后仍可用
- 输入：持久化内部 ID↔v11 alias，重启服务后执行 lookup
- 期望：相同双向映射仍存在；内存缓存淘汰不能令 alias 失效


---

## SEG-xxx 消息段转换

### SEG-001 [P0] text 直传
- 输入（内部）：`[{"type":"text","data":{"text":"你好"}}]`
- 期望（v11）：`[{"type":"text","data":{"text":"你好"}}]`

### SEG-002 [P0] mention → at
- 输入：`[{"type":"mention","data":{"user_id":"10001"}}]`
- 期望：`[{"type":"at","data":{"qq":"10001"}}]`

### SEG-003 [P0] mention_all → at all
- 输入：`[{"type":"mention_all","data":{}}]`
- 期望：`[{"type":"at","data":{"qq":"all"}}]`

### SEG-004 [P0] at all 反向解析
- 输入（v11）：`[{"type":"at","data":{"qq":"all"}}]`
- 期望：`[{"type":"mention_all","data":{}}]`

### SEG-005 [P0] at 数字 qq 反向解析
- 输入（v11）：`[{"type":"at","data":{"qq":10001}}]`（数字类型）
- 期望：`[{"type":"mention","data":{"user_id":"10001"}}]`
- 注意：必须先转 string 再比较 `"all"`

### SEG-006 [P0] image 出站
- 输入：`[{"type":"image","data":{"file_id":"f123"}}]`
- 期望：`[{"type":"image","data":{"file":"f123"}}]`

### SEG-007 [P1] image 有 url 优先 url
- 输入：`[{"type":"image","data":{"file_id":"f123","url":"http://x/1.png"}}]`
- 期望：`[{"type":"image","data":{"file":"http://x/1.png"}}]`

### SEG-008 [P0] voice ↔ record
- 内部 `voice` ↔ v11 `record`，双向

### SEG-009 [P0] reply 投影
- 输入：`[{"type":"reply","data":{"message_id":"internal-1"}}]`
- 期望：`[{"type":"reply","data":{"id":"<v11 msgid>"}}]`

### SEG-010 [P0] 未知段拒绝
- 输入：`[{"type":"unknown_xyz","data":{}}]`
- 期望：retcode `10005`

### SEG-011 [P0] 入站未知段透传
- 输入（v11）：`[{"type":"custom","data":{"a":1}}]`
- 期望：内部保留 `{"type":"custom","data":{"a":1}}`，不丢弃

### SEG-012 [P1] json 段降级
- 输入（v11）：`[{"type":"json","data":{"data":"{...}"}}]`
- 期望：内部 `[{"type":"text","data":{"text":"[json]"}}]`

### SEG-013 [P0] 空消息
- 输入：`[]`
- 期望：拒绝，retcode `100`

### SEG-014 [P1] 混合段保序
- 输入：`[text, mention, text]`
- 期望：输出顺序不变

---

## EVT-xxx 事件映射

### EVT-001 [P0] 私聊消息事件
- 输入：v11 私聊事件（见 mapping §5.1）
- 期望：内部事件 `type=message, detail_type=private`，`self.user_id` 为字符串

### EVT-002 [P0] 群消息事件
- 期望：`detail_type=group`，`body.group_id` 存在

### EVT-003 [P0] 缺 user_id 拒绝
- 输入：事件无 `user_id`
- 期望：拒绝，记录错误日志

### EVT-004 [P0] 缺 message_id 拒绝
- 输入：消息事件无 `message_id`
- 期望：事件被拒绝；普通消息的 `message_id` 必须是可解析的 int32，且必须能由持久 alias store 解析。不得生成无法回查的临时 UUID

### EVT-005 [P1] 缺 nickname 兜底
- 输入：`sender` 无 `nickname`
- 期望：用 `user_id` 填充

### EVT-006 [P0] 元事件生命周期
- 输入：`{"post_type":"meta_event","meta_event_type":"lifecycle","sub_type":"connect"}`
- 期望：内部 `type=meta, detail_type=lifecycle`

### EVT-007 [P0] 心跳事件
- 输入：`meta_event_type=heartbeat`
- 期望：内部 `type=meta, detail_type=heartbeat`

### EVT-008 [P1] 通知事件-群成员增加
- 输入：`notice_type=group_increase`
- 期望：内部 `type=notice, detail_type=group_increase`

---

## API-xxx 动作响应

### API-001 [P0] 成功响应格式
- 期望：`{"status":"ok","retcode":0,"data":{...}}`

### API-002 [P0] echo 原样返回
- 输入：请求带 `"echo":"abc123"`
- 期望：响应 `echo == "abc123"`

### API-003 [P0] 空字符串 echo 原样返回
- 输入：请求带 `"echo":""`
- 期望：响应含 `echo` 且值仍为空字符串

### API-004 [P0] 无 echo 不返回
- 输入：请求无 echo 字段
- 期望：响应不含 echo 字段（与 `echo: null` 区分）

### API-005 [P0] 不支持的动作
- 输入：`action = "get_cookies"`
- 期望：retcode `10002`

### API-006 [P0] 参数缺失
- 输入：`send_private_msg` 缺 `message`
- 期望：retcode `100`

### API-007 [P0] send_private_msg 成功
- 期望：`data.message_id` 为 number（int32 范围）

### API-008 [P1] 目标用户不存在
- 期望：retcode `100`

### API-009 [P1] 群荣誉-查询龙王
- 输入：`get_group_honor_info`，`group_id=1001`，`type=talkative`
- 期望：`data.current_talkative` 为对象（当前龙王），`data.talkative_list` 为数组，
  其余类型列表为**空数组**，`group_id` 为数字

### API-010 [P1] 群荣誉-查询 all
- 输入：`type=all`
- 期望：五种内置荣誉字段全部存在（各自有数据或空数组），无 null 字段

### API-011 [P1] 群荣誉-非法 type
- 输入：`type=not_a_honor`
- 期望：retcode `100`

### API-012 [P1] v11 不接受自定义荣誉类型
- 输入：`type=custom.star_contributor`（即使管理端已注册）
- 期望：retcode 为本实现的非法参数扩展错误；不得返回非标准 `custom_*_list` 字段

### API-013 [P1] 自定义荣誉仍可在管理端配置
- 输入：管理员经管理端新增自定义荣誉类型
- 期望：管理端注册表持久化成功；不改变 v11 `get_group_honor_info` 的标准五类型/all schema


### API-014 [P1] send_like 成功
- 输入：`send_like`，`user_id=2001`，`times=1`
- 期望：retcode 0，无 data

### API-015 [P1] send_like 超每日上限
- 输入：当日已赞 10 次后再赞
- 期望：retcode `103`（频控）

### API-016 [P1] set_group_anonymous 关闭
- 输入：`set_group_anonymous`，`group_id=1001`，`enable=false`
- 期望：retcode 0，无 data

### API-017 [P1] set_group_special_title 删除
- 输入：`special_title=""`（空串）
- 期望：retcode 0，头衔被删除

### API-018 [P1] 凭证类动作不实现
- 输入：`get_cookies`、`get_csrf_token`、`get_credentials` 各一
- 期望：retcode `10002`

### API-019 [P0] echo 任意 JSON 类型原样返回
- 输入分别带 `echo: null`、`false`、`0`、数组、对象
- 期望：响应中 `echo` 字段存在，类型和值均原样保留；只在请求缺少字段时省略

---

## CONN-xxx 通信层

### CONN-001 [P0] WS echo 配对
- 输入：WS `/api` 发送带 echo 的动作请求
- 期望：收到同 echo 的响应

### CONN-002 [P0] WS 事件与响应不混淆
- 输入：同时收到事件推送和动作响应
- 期望：带 echo 的走响应通道，其余走事件通道

### CONN-003 [P0] HTTP 缺少 token
- 输入：服务配置要求 access_token，但请求未带 token
- 期望：HTTP 401

### CONN-004 [P0] HTTP token 错误
- 输入：请求带错误 access_token
- 期望：HTTP 403

### CONN-005 [P0] HTTP 正确鉴权
- 输入：正确 token 调用已注册 action
- 期望：HTTP 200 + OneBot JSON 响应

### CONN-006 [P0] HTTP Content-Type 不支持
- 输入：POST action 使用非 JSON / 非 urlencoded Content-Type
- 期望：HTTP 406

### CONN-007 [P0] HTTP 请求体格式错误
- 输入：声明 JSON 但 body 不是合法 JSON
- 期望：HTTP 400

### CONN-008 [P0] HTTP 未知 action
- 输入：已认证请求 `POST /not_an_action`
- 期望：HTTP 404（WS 对应 retcode 1404）

### CONN-009 [P0] HTTP 支持 GET query 与 POST JSON
- 输入：同一 action 参数分别使用 GET query 和 POST JSON
- 期望：均按相同参数类型解析并调用 handler

### CONN-010 [P0] HTTP urlencoded 表单
- 输入：POST `application/x-www-form-urlencoded`
- 期望：解析参数并调用 handler

### CONN-011 [P0] 正向 WS 路径
- 输入：连接 `/api`、`/event`、`/`
- 期望：分别提供 API、事件、两者兼有；尾部斜杠路径同样接受

### CONN-012 [P0] 正向 WS 鉴权失败
- 输入：缺少 token / 错误 token
- 期望：握手前 HTTP 401 / 403 拒绝

### CONN-013 [P0] Webhook 出站签名 golden vector
- 输入：固定 secret 与固定原始事件 body bytes
- 期望：OneBot 实现生成的 `X-Signature` 与预先计算的 `sha1=<hex>` golden 值完全一致；此测试验证 signer，不把 OneBot implementation 误当 receiver/verifier

### CONN-014 [P0] webhook 签名覆盖原始 body bytes
- 输入：同一 secret、两个 JSON 语义相同但空格/键顺序不同的 body
- 期望：各自签名以各自**原始字节**计算且结果不同；不得 parse 后再重新序列化

### CONN-015 [P0] 反向 WS headers 与角色
- 输入：配置 API、Event、Universal 连接角色
- 期望：OneBot client 主动握手时含 `X-Self-ID` 和准确 `X-Client-Role`（API/Event/Universal）；配置 token 时出站 Bearer header

### CONN-016 [P1] 反向 WS 断线重连
- 输入：连接断开
- 期望：按配置 interval 持续重试直至连接成功

### CONN-017 [P1] HTTP 凭证 query 兼容
- 输入：使用 `?access_token=...`
- 期望：token 正确时通过；错误 token 返回 403；鉴权参数不得当成 action 参数传入 handler

### CONN-018 [P0] HTTP POST 含 X-Self-ID 且返回 quick operation 原文
- 输入：配置 self_id 与 receiver 返回 `{"reply":"ok"}`
- 期望：每个 event POST 都发送 `X-Self-ID`；transport 将 response status/body 原样交给 quick-operation handler，不把 body 当 OneBot action response envelope

### CONN-019 [P0] 正向 WS event 角色忽略客户端消息
- 输入：连接 `/event` 后发 action request
- 期望：不执行 action；该连接只接收 event push

---

## 统计

| 分类 | P0 | P1 | 合计 |
|---|---|---|---|
| ID | 6 | 1 | 7 |
| SEG | 11 | 3 | 14 |
| EVT | 6 | 2 | 8 |
| API | 8 | 11 | 19 |
| CONN | 17 | 2 | 19 |
| **合计** | **48** | **19** | **67** |
