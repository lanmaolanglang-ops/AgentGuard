//! Disabled typed Network Broker boundary for the P1-A candidate.
//! Input is only frozen snapshot data. There is no resolver, socket, transport,
//! callback, process, ledger or launch capability in this interface. It cannot
//! return success; an actual request proxy requires a separately reviewed backend.

use agentguard_protocol::{parse::parse_json, schema::Schemas};
use serde::Serialize;
use serde_json::{Value, json};
use std::convert::Infallible;

#[derive(Clone, Copy, Debug, Eq, PartialEq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum NetworkRefusal {
    Malformed,
    UnsupportedRecipe,
    NativeDenied,
    NativeUnknown,
    InvalidSnapshot,
    BackendUnavailable,
}

impl NetworkRefusal {
    /// Static redacted projection: input URLs, hosts, body data and credentials
    /// are neither retained nor echoed. Even a valid snapshot is no authority.
    pub fn view(self) -> Value {
        json!({"decision":"deny","reason":self,"network_io_started":false,
            "grant_created":false,"enforcement_state":"none",
            "request_proxy_available":false,"os_isolation_verified":false})
    }
}

/// Validate enough frozen structure to return a precise refusal. This function
/// never grants preparation or launch authority, even if a caller supplies a
/// complete network authorization claiming broker_egress or os_verified.
pub fn request(raw_operation: &[u8]) -> Result<Infallible, NetworkRefusal> {
    let op = parse_json(raw_operation).map_err(|_| NetworkRefusal::Malformed)?;
    if op["recipe"] != "network.http.v1" {
        return Err(NetworkRefusal::UnsupportedRecipe);
    }
    for permission in [
        &op["native_permission"],
        &op["network_authorization"]["native_permission"],
    ] {
        if permission == "deny" {
            return Err(NetworkRefusal::NativeDenied);
        }
        if permission != "allow" {
            return Err(NetworkRefusal::NativeUnknown);
        }
    }
    Schemas::new()
        .and_then(|schemas| schemas.validate("operation-v2", &op))
        .map_err(|_| NetworkRefusal::InvalidSnapshot)?;
    Err(NetworkRefusal::BackendUnavailable)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn network_operation() -> Value {
        let fixtures: Vec<Value> =
            serde_json::from_str(include_str!("../../../../fixtures/p0.1.json")).unwrap();
        let fixture =
            |name: &str| fixtures.iter().find(|v| v["id"] == name).unwrap()["value"].clone();
        let mut operation = fixture("OP01");
        operation["recipe"] = json!("network.http.v1");
        operation["arguments"] = json!({"request_data_digest":"a".repeat(64)});
        operation["network_authorization"] = fixture("NW01");
        operation
    }

    fn refusal(operation: &Value) -> NetworkRefusal {
        request(&serde_json::to_vec(operation).unwrap()).unwrap_err()
    }

    #[test]
    fn complete_network_snapshot_is_always_refused_without_claiming_a_proxy() {
        let mut operation = network_operation();
        Schemas::new()
            .unwrap()
            .validate("operation-v2", &operation)
            .unwrap();
        assert_eq!(refusal(&operation), NetworkRefusal::BackendUnavailable);
        operation["network_authorization"]["enforcement_state"] = json!("os_verified");
        assert_eq!(refusal(&operation), NetworkRefusal::InvalidSnapshot);
        let view = refusal(&operation).view();
        assert_eq!(view["decision"], "deny");
        assert_eq!(view["enforcement_state"], "none");
        assert_eq!(view["request_proxy_available"], false);
        assert_eq!(view["network_io_started"], false);
        assert_eq!(view["grant_created"], false);
    }

    #[test]
    fn native_denial_unknown_and_missing_binding_cannot_fall_through() {
        for pointer in [
            "/native_permission",
            "/network_authorization/native_permission",
        ] {
            for (permission, expected) in [
                ("deny", NetworkRefusal::NativeDenied),
                ("unknown", NetworkRefusal::NativeUnknown),
            ] {
                let mut op = network_operation();
                *op.pointer_mut(pointer).unwrap() = json!(permission);
                assert_eq!(refusal(&op), expected);
            }
        }
        for field in [
            "destination_ip",
            "request_body_digest",
            "proxy",
            "dns_answers",
            "max_requests",
        ] {
            let mut op = network_operation();
            op["network_authorization"]
                .as_object_mut()
                .unwrap()
                .remove(field);
            assert_eq!(refusal(&op), NetworkRefusal::InvalidSnapshot);
        }
    }

    #[test]
    fn bounded_strict_input_and_redacted_refusals_do_not_echo_data() {
        assert_eq!(
            request(br#"{"recipe":"network.http.v1","recipe":"network.http.v1"}"#).unwrap_err(),
            NetworkRefusal::Malformed
        );
        assert_eq!(
            request(&vec![b' '; agentguard_protocol::parse::MAX_FRAME_BYTES + 1]).unwrap_err(),
            NetworkRefusal::Malformed
        );
        let mut op = network_operation();
        op["recipe"] = json!("shell.exec");
        assert_eq!(refusal(&op), NetworkRefusal::UnsupportedRecipe);
        op = network_operation();
        op["schema_version"] = json!("3.0.0");
        assert_eq!(refusal(&op), NetworkRefusal::InvalidSnapshot);
        op = network_operation();
        op["network_authorization"]["host"] = json!("secret-canary.invalid");
        let output = refusal(&op).view().to_string();
        assert!(!output.contains("secret-canary"));
        assert!(!output.contains("sink.invalid"));
    }
}
