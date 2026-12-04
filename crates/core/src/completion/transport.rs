use super::{checked, error};
use crate::{ipc, windows};
use agentguard_protocol::Result;
use serde_json::{Value, json};
use std::sync::Once;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt, AsyncWriteExt};
use tokio::net::windows::named_pipe::{ClientOptions, NamedPipeClient, NamedPipeServer};
use uuid::Uuid;

pub fn pipe_name() -> String {
    format!(r"\\.\pipe\AgentGuard.Synthetic.{}", Uuid::new_v4())
}

// The human approval lease is longer than an ordinary frame exchange. Only this
// closed fixture protocol opts into the longer bounded wait; legacy IPC stays 5s.
async fn read_wait<R: AsyncRead + Unpin>(reader: &mut R, wait: Duration) -> Result<Value> {
    checked(
        tokio::time::timeout(wait, async {
            let mut header = [0; 4];
            checked(reader.read_exact(&mut header).await, "ipc_closed")?;
            let count = u32::from_be_bytes(header) as usize;
            if count == 0 || count > agentguard_protocol::parse::MAX_FRAME_BYTES {
                return Err(error("frame_limit"));
            }
            let mut bytes = vec![0; count];
            checked(reader.read_exact(&mut bytes).await, "ipc_truncated")?;
            agentguard_protocol::parse::parse_json(&bytes)
        })
        .await,
        "ipc_timeout",
    )?
}

pub struct Listener {
    pub name: String,
    pipe: NamedPipeServer,
}
impl Listener {
    pub fn new() -> Result<Self> {
        let name = pipe_name();
        let own = windows::Identity::capture(std::process::id())?;
        Ok(Self {
            name: name.clone(),
            pipe: windows::create_pipe(&name, &own)?,
        })
    }
    pub async fn accept(mut self, pid: u32, role: &str) -> Result<ServerChannel> {
        checked(
            checked(
                tokio::time::timeout(Duration::from_secs(8), self.pipe.connect()).await,
                "connect_timeout",
            )?,
            "connect",
        )?;
        let own = windows::Identity::capture(std::process::id())?;
        let actual = windows::client_pid(&self.pipe)?;
        let peer = windows::Identity::capture(actual)?;
        if actual != pid || !own.same_principal(&peer) || peer.image_sha256 != own.image_sha256 {
            return Err(error("peer_mismatch"));
        }
        let challenge = windows::challenge()?;
        ipc::write_json(
            &mut self.pipe,
            &json!({"challenge":challenge,"role":role,"pid":std::process::id()}),
        )
        .await?;
        Ok(ServerChannel {
            pipe: self.pipe,
            peer,
            challenge,
            sequence: 0,
            role: role.to_owned(),
        })
    }

    pub async fn control_accept(&mut self) -> Result<Option<ServerChannel>> {
        match tokio::time::timeout(Duration::from_millis(100), self.pipe.connect()).await {
            Err(_) => return Ok(None),
            Ok(result) => checked(result, "connect")?,
        }
        let own = windows::Identity::capture(std::process::id())?;
        let peer = windows::Identity::capture(windows::client_pid(&self.pipe)?)?;
        if !own.same_principal(&peer) || own.image_sha256 != peer.image_sha256 {
            let _ = self.pipe.disconnect();
            return Err(error("peer_mismatch"));
        }
        let replacement = Self::new()?;
        let connected = std::mem::replace(self, replacement);
        let mut pipe = connected.pipe;
        let challenge = windows::challenge()?;
        ipc::write_json(
            &mut pipe,
            &json!({"challenge":challenge,"role":"ui","pid":std::process::id()}),
        )
        .await?;
        Ok(Some(ServerChannel {
            pipe,
            peer,
            challenge,
            sequence: 0,
            role: "ui".into(),
        }))
    }
}
pub struct ServerChannel {
    pipe: NamedPipeServer,
    pub peer: windows::Identity,
    challenge: String,
    sequence: u64,
    role: String,
}
impl ServerChannel {
    pub fn approval_context(&self, parent: Option<&windows::Identity>) -> Result<(Uuid, Uuid)> {
        use sha2::{Digest, Sha256};
        fn derived(bytes: &[u8]) -> Uuid {
            let digest = Sha256::digest(bytes);
            let mut id = [0; 16];
            id.copy_from_slice(&digest[..16]);
            id[6] = (id[6] & 0x0f) | 0x50;
            id[8] = (id[8] & 0x3f) | 0x80;
            Uuid::from_bytes(id)
        }
        let actor = checked(
            serde_json::to_vec(&json!({"domain":"AgentGuard/UI-actor/v1",
            "bridge":self.peer.evidence(),"ui_parent":parent.map(windows::Identity::evidence)})),
            "ui_context",
        )?;
        let challenge = format!("AgentGuard/UI-channel/v1:{}", self.challenge);
        Ok((derived(&actor), derived(challenge.as_bytes())))
    }
    pub fn recycle(self, name: String) -> Result<Listener> {
        checked(self.pipe.disconnect(), "disconnect")?;
        Ok(Listener {
            name,
            pipe: self.pipe,
        })
    }
    pub async fn receive(&mut self) -> Result<Value> {
        self.peer.revalidate()?;
        let request = read_wait(&mut self.pipe, Duration::from_secs(15)).await?;
        if request.as_object().is_none_or(|o| o.len() != 4)
            || request["challenge"] != self.challenge
            || request["role"] != self.role
            || request["sequence"].as_u64() != Some(self.sequence + 1)
            || self.sequence >= 128
        {
            return Err(error("connection_binding"));
        }
        self.sequence += 1;
        self.peer.revalidate()?;
        Ok(request["body"].clone())
    }
    pub async fn send(&mut self, body: &Value) -> Result<()> {
        self.peer.revalidate()?;
        ipc::write_json(
            &mut self.pipe,
            &json!({"sequence":self.sequence,"body":body}),
        )
        .await
    }
}
pub struct ClientChannel {
    pipe: NamedPipeClient,
    peer: windows::Identity,
    challenge: String,
    sequence: u64,
    role: String,
}
impl ClientChannel {
    pub async fn invalid_probe(&mut self, mode: &str) -> Result<Value> {
        let mut request = json!({"challenge":self.challenge,"role":self.role,"sequence":1,"body":{"op":"status"}});
        match mode {
            "role" => request["role"] = json!("adapter"),
            "sequence" => request["sequence"] = json!(2),
            "challenge" => request["challenge"] = json!("invalid"),
            "extra" => request["extra"] = json!(true),
            "duplicate-key" | "oversize" => {}
            _ => return Err(error("probe_mode")),
        }
        let bytes = if mode == "duplicate-key" {
            format!("{{\"challenge\":\"{}\",\"role\":\"ui\",\"sequence\":1,\"body\":{{\"op\":\"status\",\"op\":\"approve\"}}}}",self.challenge).into_bytes()
        } else {
            checked(serde_json::to_vec(&request), "probe_json")?
        };
        let count = if mode == "oversize" {
            agentguard_protocol::parse::MAX_FRAME_BYTES as u32 + 1
        } else {
            bytes.len() as u32
        };
        checked(
            self.pipe.write_all(&count.to_be_bytes()).await,
            "probe_write",
        )?;
        if mode != "oversize" {
            checked(self.pipe.write_all(&bytes).await, "probe_write")?;
        }
        let result = read_wait(&mut self.pipe, Duration::from_secs(15)).await?;
        self.sequence = 0;
        let _ = self.acknowledge().await;
        Ok(result["body"].clone())
    }
    pub async fn acknowledge(&mut self) -> Result<()> {
        self.sequence += 1;
        ipc::write_json(
            &mut self.pipe,
            &json!({"challenge":self.challenge,"role":self.role,"sequence":self.sequence,
            "body":{"receipt":true}}),
        )
        .await
    }
    pub async fn connect(name: &str, parent: u32, role: &str) -> Result<Self> {
        windows::validate_pipe_name(name)?;
        let deadline = tokio::time::Instant::now() + Duration::from_secs(8);
        let pipe = loop {
            match ClientOptions::new().open(name) {
                Ok(p) => break p,
                Err(_) if tokio::time::Instant::now() < deadline => {
                    tokio::time::sleep(Duration::from_millis(15)).await
                }
                Err(_) => return Err(error("connect")),
            }
        };
        Self::authenticate(pipe, parent, role, false).await
    }
    /// A control endpoint is retired after one accepted connection. Its caller
    /// must reread the manifest after a failed open, not wait on that old name.
    pub async fn connect_once(name: &str, parent: u32, role: &str) -> Result<Self> {
        windows::validate_pipe_name(name)?;
        let pipe = checked(ClientOptions::new().open(name), "connect")?;
        Self::authenticate(pipe, parent, role, true).await
    }
    async fn authenticate(
        mut pipe: NamedPipeClient,
        parent: u32,
        role: &str,
        diagnose_server_identity: bool,
    ) -> Result<Self> {
        let own = windows::Identity::capture(std::process::id())?;
        let actual = windows::server_pid(&pipe)?;
        let peer = windows::Identity::capture(actual)?;
        if actual != parent || !own.same_principal(&peer) || own.image_sha256 != peer.image_sha256 {
            if diagnose_server_identity {
                // One fixed-schema event per process, even if control retries.
                // No identifiers, paths, hashes or token values are serialized.
                static IDENTITY_DIAGNOSTIC: Once = Once::new();
                IDENTITY_DIAGNOSTIC.call_once(|| {
                    eprintln!(
                        "server_identity_mismatch:{}",
                        json!({
                            "expected_server_pid_matches": actual == parent,
                            "principal_matches": own.same_principal(&peer),
                            "image_sha256_matches": own.image_sha256 == peer.image_sha256,
                            "principal_fields": own.principal_match_diagnostics(&peer),
                            "privilege_luid_set_matches": own.privilege_luid_set_matches(&peer),
                        })
                    );
                });
            }
            return Err(error("server_identity"));
        }
        let hello = ipc::read_json(&mut pipe).await?;
        if hello["role"] != role || hello["pid"].as_u64() != Some(u64::from(parent)) {
            return Err(error("server_hello"));
        }
        let challenge = hello["challenge"]
            .as_str()
            .ok_or_else(|| error("challenge"))?
            .to_owned();
        Ok(Self {
            pipe,
            peer,
            challenge,
            sequence: 0,
            role: role.to_owned(),
        })
    }
    pub async fn request(&mut self, body: Value) -> Result<Value> {
        self.request_wait(body, Duration::from_secs(15)).await
    }
    pub async fn request_wait(&mut self, body: Value, wait: Duration) -> Result<Value> {
        self.peer.revalidate()?;
        self.sequence += 1;
        ipc::write_json(&mut self.pipe,&json!({"challenge":self.challenge,"role":self.role,"sequence":self.sequence,"body":body})).await?;
        let reply = read_wait(&mut self.pipe, wait).await?;
        if reply["sequence"].as_u64() != Some(self.sequence) {
            return Err(error("reply_sequence"));
        }
        self.peer.revalidate()?;
        Ok(reply["body"].clone())
    }
}
