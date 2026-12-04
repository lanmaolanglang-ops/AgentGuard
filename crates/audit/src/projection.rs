use crate::{Error, Result};
use agentguard_protocol::{crypto, schema::Schemas};
use serde::{Deserialize, Serialize};
use serde_json::{Value, json};

pub const EXPLANATION_VERSION: &str = "zh-audit-1";

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct Explanation {
    pub version: String,
    pub verified_facts: Vec<String>,
    pub agent_reason: Vec<String>,
    pub inference: Vec<String>,
    pub unknown: Vec<String>,
}

/// A conservative projection, not a secret detector or an execution snapshot.
/// All free-form command, argument, path, principal and diagnostic input is removed.
pub fn redact_event(event: &Value) -> Result<Value> {
    let schemas = Schemas::new().map_err(|_| Error::InvalidEvent)?;
    redact_with(&schemas, event)
}

pub(crate) fn redact_with(schemas: &Schemas, event: &Value) -> Result<Value> {
    crypto::typed_encode(event).map_err(|_| Error::InvalidEvent)?;
    schemas
        .validate("event-v2", event)
        .map_err(|_| Error::InvalidEvent)?;
    // This P1-A implementation never creates or persists unsupported certificates.
    let caps = &event["capabilities"];
    if caps["level"] != "L0"
        || caps["certificate"] != Value::Null
        || [
            "telemetry_verified",
            "pre_execution_block_verified",
            "parameter_binding_verified",
            "single_use_grant_verified",
            "os_isolation_verified",
        ]
        .iter()
        .any(|flag| caps[*flag] != false)
    {
        return Err(Error::InvalidEvent);
    }
    let mut out = event.clone();
    for field in [
        "agent_version",
        "subagent_id",
        "provider_id",
        "command",
        "arguments",
        "working_directory",
    ] {
        out[field] = Value::Null;
    }
    let tool = event["tool_name"].as_str().filter(|s| {
        matches!(
            *s,
            "file.read.v1"
                | "file.read"
                | "file.write"
                | "file.delete"
                | "read_file"
                | "write_file"
                | "edit_file"
                | "Read"
                | "Bash"
                | "bash"
                | "powershell"
                | "shell"
                | "network.request"
        )
    });
    out["tool_name"] = tool.map_or(Value::Null, |s| json!(s));
    for target in out["target_paths"]
        .as_array_mut()
        .ok_or(Error::InvalidEvent)?
    {
        target["path"] = json!("[已脱敏目标]");
    }
    for network in out["network_requests"]
        .as_array_mut()
        .ok_or(Error::InvalidEvent)?
    {
        for field in ["host", "destination_ip", "resolver_id"] {
            network[field] = Value::Null;
        }
        network["dns_answers"] = json!([]);
        network["redirect_chain"] = json!([]);
        network["proxy"]["proxy_id"] = Value::Null;
    }
    out["principal_snapshot"] = json!({"status":"unknown", "reported":null, "os_verified":null, "verifier_instance":null, "verified_at":null});
    out["source"]["source_event_id"] = out["event_id"].clone();
    if let Some(grant) = out["grant"].as_object_mut() {
        grant.insert("reason".into(), json!("授权状态记录；原始说明未保留"));
        if grant["key_id"] != Value::Null {
            grant.insert("key_id".into(), json!("redacted-key-id"));
        }
    }
    for evidence in out["evidence"].as_array_mut().ok_or(Error::InvalidEvent)? {
        evidence["description"] = json!(match evidence["kind"].as_str() {
            Some("independent_effect") => "调用方登记了独立结果证据，具体范围以证据记录为准",
            Some("authenticated_source") => "已登记来源认证信息，不代表独立确认操作副作用",
            Some("os_boundary") => "调用方登记了边界证据，未据此提升本产品保护能力",
            Some("claimed") => "来源自报信息，尚不构成独立结果核验",
            _ => "证据未知",
        });
    }
    out["missing_fields"] = json!([
        "principal_snapshot.redacted",
        "command.redacted",
        "arguments.redacted",
        "network_requests.redacted"
    ]);
    out["redaction"] = json!({"profile":"audit-safe-v2", "raw_retained":false,
        "fields":["agent_version","subagent_id","provider_id","tool_name","command","arguments","working_directory","target_paths.path","network_requests","principal_snapshot","source.source_event_id","grant.reason","grant.key_id","evidence.description","missing_fields","extensions"]});
    out["extensions"] = json!({"diagnostic.explanation_version":EXPLANATION_VERSION});
    schemas
        .validate("event-v2", &out)
        .map_err(|_| Error::InvalidEvent)?;
    Ok(out)
}

pub fn explain_event(event: &Value) -> Result<Explanation> {
    let safe = redact_event(event)?;
    explain_safe(&safe)
}

pub(crate) fn explain_safe(event: &Value) -> Result<Explanation> {
    if event["extensions"]["diagnostic.explanation_version"] != EXPLANATION_VERSION {
        return Err(Error::Integrity);
    }
    let kind = event["event_type"].as_str().ok_or(Error::InvalidEvent)?;
    let state = event["execution_state"]
        .as_str()
        .ok_or(Error::InvalidEvent)?;
    let risk = match event["risk_level"].as_str() {
        Some("low") => "低风险",
        Some("medium") => "中风险",
        Some("high") => "高风险",
        Some("critical") => "极高风险",
        _ => "风险未知",
    };
    let mut facts = vec!["规范化事件已记录；回放仅展示历史，不执行操作或复用批准。".into()];
    facts.push(format!(
        "记录类型：{kind}；执行状态：{state}；已登记风险：{risk}。"
    ));
    if event["policy_decision"] == "deny" {
        facts.push("策略记录为拒绝；是否在真实入口阻止仍需该入口的独立证据。".into());
    }
    if !event["grant"].is_null() {
        facts.push(format!(
            "授权状态：{}；授权状态与工具执行结果分别记录。",
            event["grant"]["state"].as_str().unwrap_or("unknown")
        ));
    }
    let mut inference = Vec::new();
    match event["tool_name"].as_str() {
        Some("file.delete") => inference
            .push("删除可能不可恢复；文件数量和恢复副本未经独立核对，不能承诺可撤销。".into()),
        Some("Bash" | "bash" | "powershell" | "shell") => inference
            .push("Shell 可能包含多个操作；已省略原始命令，不能由程序名推断实际影响。".into()),
        Some("file.read.v1" | "file.read" | "read_file" | "Read") => {
            inference.push("记录描述读取请求；读取是否完成及内容均不由工具名称推断。".into())
        }
        _ => inference.push("只能解释已登记的结构化类别，无法确定完整副作用。".into()),
    }
    let mut unknown = vec![
        "原始命令、参数、路径和 Agent 理由正文未保存。".into(),
        "本回放没有执行权，也不提供真实系统隔离证明。".into(),
    ];
    if matches!(
        kind,
        "connection.lost" | "agent.crashed" | "hook.timeout" | "session.ended"
    ) {
        unknown.push("会话结束或连接中断不能证明后台操作已停止；未核验结果继续未知。".into());
    }
    let independent = event["evidence"]
        .as_array()
        .is_some_and(|a| a.iter().any(|e| e["kind"] == "independent_effect"));
    if matches!(state, "succeeded" | "failed" | "cancelled") && !independent {
        unknown.push("结果来自来源记录，未提供独立副作用证据。".into());
    }
    Ok(Explanation {
        version: EXPLANATION_VERSION.into(),
        verified_facts: facts,
        agent_reason: vec!["Agent 理由正文未保留；该栏不参与授权。".into()],
        inference,
        unknown,
    })
}
