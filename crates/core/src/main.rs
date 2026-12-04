use agentguard_protocol::{
    ProtocolError, Result,
    ingress::{Role, Session},
    parse::parse_json,
    schema::Schemas,
};
use serde_json::json;
use std::sync::Arc;

#[cfg(windows)]
async fn serve(name: &str, expected_client_hash: &str) -> Result<()> {
    use agentguard_core::{ipc, windows};
    let schemas = Arc::new(Schemas::new()?);
    let current = windows::Identity::capture(std::process::id())?;
    let pipe = windows::create_pipe(name, &current)?;
    tokio::time::timeout(ipc::DEADLINE, pipe.connect())
        .await
        .map_err(|_| ProtocolError::new("connect_timeout", "等待合成客户端超时。"))?
        .map_err(|_| ProtocolError::new("connect_failed", "合成连接失败。"))?;
    let pid = windows::client_pid(&pipe)?;
    let peer = windows::Identity::capture(pid)?;
    if !current.same_principal(&peer) || peer.image_sha256 != expected_client_hash {
        return Err(ProtocolError::new(
            "peer_mismatch",
            "连接进程与允许的合成客户端不一致，已拒绝连接。",
        ));
    }
    let challenge = windows::challenge()?;
    let mut session = Session::new(Role::Adapter, challenge.clone(), schemas);
    // Splitting the pipe permits bounded read/write without creating an execution channel.
    let (mut reader, mut writer) = tokio::io::split(pipe);
    ipc::write_json(
        &mut writer,
        &json!({"kind":"synthetic_hello","major":2,"minor":0,"challenge":challenge}),
    )
    .await?;
    loop {
        let bytes = match ipc::read_frame(&mut reader).await {
            Ok(bytes) => bytes,
            Err(error) if error.code == "ipc_closed" => return Ok(()),
            Err(error) => return Err(error),
        };
        peer.revalidate()?;
        let result = session.accept(&bytes);
        let response = match &result {
            Ok(value) => json!({"ok":true,"result":value,"error":null}),
            Err(error) => json!({"ok":false,"result":null,"error":error}),
        };
        ipc::write_json(&mut writer, &response).await?;
        if result.is_err() {
            return Ok(());
        }
    }
}

async fn run() -> Result<()> {
    let args: Vec<_> = std::env::args().collect();
    match args.get(1).map(String::as_str) {
        #[cfg(windows)]
        Some("completion-core")
            if (args.len() == 5 || args.len() == 6) && args[2] == "--session" =>
        {
            let test_control = args.len() == 5 && args[4] == "--test-control";
            let ui_image = if args.len() == 6 && args[4] == "--ui-image" {
                Some(std::path::Path::new(&args[5]))
            } else {
                None
            };
            agentguard_core::completion::control::serve(
                std::path::Path::new(&args[3]),
                ui_image,
                test_control,
            )
            .await
        }
        #[cfg(windows)]
        Some("completion-client")
            if args.len() == 6 && args[2] == "--session" && args[4] == "--request" =>
        {
            let value = agentguard_core::completion::control::request(
                std::path::Path::new(&args[3]),
                parse_json(args[5].as_bytes())?,
            )
            .await?;
            println!("{value}");
            Ok(())
        }
        #[cfg(windows)]
        Some("completion-protocol-probe")
            if args.len() == 6 && args[2] == "--session" && args[4] == "--mode" =>
        {
            let value = agentguard_core::completion::control::invalid_probe(
                std::path::Path::new(&args[3]),
                &args[5],
            )
            .await?;
            println!("{value}");
            Ok(())
        }
        #[cfg(windows)]
        Some("completion-peer-probe") if args.len() == 4 && args[2] == "--session" => {
            let value =
                agentguard_core::completion::peer_probe::run(std::path::Path::new(&args[3]))
                    .await?;
            println!("{value}");
            Ok(())
        }
        #[cfg(windows)]
        Some("completion-peer-probe-child") if args.len() == 6 => {
            let parent = args[4]
                .parse()
                .map_err(|_| ProtocolError::new("parent", "父进程无效。"))?;
            agentguard_core::completion::peer_probe::child(
                std::path::Path::new(&args[2]),
                &args[3],
                parent,
                &args[5],
            )
            .await
        }
        #[cfg(windows)]
        Some("completion-broker") if args.len() == 8 => {
            let parent = args[3]
                .parse()
                .map_err(|_| ProtocolError::new("parent", "父进程无效。"))?;
            let boot = uuid::Uuid::parse_str(&args[5])
                .map_err(|_| ProtocolError::new("boot", "启动域无效。"))?;
            agentguard_core::completion::execution::broker(
                &args[2],
                parent,
                std::path::Path::new(&args[4]),
                boot,
                &args[6],
                &args[7],
            )
            .await
        }
        #[cfg(windows)]
        Some("completion-worker") if args.len() == 6 => {
            let parent = args[3]
                .parse()
                .map_err(|_| ProtocolError::new("parent", "父进程无效。"))?;
            agentguard_core::completion::execution::worker(
                &args[2],
                parent,
                std::path::Path::new(&args[4]),
                &args[5],
            )
            .await
        }
        #[cfg(windows)]
        Some("completion-observer") if args.len() == 5 => {
            let parent = args[3]
                .parse()
                .map_err(|_| ProtocolError::new("parent", "父进程无效。"))?;
            agentguard_core::completion::execution::observer(
                &args[2],
                parent,
                std::path::Path::new(&args[4]),
            )
            .await
        }
        Some("validate") if args.len() == 4 => {
            use std::io::Read;
            let file = std::fs::File::open(&args[3])
                .map_err(|_| ProtocolError::new("input_file", "无法读取指定合成输入。"))?;
            let mut bytes = Vec::new();
            file.take(agentguard_protocol::parse::MAX_FRAME_BYTES as u64 + 1)
                .read_to_end(&mut bytes)
                .map_err(|_| ProtocolError::new("input_file", "无法读取指定合成输入。"))?;
            Schemas::new()?.validate(&args[2], &parse_json(&bytes)?)?;
            println!(
                "{}",
                json!({"status":"schema_valid","executed":false,"authorization_available":false})
            );
            Ok(())
        }
        #[cfg(windows)]
        Some("serve-synthetic") if args.len() == 4 => serve(&args[2], &args[3]).await,
        _ => Err(ProtocolError::new(
            "usage",
            "用法为validate <schema> <合成JSON路径>，或serve-synthetic <专用管道> <合成客户端SHA256>。",
        )),
    }
}

#[tokio::main(flavor = "current_thread")]
async fn main() {
    if let Err(error) = run().await {
        eprintln!("{}", serde_json::to_string(&error).unwrap());
        std::process::exit(1);
    }
}
