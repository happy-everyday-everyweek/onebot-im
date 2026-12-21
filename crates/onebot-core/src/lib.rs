//! # onebot-core
//!
//! OneBot v11 接口层核心：纯逻辑，无网络依赖。
//!
//! 模块：
//! - [`ids`]：内部字符串 ID ↔ v11 数字 ID 投影，message_id 持久化 alias 与反查表
//! - [`segment`]：内部消息段 ↔ v11 消息段双向转换
//! - [`event`]：v11 事件 → 内部事件映射与兜底
//! - [`response`]：动作响应构造、echo 规则、retcode
//! - [`action`]：动作分类（不实现清单）、群荣誉注册表投影
//! - [`sign`]：HTTP POST 上报的 HMAC-SHA1 签名
//!
//! 测试对照 `docs/onebot-v11-conformance.md` 的金标准用例，每条用例一个测试函数。

pub mod action;
pub mod event;
pub mod ids;
pub mod response;
pub mod segment;
pub mod sign;
