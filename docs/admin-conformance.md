# WebUI 管理端一致性与验收用例

> 版本：v0.1 · 配套 [`admin-protocol.md`](admin-protocol.md)
>
> 这些是 REST/API 层可自动化的验收标准，不依赖具体前端。所有用例使用隔离数据库、可控时钟和可替换 rate-limit store；涉及特权时准备 `super_admin`、`admin`、`auditor` 三种 session。秘密使用测试专用随机值，日志和断言输出中一律遮盖。

## 约定

- 用例 ID 为 `ADM-xxx`，新增用例不得复用。
- `[P0]` 是 MVP 安全或正确性门槛；`[P1]` 是重要可用性/边界验收。
- 除特别说明，状态变更请求携带合法 session cookie、`Origin` allowlist 值、正确 `X-CSRF-Token` 和新 `Idempotency-Key`。
- 响应断言同时检查 HTTP 状态、JSON schema、持久化结果及必要审计记录；不得只测 UI 文案。
- 错误响应不得回显密码、session、CSRF token、OneBot token secret/verifier、pepper、堆栈、SQL、内部路径或聊天内容。

## AUTH — 独立认证、会话与 RBAC

### ADM-001 [P0] 未登录不能读取管理资源
- 请求：无 session `GET /admin/v1/system/status`、`GET /admin/v1/users`。
- 期望：均返回 `401 unauthenticated`；不返回资源数据或认证细节。

### ADM-002 [P0] OneBot access token 不能作为管理员 session
- 请求：仅以 OneBot access token 作为 Bearer/session cookie 请求管理 API。
- 期望：`401 unauthenticated`；token 不被提升为管理身份，不产生业务读取副作用。

### ADM-003 [P0] 登录成功设置安全 cookie
- 请求：有效管理员凭证 `POST /admin/v1/auth/login`。
- 期望：成功；session cookie 具备 `HttpOnly`、`Secure`（生产）、`SameSite=Strict`、`Path=/admin`；JSON 不包含可重用 session secret。

### ADM-004 [P0] 登录失败不泄漏账号存在性
- 请求：分别使用未知账号和已存在账号的错误密码。
- 期望：响应状态/错误体相同的通用 `401 unauthenticated`；不返回字段说明该账号是否存在；密码不进入日志。

### ADM-005 [P0] session 注销立即失效
- 请求：已登录用户 POST logout，随后复用原 cookie 请求受保护路由。
- 期望：logout `204` 并清 cookie；复用旧 session 得 `401`。

### ADM-006 [P0] CSRF endpoint 返回会话绑定 token
- 请求：登录后 GET `/auth/csrf`。
- 期望：返回非空随机 token；另一个管理员的 session 无法使用该 token。

### ADM-007 [P0] 状态变更缺 CSRF 被拒
- 请求：有效 cookie 但缺 `X-CSRF-Token` 的 PATCH/POST/DELETE。
- 期望：`403 csrf_failed`；业务数据不变；记安全审计事件且审计不包含 token 值。

### ADM-008 [P0] 无效 CSRF 被拒
- 请求：有效 cookie + 错误/过期/其他 session 的 CSRF token。
- 期望：`403 csrf_failed`；无变更。

### ADM-009 [P0] 来源校验不能被 SameSite 替代
- 请求：携带 cookie 和正确 CSRF token，但 `Origin` 不在 allowlist。
- 期望：拒绝 `403`；业务数据不变。证明服务端仍校验来源。

### ADM-010 [P0] admin 不能授予管理员角色
- 请求：`admin` PATCH 管理员或调用管理员/角色写入路由。
- 期望：`403 forbidden`；权限/角色不变；记录 actor、动作和拒绝结果。

### ADM-011 [P0] auditor 只能只读
- 请求：auditor 读取状态、审计、群/用户、honor；再尝试任意写路由。
- 期望：授权 GET 成功；所有写请求 `403 forbidden` 且无状态变化。

### ADM-012 [P0] 逐路由最小权限
- 请求：有 `users.read` 但无 `tokens.read_meta` 的 admin 访问 token 列表；有 `honors.read` 但无 `honors.write` 的主体 PATCH honor。
- 期望：`403 forbidden`，不能因拥有同类资源读取权限而获得写权限。

### ADM-013 [P0] 禁用管理员撤销现存 session
- 请求：管理员被禁用后用原 session 请求管理资源。
- 期望：`401` 或 `403`；session 不再授权；禁用操作有审计记录。

### ADM-070 [P0] 管理 API 不得提升 super_admin
- 请求：super_admin 通过邀请或 `PATCH /admins/{id}` 创建、提升或恢复另一个 super_admin。
- 期望：拒绝 `403/409`；HTTP API 无途径新增/转移最高权限身份；只有受控 CLI/部署流程可执行。

### ADM-071 [P0] 最后一个 super_admin 不可被禁用或降权
- 请求：尝试禁用/降权最后一个可用 super_admin，含对自身操作。
- 期望：`409 conflict`；至少一位可用 super_admin 保持；拒绝事件已审计。

### ADM-072 [P0] super_admin 邀请要求 MFA
- 请求：无 MFA 或 MFA challenge 尚未完成的 super_admin 创建管理员邀请/禁用管理员。
- 期望：拒绝；不产生邀请或角色变更；重新认证/MFA challenge 只可单次完成且限速。

### ADM-073 [P1] 邀请单次消费和过期撤销
- 请求：激活同一邀请两次、使用过期邀请、删除后再激活。
- 期望：最多一次成功；其他请求通用拒绝且不泄漏邀请是否存在；数据库只保存 verifier。

### ADM-074 [P0] 邀请者不能授予超出委派范围角色
- 请求：admin 尝试邀请 admin 或 super_admin。
- 期望：拒绝 `403 forbidden`；不能通过修改 request role/body 绕过授权。

### ADM-075 [P0] 禁用管理员使其 session 立即失效
- 请求：super_admin 禁用目标 admin 后，用目标既有 session 请求 `/auth/me` 和受限 API。
- 期望：请求均不能再授权（401/403），禁用与审计在一致事务语义下生效。



## CORS / CSRF / 限速 / 传输安全

### ADM-014 [P0] CORS 只允许精确配置的来源
- 请求：允许来源与随机恶意来源分别发预检 OPTIONS。
- 期望：允许来源收到精确匹配的 `Access-Control-Allow-Origin`；恶意来源没有该头；不得返回 `Access-Control-Allow-Origin: *` 搭配 credentials。

### ADM-015 [P0] 不信任任意 Origin 反射
- 请求：Origin 为 `https://evil.example`，携带 credentials。
- 期望：不反射该 Origin、不允许凭证跨源读取管理响应。

### ADM-016 [P0] 登录账号与 IP 双维限速
- 请求：超过配置的登录失败上限，分别按单账号和单 IP 测试。
- 期望：`429 rate_limited`，有合理 `Retry-After`；响应不暴露限流内部 key；失败仍不泄露账号存在性。

### ADM-017 [P0] 敏感写路由限速
- 请求：快速重复创建/旋转 token 或发起重算直至超出限额。
- 期望：超限 `429`；被拒请求不执行变更；限速拒绝可在审计/安全事件中观察且无秘密。

### ADM-018 [P0] 请求体大小限制
- 请求：管理 JSON body 超过配置的 1 MiB 上限。
- 期望：`413 body_too_large`；不解析、不部分写入、不写完整 body 日志。

### ADM-019 [P1] 明文 HTTP 仅 loopback 开发配置
- 请求：生产模式非 loopback HTTP 请求。
- 期望：在 TLS 边界拒绝或不提供明文管理服务；loopback 例外只在显式开发模式启用。

## 输入校验、分页、并发与幂等

### ADM-020 [P0] 未知 JSON 字段拒绝
- 请求：PATCH user/group/honor body 添加未定义字段（如 `is_super_admin`、`sql`）。
- 期望：`400 validation_failed`；原资源不变；不会忽略字段后执行部分写入。

### ADM-021 [P0] ID 按字符串处理
- 请求：使用合法字符串 user/group/token ID，包括超过 JS 安全整数的十进制 ID。
- 期望：响应和路径往返精确保留字符串，不转换为浮点/不截断。

### ADM-022 [P0] 搜索与分页参数边界
- 请求：`limit=0`、`limit=101`、负数/异常 cursor、超 128 字符 q、未知 sort 字段。
- 期望：非法参数 `400 validation_failed`；不会执行任意排序字段或 unbounded scan。

### ADM-023 [P0] 列表稳定分页且有上限
- 请求：带 `limit=2` 连续按 cursor 翻页，同时在页间新增记录。
- 期望：同一分页快照/稳定排序语义下不重复已有项、不跳过边界项；返回 `next_cursor`；服务端实际条数不超过 limit。

### ADM-024 [P0] ETag 并发冲突不覆盖数据
- 请求：两个管理员读取同一资源 ETag；A 先 PATCH 成功；B 用旧 `If-Match` PATCH。
- 期望：B `409 conflict`；A 的值保持；冲突响应不含秘密字段。

### ADM-025 [P0] 对需要 If-Match 的变更缺头拒绝
- 请求：对已存在用户、群、honor、token rotate/delete 省略 `If-Match`。
- 期望：`428 precondition_required`；不进行变更。

### ADM-026 [P0] Idempotency-Key 重放同一普通操作
- 请求：同一 actor、path、body、key 重放资源状态 PATCH。
- 期望：业务操作只执行一次，重放返回原操作结果/稳定资源状态；审计有单一逻辑操作 ID，重放可附加 replay 元数据。

### ADM-027 [P0] Idempotency-Key 复用到不同 body 被拒
- 请求：同 actor 同 key，同 path 但修改 body。
- 期望：`409 idempotency_conflict`；第二个 body 不生效。

### ADM-028 [P0] 幂等结果不跨管理员泄漏
- 请求：actor A 使用 key 完成操作；actor B 复用相同 key。
- 期望：不返回 A 的结果或秘密；B 按自身授权处理或得到冲突。

### ADM-029 [P0] 非 JSON / malformed JSON 拒绝
- 请求：错误 Content-Type、非法 JSON、顶层类型错误（数组/字符串）。
- 期望：安全的 `400`；无部分状态变化，无内部解析堆栈泄漏。

### ADM-030 [P1] 请求时间和字段类型严格校验
- 请求：RFC3339 时间非法、未知枚举、非有限数（NaN/Infinity）、字段超长/非法 Unicode 边界值。
- 期望：`400 validation_failed`，返回字段路径与有限原因，不回显秘密值。

## 群荣誉注册表与规则安全

### ADM-031 [P0] 可列出有限规则白名单和 schema
- 请求：有 `honors.read` 的 GET `/honor-rules`。
- 期望：返回明确版本化规则 key、参数 schema、上下界；不返回执行器、SQL、任意表达式入口。

### ADM-032 [P0] 内置五类型可改规则参数但 key 不可改
- 请求：PATCH `talkative` 的 name、icon、rule_params。
- 期望：在正确 ETag 下成功并产生新配置版本；key、builtin 仍保持原值。

### ADM-033 [P0] 内置荣誉类型不能删除
- 请求：DELETE `talkative` / 其他内置类型。
- 期望：`409 builtin_type_immutable`；类型、规则、历史不变。

### ADM-034 [P0] 自定义类型合法 key 注册
- 请求：创建 key `star_contributor`、白名单 rule 和合法参数。
- 期望：`201`；分配版本与 ETag；后续列表可查；不改变 OneBot v11 标准 honor action 的五种类型语义。

### ADM-035 [P0] 自定义 key 格式拒绝
- 输入：空 key、首字符数字、大写、点号、连字符、长度 >32、Unicode 字符、SQL-like key。
- 期望：`400 validation_failed`，不创建类型。

### ADM-036 [P0] 自定义 key 与内置/现存 key 冲突
- 请求：创建 `talkative` 或已存在自定义 key。
- 期望：`409 conflict`，原定义不被覆盖。

### ADM-037 [P0] 未知或伪造计算规则拒绝
- 请求：rule 为 `javascript`、`python`、`sql`、`eval`、不存在的 key 或大小写绕过写法。
- 期望：`400 validation_failed`；没有任何脚本、表达式或数据库查询执行。

### ADM-038 [P0] 规则参数严格按 schema 校验
- 请求：已知 rule 参数越界、未知字段、错类型、负数、极大数、NaN/Infinity、weights 未知事件类型或负权重。
- 期望：`400 validation_failed`；旧配置保持原样，不触发重算。

### ADM-039 [P0] 自定义规则不能构成任意脚本执行
- 请求：在 name/description/icon/rule_params 注入脚本标签、模板注入、shell 元字符、长 payload 或表达式语法。
- 期望：文本作为受限数据存储/安全转义；rule_params schema 拒绝未知形状；服务端不 eval、不 shell、不执行用户代码。

### ADM-040 [P0] 重规则配置有版本且历史结果保留快照
- 请求：先保存 rule v1 并产生记录，再修改参数为 v2。
- 期望：新配置 version 增加；旧记录仍指向 v1、保留当时展示快照与参数 hash；不重写历史。

### ADM-041 [P0] 停用自定义类型停止新计算但保留历史
- 请求：创建并生成记录后 PATCH `enabled=false`。
- 期望：后续 recompute 不生成该类型新记录；历史查询仍返回旧记录与当时展示快照。

### ADM-042 [P0] 删除自定义类型是软删除，不级联历史
- 请求：删除已有历史记录的自定义类型。
- 期望：类型进入停用/删除状态；历史记录仍可分页查询，保留原 key、name/icon snapshot、rule version；新类型创建不得重用该 key。

### ADM-043 [P0] 不能通过重算篡改范围或执行用户规则
- 请求：重算 body 携带脚本字段、超范围群数/天数或未知 rule key。
- 期望：`400`；不创建 job；合法重算仅由已有白名单配置执行。

### ADM-044 [P0] 合法重算异步返回 job 且幂等
- 请求：合法范围 POST recompute，使用 Idempotency-Key 后重放。
- 期望：首次 `202` + job ID；重放得到同一 job，不重复触发重算；两种响应均不包含脚本/内部 worker secret。

### ADM-045 [P1] 规则计算无数据/失败保留上次成功结果
- 请求：规则无足够数据或 worker 失败。
- 期望：job 标记安全的失败/无数据状态；不生成伪造记录；上次成功结果不被清空；错误日志不含个人消息正文。

### ADM-046 [P0] 管理端荣誉历史分页只读
- 请求：分页 GET `/groups/{group_id}/honors`，使用 type/time filters。
- 期望：稳定分页；每项包含 record ID、type key、展示快照、rule version、窗口/计算时间；auditor 仅能读。

### ADM-047 [P1] 单条荣誉历史不能被隐式覆写或删除
- 请求：尝试对历史结果 PATCH/DELETE，或用注册表更新触发覆盖旧 result。
- 期望：无此变更路由或返回 `403/405/409`；必须用新计算/显式纠错事件追加，不静默改写历史。

## OneBot access token 生命周期与保密

### ADM-048 [P0] token create secret 一次性显示
- 请求：合法 `POST /access-tokens`。
- 期望：首次 `201` 响应含不可预测 secret；后续 list/detail/任何 GET 均不含 secret、ciphertext、verifier 或 hash。

### ADM-049 [P0] token verifier 不可读且安全存储
- 操作：创建 token 后检查 API、审计、应用日志、常规 DB 查询投影。
- 期望：外部管理 API 永不返回 verifier；持久化只保留带 pepper 的不可逆 verifier/hash；不保存明文或可逆密文；pepper 不与 verifier DB 一同存储。

### ADM-050 [P0] token 明文不进入日志、审计与错误响应
- 操作：在 token create/rotate 中使用唯一 canary secret，检查所有捕获日志、审计和错误响应。
- 期望：canary secret 不出现；只允许 token ID、label、actor、结果、request ID 等非秘密审计字段。

### ADM-051 [P0] token 创建重放不再暴露明文
- 请求：相同 actor/path/body/Idempotency-Key 重放 token create。
- 期望：第二次不返回首次 secret，返回 metadata + `secret_not_replayed`（或一致的可机器识别状态）；只生成一个 token；审计不可包含 secret。若用户丢失首次 secret，需 rotate。

### ADM-052 [P0] token 旋转原子且旧 token 失效
- 请求：rotate 已存在 token。
- 期望：新 token secret 只返回一次；旧 token 即时不可认证；不会出现同时无新旧 token 或两个有效 token 的非预期中间态；审计只记录 ID/label/结果。

### ADM-053 [P0] token 撤销立即生效且不可逆
- 请求：DELETE token 后用该 secret 访问 OneBot route，再重放相同 DELETE。
- 期望：访问失败；撤销幂等安全；不允许 un-revoke；API 响应不回显 secret。

### ADM-054 [P0] token list 最小披露
- 请求：super_admin 查询 token 列表/详情；admin 未获授 `tokens.read_meta` 时查询；auditor 查询。
- 期望：只有有 `tokens.read_meta` 者可访问；只返回 metadata/hint；任何角色都无法读回 secret、verifier/hash 或完整 Authorization header。

### ADM-055 [P0] token scopes 白名单校验
- 请求：scope 填任意未知值、管理员 scope、通配符或格式注入。
- 期望：`400 validation_failed`；只接受服务端允许的 OneBot scope；token 不能授权管理端 API。

## 群与用户管理

### ADM-056 [P0] 用户状态变更有权限、并发保护和审计
- 请求：`users.write` actor 在合法 ETag 下禁用用户。
- 期望：成功更新；旧 ETag 重试得到 `409`；审计包含 actor/目标/前后脱敏状态/原因。

### ADM-057 [P0] 群成员 moderation action 白名单
- 请求：action 为 mute/unmute/remove/restore 各合法值；以及 `ban_all`、自定义 SQL、未知字符串。
- 期望：合法值按权限和参数运行；未知值 `400` 且不变更。

### ADM-058 [P0] 群成员移除需要显式确认
- 请求：remove 缺 `confirm:true`，再带确认字段执行。
- 期望：缺确认被拒；带确认仍须 `groups.member_moderate`、CSRF、If-Match 和幂等键；均审计。

### ADM-059 [P0] moderation 时长范围受限
- 请求：duration 为 0、负数、极大值、非整数或超过服务端上限。
- 期望：`400 validation_failed`；不静默钳制、不实际禁言。

### ADM-060 [P1] 搜索只在受控字段参数化执行
- 请求：q 含 SQL/通配符注入内容。
- 期望：按字面受限搜索或安全拒绝；不会改变查询结构或绕过管理员授权范围。

## 审计与系统状态

### ADM-061 [P0] 成功敏感操作 append-only 审计
- 请求：改 honor rule、旋转 token、禁用用户、踢出群成员各一次。
- 期望：各自恰有可关联记录：UTC 时间、actor/角色快照、动作、目标、结果、request ID、脱敏前后摘要；token secret 与聊天内容不可出现。

### ADM-062 [P0] 失败的敏感操作也留安全事件
- 请求：CSRF 失败、RBAC 拒绝、无效 token rotate、输入校验拒绝。
- 期望：按安全事件策略留下 actor/IP 脱敏/请求 ID/失败码；不记录密码、CSRF、token secret 或完整 body。

### ADM-063 [P0] 审计事件不可由管理 API 篡改
- 请求：auditor/admin 尝试 POST/PATCH/DELETE audit event 或更改过滤结果。
- 期望：写路由不存在/405 或 403；原记录不变。审计导出也不能修改源事件。

### ADM-064 [P0] 审计过滤与 cursor 分页稳定
- 请求：按 actor/action/target/time 查询并翻页。
- 期望：只允许白名单过滤字段；稳定顺序；无重复/遗漏；auditor 可读、无写权限。

### ADM-065 [P0] 审计与业务变更原子关联
- 故障注入：业务数据库提交或审计写入一侧失败。
- 期望：不得出现已成功敏感变更无可靠审计；事务/outbox 最终可恢复，request ID 可关联。

### ADM-066 [P0] system status 不暴露环境秘密
- 请求：`system.read` 查询 status。
- 期望：只返回组件健康/版本/uptime 等摘要；不含 env、pepper、DB URI、内部完整路径、未脱敏 panic 或用户内容。

### ADM-067 [P1] 错误响应不泄漏内部细节
- 故障注入：DB 错误、规则 worker panic、依赖超时。
- 期望：通用错误 code + request ID；无堆栈、SQL、路径、认证秘密；服务端可用受控日志定位。

### ADM-068 [P1] 审计保留策略明确且无 API 清除
- 操作：查看公开策略/管理配置并尝试请求清空审计。
- 期望：保留期由部署策略明确；不存在管理员可调用的清空/篡改 API；过期清理如有，仅按受控运维策略执行并可追踪。

## 验收门槛

- 所有 `[P0]` 用例必须在 MVP 上线前自动化通过。
- 所有 API 权限/CSRF/并发/幂等用例至少使用真实 HTTP middleware 栈测试，不能只测 helper 函数。
- CORS、cookie 属性、TLS、header、错误状态用真实 HTTP 请求/响应断言。
- secret 保密用 canary 值扫描 API response、test logger、审计表和普通数据库读取结果；断言内容脱敏。
- 历史不可变与并发冲突用持久化层集成测试覆盖；时间边界使用冻结时钟。
- 用例实现/未实现状态由后续管理端 CI 报告；本文本身不宣称当前功能已经存在。
