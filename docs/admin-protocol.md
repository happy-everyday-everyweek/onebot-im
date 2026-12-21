# WebUI 管理端协议规格

> 版本：v0.1（MVP）· 状态：草案
>
> 本文只规定管理端 API 与安全/数据语义；不定义聊天客户端协议，也不假设现有管理端已经实现。

## 1. 边界与设计原则

WebUI 管理端是**独立的管理应用**，不是第一方聊天客户端，也不是 OneBot bot 接入端。
其独立 REST API 前缀为 `/admin/v1`，使用独立管理员身份与权限；不得复用或接受 OneBot `access_token`。
管理端负责用户/群管理、荣誉注册表、机器人接入凭证和系统/审计查看。它不负责收发聊天消息。

原则：

1. 默认拒绝；每个路由显式要求权限，服务端逐请求鉴权。
2. 高风险变更须审计；日志不存秘密、凭证明文或完整敏感请求体。
3. 规则只能选服务端白名单规则并提供受校验参数，不执行任意表达式、脚本、模板代码或用户上传程序。
4. token 创建时明文只返回一次；服务端只保存不可逆 verifier/hash，后续无法读回。
5. 列表接口一律分页、稳定排序；变更接口可用幂等键；并发写入须冲突检测。
6. 删除配置不得级联抹去已产生的业务历史或审计记录。

## 2. 传输、鉴权与响应约定

### 2.1 传输

- 生产只接受 HTTPS；HTTP 明文只允许 loopback 开发配置。生产环境 `super_admin` 必须启用 MFA（WebAuthn 或 TOTP），敏感操作按部署策略要求近期重新认证。
- JSON UTF-8；请求体默认上限 1 MiB，超限 `413`。
- API 不启用跨源凭证式通配。生产允许源须由服务端精确 allowlist 配置；不反射任意 `Origin`。登录也校验精确 Origin/Referer，避免 login-CSRF。
- 管理 API 和 OneBot API 使用分离的路由、middleware、凭证类型和审计上下文；管理 API 响应按敏感程度禁止缓存。
- 含 session、CSRF、邀请凭证或一次性 secret 的响应设置 `Cache-Control: no-store`、`Pragma: no-cache`；代理/CDN 不得缓存管理 API。CORS allowlist 变化采用部署配置，不由此 API 修改。
- 管理员密码使用 Argon2id（或同等经审查的抗 GPU 密码哈希）存储；禁止明文/可逆加密保存。登录成功后轮换 session ID，避免 session fixation。

### 2.2 管理员认证

MVP 采用服务端管理员登录会话：`POST /admin/v1/auth/login` 交换用户名/密码为随机高熵会话 cookie。Cookie 属性至少为 `HttpOnly; Secure; SameSite=Strict; Path=/admin`，服务端存储 session hash/标识、管理员 ID、过期和撤销状态。成功登录与注销可审计；密码不得写日志。登录响应不返回可长期使用的 bearer token。

管理员账号由安装时的受控 CLI/部署流程创建**首个 `super_admin`**，不设默认用户名/密码、不开放匿名注册。后续只可由 `super_admin` 创建一次性邀请（见管理员邀请路由）；邀请码随机、高熵、短时有效、单次使用，数据库只保存不可逆 verifier。激活时管理员自行设置密码并完成 MFA enrollment；邀请链接不得写入日志或审计。

生产环境所有 `super_admin` 必须启用 MFA（WebAuthn 优先，TOTP 可选），登录时密码成功后先创建短时、单次使用的 pre-auth challenge，MFA 验证成功后才签发完整 session cookie。挑战 ID 不等同于 session、只允许用于完成该次认证；失败也限速。登录后轮换 session ID，防止 session fixation。高风险操作可要求近期重新认证；不能只由客户端声明“已重新认证”。

所有状态变更（POST/PUT/PATCH/DELETE）必须验证 CSRF token，优先采用 synchronizer-token：登录后由 `GET /auth/csrf` 返回 token，客户端在 `X-CSRF-Token` 回传；服务端同时校验 Origin/Referer 的精确允许源。SameSite cookie 只是纵深防御，不替代 CSRF 检查。只读 GET/HEAD 不需 CSRF，但仍要认证和授权。匿名登录/激活请求不使用已登录 CSRF token，但必须校验精确 Origin、限速并防重放。

登录限速：按账号和来源地址分别限速；连续失败采用递增延迟/短时锁定，返回通用错误，不泄漏账号是否存在。会话空闲和绝对有效期可配置；注销及管理员禁用应即时撤销该管理员的会话。

### 2.3 RBAC

固定 MVP 角色；权限由服务端判定，不能相信客户端传来的角色或资源范围。

| 角色 | 权限 |
|---|---|
| `super_admin` | 全部管理权限；管理管理员与角色；签发/旋转/撤销 token；规则注册表与全局设置 |
| `admin` | 用户/群操作、荣誉配置和计算控制、系统状态查看；不能管理管理员，不能显示/读取已有 token secret |
| `auditor` | 只读系统、操作审计、群/用户与荣誉历史；不得触发任何业务变更或读取 token verifier |

权限名建议采用 `users.read/write/disable`、`groups.read/write/member_moderate`、`honors.read/write/compute`、`tokens.read_meta/write`、`system.read`、`audit.read`、`admins.read/write`。按 endpoint 要求最小权限；高风险操作（封禁/解封、改荣誉规则、token 旋转/撤销、管理员禁用/降权）须 `super_admin` 或显式权限主体。MVP 不提供自定义角色编辑 API；HTTP 管理端不能把任何主体提升为 `super_admin`，新增/恢复最高权限身份只能经受控 CLI/部署流程并留下运维审计记录。

### 2.4 错误格式

错误响应统一 JSON；错误消息可展示但不得包含密钥、密码、SQL、堆栈或内部路径。

```json
{
  "error": {
    "code": "validation_failed",
    "message": "请求参数无效",
    "request_id": "req_01J...",
    "fields": [{ "field": "key", "reason": "format" }]
  }
}
```

| HTTP | `code` 示例 | 语义 |
|---|---|---|
| 400 | `validation_failed` | JSON/schema/字段验证失败 |
| 401 | `unauthenticated` | 会话缺失、失效或撤销 |
| 403 | `forbidden` / `csrf_failed` | 已登录但权限不足；或 CSRF/来源验证失败 |
| 404 | `not_found` | 资源不存在或按策略隐藏存在性 |
| 409 | `conflict` / `idempotency_conflict` | ETag 版本冲突、重复 key、幂等键复用不同请求 |
| 413 | `body_too_large` | 请求体超限 |
| 415 | `unsupported_media_type` | 不接受的 Content-Type（仅 JSON UTF-8） |
| 428 | `precondition_required` | 更新/删除现存可变资源缺少 `If-Match` |
| 429 | `rate_limited` | 限速；可有 `Retry-After` |
| 500 | `internal_error` | 通用服务端错误 |
| 503 | `unavailable` | 依赖暂不可用 |

验证错误可返回有限字段原因，不回显提交的秘密值。错误体不得把权限失败伪装成成功。

## 3. 通用 REST 约定

- 成功 JSON 一律 `{ "data": ..., "meta"?: ... }`；删除成功可 `204 No Content`。
- 列表 query：`limit` 默认 50、范围 1–100；`cursor` 为不透明分页游标；`sort` 固定白名单字段；响应 `meta.next_cursor`。不接受客户端拼接 SQL/任意排序字段。
- 可变配置资源返回 `ETag: "<version>"`；PATCH/DELETE 对现存资源要求 `If-Match`，不匹配 `409 conflict`；本协议明确规定缺少 `If-Match` 返回 `428 precondition_required`，避免覆盖并发更新。创建不使用 If-Match。
- 支持幂等的写路由接受 `Idempotency-Key`（高熵客户端生成、长度 16–128）；同 key+同主体+同请求在 24 小时内重放原结果，同 key 对应不同请求 `409 idempotency_conflict`。登录、CSRF 获取和只读接口不使用此头。
- 时间均为 RFC 3339 UTC；所有 ID 在 JSON 中为字符串，避免 JS 整数精度问题。
- PATCH 只更新 body 中显式字段；未知字段拒绝（400），不可用 `null` 隐式删除；显式删除使用对应操作/字段语义。

## 4. 路由目录与示例

### 4.1 管理员会话

#### `POST /admin/v1/auth/login`

无需已有 session；按账号/IP 限速。Request:

```json
{ "username": "operator", "password": "<secret>" }
```

成功 `200` 设置安全 session cookie；Body 不含密码或 session secret。对尚未启用 MFA 且非生产 super_admin 的账号，可在此完成登录；MFA 已启用或生产 super_admin 必须走两阶段认证：密码正确时返回 `202 Accepted`、`mfa_required=true` 与短时一次性 `challenge_id`，**不签发完整 session cookie**，之后调用 MFA verify。失败统一 `401 unauthenticated`。

#### `GET /admin/v1/auth/me`

需已认证 session；返回 `{ "data": { "admin_id": "...", "username": "...", "roles": ["admin"], "mfa_enabled": true } }`。该路由不能要求 `system.read`，否则初始创建的管理员无法获知当前主体与 MFA 状态。绝不返回凭证 hash。

#### `POST /admin/v1/auth/mfa/verify`

使用登录路由返回的短时 pre-auth challenge 提交 WebAuthn assertion 或 TOTP code。Request 包含 `challenge_id` 和对应的 `proof`。挑战 ID 不等同于 session，只允许完成该次认证；成功一次即消费 challenge 并签发完整 cookie。登录和 challenge 均限速；响应不得泄漏账号是否存在。MFA 未启用且不要求 MFA 的低权限账号可由 login 直接建立 session。

#### `POST /admin/v1/auth/mfa/challenge`

仅在**已建立 session**后，为敏感操作发起一次近期重新认证 challenge（不是登录第二步）。需有效 session + CSRF。Request 指定 `purpose`（服务端白名单操作，如 `admin_invitation_create`、`admin_disable`、`token_rotate`）。返回短时 `challenge_id`。随后由 `mfa/verify` 验证时传入 `purpose` 并校验与 challenge 绑定；成功后服务端更新短有效期的 `recently_reauthenticated_at/purpose`。不能跨 purpose 重用，单次消费。生产 `super_admin` 不能绕过；其他主体可按部署策略使用新鲜密码完成重新认证。

#### `POST /admin/v1/auth/mfa/enroll`

需已认证 session、CSRF 和近期重新认证；仅 `super_admin` 能操作自身 MFA enrollment（不得由其他管理员代为绕过）。提供 WebAuthn credential 或 TOTP enrollment material；任何 TOTP seed/恢复码只显示一次，不进审计或日志。激活前要求验证一次有效证明。MFA 禁用/替换须重新认证并审计；生产 super_admin 不允许停用 MFA。

#### `POST /admin/v1/admin-invitations`

需 `admins.write` + MFA/近期重新认证 + CSRF + `Idempotency-Key`；仅 `super_admin` 可邀请 `admin` 或 `auditor`，`admin` 仅可邀请 `auditor`（该权限必须显式授予，MVP 默认不授予）。不能创建第二个 `super_admin`。Request:

```json
{ "username": "new-operator", "role": "admin", "expires_in_seconds": 3600 }
```

成功 `201` 一次性返回 `invite_secret`；只存 verifier/hash，不写日志/审计；高熵、单次消费、默认 1 小时过期。幂等重放不可再次返回 invite secret，应返回 `secret_not_replayed`。邀请不能授予超出创建者可委派权限。

#### `POST /admin/v1/auth/activate-invitation`

匿名激活路由；校验精确 Origin、邀请码 verifier/到期/未使用并限速。Request 包含一次性 `invite_secret`、用户设定的密码和 MFA enrollment material。事务中原子消费邀请、保存 Argon2id 密码 verifier、创建 admin identity；邀请 secret 在成功响应与日志中不得回显。生产 admin 激活必须完成 MFA enrollment。CSRF 不依赖登录 session，但必须防跨源、重放与暴力猜测。

#### `GET /admin/v1/auth/csrf`

需登录；返回与当前会话绑定的 CSRF token：

```json
{ "data": { "csrf_token": "<random-token>" } }
```

#### `POST /admin/v1/auth/logout`

需登录 + CSRF；撤销当前会话并清 cookie，`204`。

### 4.2 管理员与邀请生命周期

#### `GET /admin/v1/admins?limit=50&cursor=...`

需 `admins.read`（仅 `super_admin`）；分页返回 administrator ID、用户名、角色、MFA 状态、enabled 状态和时间，不返回密码 verifier/session 数据。

#### `PATCH /admin/v1/admins/{admin_id}`

需 `admins.write`（仅 `super_admin`）+ MFA/近期重新认证 + CSRF + If-Match + Idempotency-Key。只允许禁用/重新启用 `admin` 或 `auditor`、移除其受限角色；不能通过 HTTP 管理 API创建、提升、恢复或转移 `super_admin`。不得禁用最后一个可用 `super_admin`。自身降权/禁用需要另一位已 MFA `super_admin` 确认；最后一个最高权限身份恢复只走受控部署 CLI。成功事务与审计原子关联，目标 session 立即失效。

#### `GET /admin/v1/admin-invitations?limit=50&cursor=...`

需 `admins.read`；分页返回邀请 ID、目标角色、状态、创建/到期/消费时间；不返回 invite secret 或 verifier。

#### `DELETE /admin/v1/admin-invitations/{id}`

需 `admins.write` + MFA/近期重新认证 + CSRF + If-Match + Idempotency-Key；撤销未消费邀请，立即失效，审计不含秘密。

### 4.3 系统状态

#### `GET /admin/v1/system/status`

需 `system.read`；返回服务健康/版本/启动时间/受控队列与依赖健康摘要，不返回 env、密钥、数据库连接串、完整内部路径、原始 panic 或未经脱敏的个人数据。

```json
{ "data": { "status": "healthy", "version": "0.1.0", "uptime_seconds": 3600, "components": [{ "name": "database", "status": "healthy" }] } }
```

### 4.4 用户与群

#### `GET /admin/v1/users?limit=50&cursor=...&q=...&status=active`

需 `users.read`；分页、稳定排序。`q` 只对受控字段（ID/昵称）做参数化搜索，长度限制 1–128，结果按当前管理员授权范围返回。

#### `GET /admin/v1/users/{user_id}`

需 `users.read`；返回用户管理摘要和版本 ETag，不返回认证密钥/密码 hash。

#### `PATCH /admin/v1/users/{user_id}`

需 `users.write` + CSRF + If-Match + 幂等键。MVP 只允许受控状态字段（如 `status: active|disabled`）及审核备注；状态切换应记录原因。不可由管理端改用户密码或模拟用户登录。

#### `GET /admin/v1/groups?limit=50&cursor=...&q=...`

需 `groups.read`；分页、稳定排序。

#### `GET /admin/v1/groups/{group_id}`

需 `groups.read`；返回群摘要、成员数、状态与 ETag。

#### `PATCH /admin/v1/groups/{group_id}`

需 `groups.write` + CSRF + If-Match + 幂等键。可设置群状态（active/disabled）、名称或受控群设置；审计变更前后摘要。

#### `GET /admin/v1/groups/{group_id}/members?limit=50&cursor=...&q=...`

需 `groups.read`；分页。

#### `PUT /admin/v1/groups/{group_id}/members/{user_id}/moderation`

需 `groups.member_moderate` + CSRF + If-Match + 幂等键。Request 示例：

```json
{ "action": "mute", "duration_seconds": 3600, "reason": "人工审核" }
```

`action` 白名单 `mute|unmute|remove|restore`；时长须在服务端配置范围，`remove` 需要二次确认字段 `confirm: true`。所有操作审计 actor、目标、原因与结果；不允许通过任意 JSON 修改角色/管理员字段。

### 4.5 群荣誉类型注册表

此注册表是管理端核心配置之一。内置五种 `talkative`、`performer`、`legend`、`strong_newbie`、`emotion` 均保留 v11 投影 key；**类型可配置，但 key 不可改、不可删除**。允许 `admin` 修改名称/描述/图标/排序/规则参数及启停状态。可自定义类型仅属于内部/管理端荣誉注册表。标准 OneBot v11 `get_group_honor_info` 的 `type` 只接受五种内置标准值和 `all`；管理端自定义类型不得伪装成标准 key、塞入标准响应，或声称 SDK 会识别。若未来让 bot 读取自定义荣誉，须另定义显式非标准扩展 action/能力发现机制，不属于本协议 MVP。

**规则只允许有限白名单**，实现必须由服务端内建且版本化；不能提交 DSL、脚本、表达式或任意查询。MVP 白名单可为：

- `daily_top_messages`：参数 `window_days`（1–31）、`top_n`（1–100）、`min_messages`（非负有上限整数）
- `consecutive_active_days`：参数 `min_days`（1–365）、`window_days`（1–365）
- `contribution_score`：参数 `window_days`（1–365）、`top_n`（1–100）、`weights`（仅白名单事件类型与有界非负数）
- `new_member_activity`：参数 `new_member_days`（1–90）、`window_days`（1–365）、`top_n`（1–100）
- `activity_score`：参数 `window_days`（1–365）、`top_n`（1–100）、`weights`（白名单事件类型）

请求中规则 key 必须从服务端 `/honor-rules` 返回的白名单选择；参数 schema 按规则严格校验、拒绝未知字段/非有限数/越界值/重复或不支持事件类型。没有规则所需数据时不得静默生成错误荣誉；计算失败记录状态与脱敏错误并保留上次成功结果。

#### `GET /admin/v1/honor-rules`

需 `honors.read`；列出可用规则及 JSON 参数 schema、版本、限制和说明。响应不得暴露数据库查询或脚本运行能力。

```json
{ "data": [{ "key": "daily_top_messages", "version": 1, "params_schema": { "window_days": { "type": "integer", "min": 1, "max": 31 }, "top_n": { "type": "integer", "min": 1, "max": 100 } } }] }
```

#### `GET /admin/v1/honor-types?limit=50&cursor=...`

需 `honors.read`；返回类型、builtin、enabled、当前规则、参数、版本和更新时间。分页规则仍适用。这里只是内部管理注册表，不是 OneBot action 能力发现接口。


#### `POST /admin/v1/honor-types`

需 `honors.write` + CSRF + 幂等键；仅创建自定义类型。Request:

```json
{
  "key": "star_contributor",
  "name": "闪耀贡献者",
  "description": "近期贡献分最高的成员",
  "icon": "medal_star",
  "sort_order": 60,
  "enabled": true,
  "rule": "contribution_score",
  "rule_params": { "window_days": 30, "top_n": 3, "weights": { "message": 1, "helpful_reaction": 2 } }
}
```

成功 `201` 返回类型定义（不含敏感信息），设置 ETag。重复 key `409 conflict`；非法 key / 未知规则 / 参数越界 `400 validation_failed`。

#### `PATCH /admin/v1/honor-types/{key}`

需 `honors.write` + CSRF + If-Match + 幂等键；仅允许 name/description/icon/sort_order/enabled/rule/rule_params 修改。内置 key 只允许改展示与规则参数，不可改 key/builtin；修改规则时生成新配置版本，旧版本和历史记录保持可追溯。

#### `DELETE /admin/v1/honor-types/{key}`

需 `honors.write` + CSRF + If-Match + 幂等键。内置五种返回 `409 builtin_type_immutable`。自定义类型默认**软删除/停用**：从新计算与默认列表中移除，历史荣誉记录保留原 key、展示快照、配置版本，不级联删除。只有数据保留策略允许且无历史引用时才可物理清除，MVP 不提供物理删除 API。

#### `POST /admin/v1/honor-types/{key}/recompute`

需 `honors.compute` + CSRF + 幂等键；不接受脚本或规则内容，只对已配置类型和限定群/时间范围触发。请求必须有范围上限（最多群数/天数由服务端配置），异步返回 `202` + job ID；重复幂等请求返回同一 job。操作和结果审计。

#### `GET /admin/v1/groups/{group_id}/honors?limit=50&cursor=...&type=...`

需 `honors.read`；分页只读当前/历史结果。`type` 为内部管理注册表 key（包括已停用类型，用于查看历史），不得用于扩展 OneBot v11 标准 action。每条结果至少含 `record_id`、group/user ID、honor type key、类型展示快照、计算时间、rule version 和来源窗口；历史记录不随类型重命名/停用而重写。

### 4.6 OneBot access token 管理

这是管理 **bot 接入凭证**，不是管理员会话。token 按 OneBot access token 用途签发，绝不用于管理 API。

#### `GET /admin/v1/access-tokens?limit=50&cursor=...`

需 `tokens.read_meta`（super_admin；admin 仅在显式授予该权限后可读；auditor 默认不可读）。仅返回 `id`、label、scopes、状态、创建/到期/最近使用时间、末 4 字符 hint（如可安全保存），**不得返回 token 明文或可逆密文/hash/verifier**。

#### `GET /admin/v1/access-tokens/{id}`

需 `tokens.read_meta`；与列表一致，只返回非秘密 metadata、状态、scopes、时间与 ETag。不存在或无权查看按策略返回 404。不能返回 token、secret、verifier 或 hash。

#### `POST /admin/v1/access-tokens`

需 `tokens.write` + CSRF + 幂等键。Request:

```json
{ "label": "production-bot", "scopes": ["onebot.connect", "onebot.actions", "onebot.events"], "expires_at": "2027-12-01T00:00:00Z" }
```

服务端生成不可预测的高熵随机 secret，响应**仅此次**含一次明文：

```json
{ "data": { "id": "tok_...", "label": "production-bot", "secret": "<show-once>", "created_at": "...", "expires_at": "..." }, "meta": { "secret_display_count": 1 } }
```

明文不写日志、不进审计、不写 analytics、不进入后续 GET。存储只保存带服务端 pepper 的安全 verifier（推荐 HMAC-SHA-256 keyed verifier；pepper 通过部署 secret 注入且不与 DB 同存），比较使用 constant-time。数据库备份不得含原始 secret。不能通过 reset/retrieve 取回，只能 rotate。

#### `POST /admin/v1/access-tokens/{id}/rotate`

需 `tokens.write` + CSRF + If-Match + 幂等键；原子签发新 secret、撤销旧 token；旧 token 立即失效或按显式短暂 grace 配置失效（MVP 默认立即失效）。新明文仅响应一次。轮换通知只能告知 token ID/label，不含 secret。

#### `DELETE /admin/v1/access-tokens/{id}`

需 `tokens.write` + CSRF + If-Match + 幂等键；撤销 token，`204`。撤销不可逆；审计只写 token ID/label、actor、时间、原因，不写 secret/verifier。

### 4.7 审计日志

#### `GET /admin/v1/audit-events?limit=50&cursor=...&actor_id=...&action=...&target_type=...&since=...&until=...`

需 `audit.read`；只读分页、稳定排序、过滤器白名单。管理员不可通过管理 API 修改/删除审计事件。每个成功或失败的敏感操作都记录：event ID、UTC 时间、actor ID/角色快照、动作、目标类型/ID、结果、request ID、来源地址（按部署隐私策略脱敏）、变更前后**脱敏摘要**和失败码。不得记录密码、cookie、CSRF、OneBot secret、verifier、完整认证头或未经脱敏的聊天内容。审计记录 append-only；保留期由运维策略配置并至少显式告知，不做用户可调用的清除接口。

## 5. 自定义字段与生命周期

- 自定义 honor key 只在创建时确定，满足格式约束；停用不释放 key，避免历史 key 被复用指向另一语义。
- 内置类型的 `builtin=true` 和 key 不可改、不可删；可以调规则参数、展示元数据、启停计算。关闭启用只影响之后计算，不改历史。
- 规则定义按版本不可变：规则参数 PATCH 创建新版本；每个结果记录 rule key/version、参数快照 hash、时间窗口。历史查询展示结果产生时的 name/icon 快照。
- 对记录使用 `status=active|expired|revoked` 等显式状态；纠错应新增修正/撤销事件，不能静默覆写历史。MVP 可不提供单条历史修改或删除。
- 规则白名单实现更新要兼容旧结果读取；无法再执行旧规则时仍可展示快照和结果。

## 6. 审计、幂等和并发的必须行为

- 需要 CSRF 的请求若 CSRF 缺失/无效：`403 csrf_failed`，业务数据不变，记录安全事件（不得记录 token 值）。
- CORS preflight 只对配置 allowlist 的 Origin 回应；不匹配的跨域来源无 `Access-Control-Allow-Origin`，带凭证 `*` 永远禁止。
- 所有管理写请求按管理员、IP 和目标资源做限速；登录、token 创建/轮换、规则重算、成员封禁限额更严格。429 提供合适 `Retry-After`，不泄漏限流内部 key。
- 乐观并发：客户端提交旧 ETag 时 `409 conflict`，不覆盖服务器新版本；响应可返回当前 version，不返回敏感内部字段。
- 幂等键绑定 administrator/session actor、HTTP method、规范化 path/body hash。不同 actor 不共享幂等结果；body hash 采用不含 secret 的规范化表示，秘密 create 请求的幂等重放需特别确保**不再次返回 secret**：首次结果不缓存明文；重复创建返回现有 token metadata 和 `secret_not_replayed`，客户端只能旋转新 token。
- 对不可恢复副作用先完成权限/CSRF/校验/并发检查，再提交事务；审计应与业务变更同事务或使用可靠 outbox，不能出现成功变更无审计。

## 7. MVP 不做的危险功能

- 任意脚本、JS/Lua/Python、用户自定义 SQL、任意正则/表达式执行
- 从数据库读取或重新显示已有 token secret；无 secret 导出/恢复接口
- 物理删除内置/自定义 honor 历史或审计事件
- 将管理 session 或角色字段混入 OneBot 访问 token
- 客户端控制 CORS allowlist、认证策略、pepper/密钥或审计保留期
- 通过管理端代理任意 URL/文件/网络请求

## 8. 路由权限速查

| 路由组 | 最低权限 | CSRF | ETag/幂等 |
|---|---|---:|---|
| `auth/login` | 无 | 否 | 否 |
| `auth/verify`, `auth/activate-invitation` | pre-auth/邀请凭证 | 否（Origin + 单次挑战防重放） | 不适用 |
| `auth/csrf`, `auth/me` | 已登录 | 否 | 否 |
| `auth/logout` | 已登录 | 是 | 否 |
| `auth/mfa/challenge`, `auth/mfa/enroll` | 已登录；enroll 需 super_admin | 是 | challenge 单次；enroll 按版本冲突保护 |
| `admin-invitations` POST/DELETE | `admins.write` + MFA/近期重新认证 | 是 | 是 |
| admins GET/PATCH | `admins.read/write`（仅 super_admin） | GET 否 / PATCH 是 | PATCH 是 |
| `system/status` | `system.read` | 否 | 否 |
| users/groups GET | `users.read` / `groups.read` | 否 | 否 |
| users/groups PATCH | `users.write` / `groups.write` | 是 | 是 |
| member moderation PUT | `groups.member_moderate` | 是 | 是 |
| honor-rules/types GET | `honors.read` | 否 | 否 |
| honor type POST/PATCH/DELETE | `honors.write` | 是 | 写操作均幂等，更新/删除 If-Match |
| honor recompute POST | `honors.compute` | 是 | 是 |
| access token GET | `tokens.read_meta` | 否 | 否 |
| access token POST/rotate/DELETE | `tokens.write` | 是 | 是 |
| audit-events GET | `audit.read` | 否 | 否 |
