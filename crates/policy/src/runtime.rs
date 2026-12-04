//! Runtime classification of frozen operation-v2 snapshots. No execution or signing.
//! A trusted caller registers an exact prepared object; paths alone confer no authority.
use agentguard_protocol::{crypto::typed_encode, parse::parse_json, schema::Schemas};
use serde_json::Value;
use sha2::{Digest, Sha256};

#[derive(Clone)]
pub struct PreparedScope {
    cwd: Value,
    target: Value,
    requestor: Value,
    executor: Value,
    runtime: Value,
    manifest: Value,
    policy_epoch: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct RuntimeDecision {
    pub risk: &'static str,
    pub disposition: &'static str,
    pub reason: &'static str,
    pub explanation: &'static str,
    pub digest: [u8; 32],
    pub policy_epoch: u64,
}

impl RuntimeDecision {
    pub fn eligible(&self) -> bool {
        self.disposition == "review" && self.risk == "low" && self.reason == "prepared_read"
    }
}

impl PreparedScope {
    /// Core only: register captured preparation facts, never an adapter verdict.
    /// Runtime registration does not certify any real Agent or OS isolation.
    pub fn register(operation: &Value, policy_epoch: u64) -> Result<Self, &'static str> {
        Schemas::new()
            .map_err(|_| "schema")?
            .validate("operation-v2", operation)
            .map_err(|_| "operation")?;
        if operation["recipe"] != "file.read.v1"
            || operation["targets"].as_array().is_none_or(|v| v.len() != 1)
            || operation["handle_manifest"]
                .as_array()
                .is_none_or(|v| v.len() != 1)
            || policy_epoch == 0
        {
            return Err("unsupported_preparation");
        }
        let target = &operation["targets"][0];
        let cwd = &operation["working_directory"];
        if target["kind"] != "file"
            || target["verification"] != "handle_verified"
            || cwd["kind"] != "directory"
            || cwd["verification"] != "handle_verified"
            || target["content_digest"].as_str().is_none()
            || target["file_id"].as_str().is_none()
            || target["volume_id"].as_str().is_none()
            || target["file_id"] == cwd["file_id"]
        {
            return Err("object_evidence");
        }
        Ok(Self {
            cwd: cwd.clone(),
            target: target.clone(),
            requestor: operation["requestor_principal"].clone(),
            executor: operation["executor_principal"].clone(),
            runtime: operation["runtime"].clone(),
            manifest: operation["handle_manifest"].clone(),
            policy_epoch,
        })
    }

    pub fn classify(&self, raw: &[u8]) -> RuntimeDecision {
        let digest: [u8; 32] = Sha256::digest(raw).into();
        let result = |risk, disposition, reason, explanation| RuntimeDecision {
            risk,
            disposition,
            reason,
            explanation,
            digest,
            policy_epoch: self.policy_epoch,
        };
        let Ok(op) = parse_json(raw) else {
            return result("unknown", "deny", "malformed", "操作结构不完整，不能批准。");
        };
        let Ok(schemas) = Schemas::new() else {
            return result("unknown", "deny", "schema", "无法核验操作结构，不能批准。");
        };
        let empty = Vec::new();
        let targets = op["targets"].as_array().unwrap_or(&empty);
        if targets
            .iter()
            .any(|t| t["path"].as_str().is_some_and(protected_path))
        {
            return result(
                "critical",
                "deny",
                "protected_target",
                "目标涉及系统或凭据目录，禁止执行。",
            );
        }
        if op["native_permission"] == "deny" {
            return result(
                "high",
                "deny",
                "native_deny",
                "原生权限已经拒绝，不能覆盖该决定。",
            );
        }
        if op["native_permission"] != "allow" {
            return result(
                "unknown",
                "deny",
                "native_unknown",
                "原生权限尚未核实，不能批准。",
            );
        }
        if schemas.validate("operation-v2", &op).is_err() {
            return result(
                "unknown",
                "deny",
                "schema",
                "操作不符合冻结协议，不能批准。",
            );
        }
        if op["recipe"] != "file.read.v1"
            || !op["command"].is_null()
            || !op["network_authorization"].is_null()
            || !op["script_digest"].is_null()
            || !op["executable_digest"].is_null()
        {
            return result(
                "unknown",
                "deny",
                "unsupported_recipe",
                "此入口只支持固定文件读取，不接受 Shell、脚本或网络操作。",
            );
        }
        let args = op["arguments"].as_object().expect("schema arguments");
        if args.len() != 2
            || args.get("target_index").and_then(Value::as_u64) != Some(0)
            || args
                .get("max_bytes")
                .and_then(Value::as_u64)
                .is_none_or(|n| n == 0 || n > 4096)
        {
            return result(
                "unknown",
                "deny",
                "arguments",
                "读取参数超出固定范围，需要重新准备。",
            );
        }
        if op["working_directory"] != self.cwd
            || targets.as_slice() != [self.target.clone()]
            || op["handle_manifest"] != self.manifest
        {
            return result(
                "high",
                "deny",
                "object_changed",
                "目标、内容或只读句柄发生变化，旧审批无效。",
            );
        }
        if op["requestor_principal"] != self.requestor
            || op["executor_principal"] != self.executor
            || op["runtime"] != self.runtime
        {
            return result(
                "unknown",
                "deny",
                "identity_changed",
                "执行身份或运行版本发生变化，必须重新准备。",
            );
        }
        let mut decision = result(
            "low",
            "review",
            "prepared_read",
            "只读取已准备的固定测试文件，最多 4096 字节；仍需本次人工确认。",
        );
        if let Ok(encoded) = typed_encode(&op) {
            let mut hash = Sha256::new();
            hash.update(b"AgentGuard/policy/runtime/v1\0");
            hash.update(self.policy_epoch.to_be_bytes());
            hash.update(encoded);
            decision.digest = hash.finalize().into();
        } else {
            return result(
                "unknown",
                "deny",
                "encoding",
                "操作无法可靠编码，不能批准。",
            );
        }
        decision
    }
}

fn protected_path(path: &str) -> bool {
    let lower = path.replace('/', "\\").to_lowercase();
    lower.starts_with("\\\\")
        || lower.contains("\\windows\\")
        || lower.contains("\\.ssh\\")
        || lower.contains("\\.aws\\")
        || lower.ends_with("\\.env")
        || lower.contains("\\credentials")
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    fn operation() -> Value {
        let values: Vec<Value> =
            serde_json::from_str(include_str!("../../../fixtures/p0.1.json")).unwrap();
        values.into_iter().find(|v| v["id"] == "OP01").unwrap()["value"].clone()
    }
    #[test]
    fn runtime_classifies_data_and_never_auto_allows() {
        let mut op = operation();
        let scope = PreparedScope::register(&op, 1).unwrap();
        let classify = |op: &Value| scope.classify(&serde_json::to_vec(op).unwrap());
        let decision = classify(&op);
        assert!(decision.eligible());
        assert_eq!(decision.disposition, "review");
        op["native_permission"] = json!("deny");
        assert_eq!(classify(&op).reason, "native_deny");
        op["native_permission"] = json!("unknown");
        assert!(!classify(&op).eligible());
        op["targets"][0]["path"] = json!("C:\\Windows\\System32\\config\\SAM");
        assert_eq!(classify(&op).risk, "critical");
    }
    #[test]
    fn changed_object_identity_and_opaque_effects_are_rejected() {
        for (pointer, value) in [
            ("/targets/0/content_digest", json!("b".repeat(64))),
            ("/targets/0/path", json!("D:\\GuardLab\\other.txt")),
            ("/working_directory/file_id", json!("other")),
            ("/requestor_principal/process_instance/pid", json!(2222)),
            ("/command", json!("echo harmless & del *")),
            ("/arguments/max_bytes", json!(4097)),
        ] {
            let mut op = operation();
            let scope = PreparedScope::register(&op, 1).unwrap();
            *op.pointer_mut(pointer).unwrap() = value;
            assert!(
                !scope.classify(&serde_json::to_vec(&op).unwrap()).eligible(),
                "{pointer}"
            );
        }
    }
    #[test]
    fn all_snapshot_fields_bind_the_decision_and_duplicate_json_fails() {
        let op = operation();
        let scope = PreparedScope::register(&op, 1).unwrap();
        let old = scope.classify(&serde_json::to_vec(&op).unwrap());
        let mut changed = op;
        changed["provider_digest"] = json!("b".repeat(64));
        let new = scope.classify(&serde_json::to_vec(&changed).unwrap());
        assert_ne!(old.digest, new.digest);
        assert!(!scope.classify(br#"{"x":1,"x":2}"#).eligible());
    }
}
