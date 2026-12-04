//! Approved P1-A fixed-recipe integration. No real Agent or arbitrary command entry.
pub mod authorization;
pub mod cancel;
pub mod control;
pub mod execution;
pub mod fixture;
pub mod lease;
pub mod network;
pub mod peer_probe;
pub mod process;
pub mod recovery;
pub mod transport;

use agentguard_protocol::{ProtocolError, Result};
pub(crate) fn error(code: &'static str) -> ProtocolError {
    ProtocolError::new(code, "受控测试未满足条件；已停止新的派发。")
}
pub(crate) fn checked<T, E>(value: std::result::Result<T, E>, code: &'static str) -> Result<T> {
    value.map_err(|_| error(code))
}
