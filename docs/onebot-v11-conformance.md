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

### ID-004 [P0] message_id 掩码投影
- 输入：内部 `message_id = 0x1_0000_0001`（超出 int32）
- 期望：v11 值 = `0x0000_0001`（低 31 位），且反查表能还原

### ID-005 [P0] message_id 碰撞顺延
- 输入：两个内部 ID 掩码后相同
- 期望：第二个投影值 +1，两者反查均可还原

### ID-006 [P0] message_id 反查失败
- 输入：`delete_msg` 传入不存在的 v11 message_id
- 期望：retcode `100`，不崩溃

### ID-007 [P1] 反查表 LRU 淘汰
- 输入：写入超过容量 N 条后查询最旧一条
- 期望：返回未找到，不 panic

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

### EVT-004 [P0] 缺 message_id 兜底
- 输入：事件无 `message_id`
- 期望：生成 UUID，事件仍被接受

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

### API-003 [P0] 空 echo 不返回
- 输入：请求带 `"echo":""`
- 期望：响应**不含** `echo` 字段

### API-004 [P0] 无 echo 不返回
- 输入：请求无 echo 字段
- 期望：响应不含 echo 字段（不是 null）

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

### API-012 [P1] 群荣誉-自定义类型
- 输入：`type=custom.star_contributor`（管理端已注册该自定义荣誉）
- 期望：`data.custom_star_contributor_list` 为数组，标准五字段为空数组

### API-013 [P1] 群荣誉-自定义类型未注册
- 输入：`type=custom.not_registered`
- 期望：retcode `100`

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

---

## CONN-xxx 通信层

### CONN-001 [P0] WS echo 配对
- 输入：WS 发送带 echo 的动作请求
- 期望：收到同 echo 的响应

### CONN-002 [P0] WS 事件与响应不混淆
- 输入：同时收到事件推送和动作响应
- 期望：带 echo 的走响应通道，其余走事件通道

### CONN-003 [P0] HTTP 鉴权失败
- 输入：错误 access_token
- 期望：HTTP 401

### CONN-004 [P0] HTTP 正确鉴权
- 期望：200 + 正常响应

### CONN-005 [P0] HTTP POST 签名校验
- 输入：正确 HMAC-SHA1
- 期望：通过；错误签名拒绝

### CONN-006 [P1] WS 鉴权失败
- 期望：连接被拒（upgrade 前 401）

### CONN-007 [P1] 心跳
- 期望：按配置间隔推送 `meta_event/ heartbeat`

### CONN-008 [P0] HTTP POST 签名对象
- 输入：同一 secret，两个语义等价但**字节不同**的 body（如字段顺序不同、空白不同）
- 期望：只有与上报时**逐字节相同**的 body 签名才通过，重新序列化的 JSON 签名被拒
- 说明：与 CONN-005 互补，强调签名对象是原始字节而非解析后重排的 JSON

---

## 统计

| 分类 | P0 | P1 | 合计 |
|---|---|---|---|
| ID | 6 | 1 | 7 |
| SEG | 11 | 3 | 14 |
| EVT | 6 | 2 | 8 |
| API | 7 | 11 | 18 |
| CONN | 6 | 2 | 8 |
| **合计** | **36** | **19** | **55** |
