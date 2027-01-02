//! Process control carries commands, never an alternate filesystem implementation.
//! 进程控制仅传递命令，不实现另一套文件系统。
//! Test-only: requires test, sms-rustfs and rocksdb.
//! 仅供测试：要求 test、sms-rustfs 和 rocksdb。
use crate::{
    proto::sms::FsOpenMode,
    spearlet::{
        config::SpearletConfig,
        task_files::{ProjectFilesRuntime, TaskFilesClient},
    },
};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use serde_json::Value;
use std::{io, sync::Arc, time::Duration};
use tokio::{
    io::{AsyncBufRead, AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader},
    net::{TcpListener, TcpStream},
    process::{Child, Command},
};

pub(super) const CONTROL: &str = "SPEAR_FS_PROCESS_CONTROL";
const TASK: &str = "SPEAR_FS_PROCESS_TASK";
const OWNER: &str = "SPEAR_FS_PROCESS_OWNER";
const SMS: &str = "SPEAR_FS_PROCESS_SMS";
// Control frames contain small test commands/replies, not production file transfers.
// 控制帧只承载小型测试命令/回复，不承载生产文件传输。
pub(super) const MAX_CONTROL_FRAME_BYTES: usize = 64 * 1024;

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) enum Operation {
    Open(String, i32, Option<u64>),
    Write(String, u64, Vec<u8>),
    Close(String),
    Cancel,
    Exit,
}

#[derive(Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Reply {
    pub value: Option<Value>,
    pub code: Option<i32>,
}

impl Reply {
    pub fn success(self) -> Value {
        assert_eq!(self.code, None, "{self:?}");
        self.value.unwrap()
    }
}

/// Bound reception before parsing; the limit includes the newline frame delimiter.
/// 解析前限制接收大小；上限包含换行帧分隔符。
pub(super) async fn read_message<T: DeserializeOwned>(
    stream: &mut (impl AsyncBufRead + Unpin),
) -> io::Result<Option<T>> {
    let mut frame = Vec::new();
    // One extra byte distinguishes an oversized frame without waiting for EOF/newline.
    // 多读一个字节即可区分超长帧，不必等待 EOF 或换行。
    stream
        .take((MAX_CONTROL_FRAME_BYTES + 1) as u64)
        .read_until(b'\n', &mut frame)
        .await?;
    if frame.is_empty() {
        return Ok(None);
    }
    if frame.len() > MAX_CONTROL_FRAME_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Test control frame exceeds its size limit",
        ));
    }
    if frame.last() != Some(&b'\n') {
        return Err(io::Error::new(
            io::ErrorKind::UnexpectedEof,
            "Test control frame is incomplete",
        ));
    }
    serde_json::from_slice(&frame)
        .map(Some)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
}

pub(super) struct TestWorkerProcess {
    child: Child,
    stream: BufReader<TcpStream>,
}

impl TestWorkerProcess {
    pub async fn spawn(test: &str, sms: &str, task: &str, owner: &str) -> Self {
        let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
        let child = Command::new(std::env::current_exe().unwrap())
            .args(["--exact", test, "--ignored", "--nocapture"])
            .env(CONTROL, listener.local_addr().unwrap().to_string())
            .env(SMS, sms)
            .env(TASK, task)
            .env(OWNER, owner)
            .kill_on_drop(true)
            .spawn()
            .unwrap();
        let (stream, _) = tokio::time::timeout(Duration::from_secs(10), listener.accept())
            .await
            .expect("TestWorkerProcess did not connect")
            .unwrap();
        Self {
            child,
            stream: BufReader::new(stream),
        }
    }

    pub async fn call(&mut self, operation: Operation) -> Reply {
        tokio::time::timeout(Duration::from_secs(20), async {
            let mut bytes = serde_json::to_vec(&operation).unwrap();
            bytes.push(b'\n');
            self.stream.get_mut().write_all(&bytes).await.unwrap();
            read_message(&mut self.stream)
                .await
                .expect("Invalid test control reply")
                .expect("TestWorkerProcess closed before replying")
        })
        .await
        .expect("TestWorkerProcess operation timed out")
    }

    pub async fn open(&mut self, path: &str, mode: FsOpenMode, expected: Option<u64>) -> String {
        self.call(Operation::Open(path.into(), mode as i32, expected))
            .await
            .success()["handle_id"]
            .as_str()
            .unwrap()
            .to_owned()
    }

    pub async fn write(&mut self, id: &str, offset: u64, bytes: &[u8]) {
        let value = self
            .call(Operation::Write(id.into(), offset, bytes.into()))
            .await
            .success();
        assert_eq!(value["next_offset"], offset + bytes.len() as u64);
    }

    /// Exit deliberately bypasses runtime Drop, as an abruptly lost process would.
    /// 主动退出绕过 runtime 析构，模拟进程突然丢失。
    pub async fn crash(mut self) {
        let mut bytes = serde_json::to_vec(&Operation::Exit).unwrap();
        bytes.push(b'\n');
        self.stream.get_mut().write_all(&bytes).await.unwrap();
        let status = tokio::time::timeout(Duration::from_secs(5), self.child.wait())
            .await
            .unwrap()
            .unwrap();
        assert_eq!(status.code(), Some(73));
    }
}

pub(super) async fn worker(address: &str) {
    let config = SpearletConfig {
        sms_grpc_addr: std::env::var(SMS).unwrap(),
        ..Default::default()
    };
    let runtime = Arc::new(ProjectFilesRuntime::new(16, 4));
    let client = TaskFilesClient::new(
        Some(&config),
        Some(&std::env::var(TASK).unwrap()),
        Some(&std::env::var(OWNER).unwrap()),
        runtime,
    )
    .unwrap();
    let mut stream = BufReader::new(TcpStream::connect(address).await.unwrap());
    while let Some(operation) = read_message(&mut stream)
        .await
        .expect("Invalid test control command")
    {
        let result = execute(&client, operation).await;
        let reply = match result {
            Ok(value) => Reply {
                value: Some(value),
                code: None,
            },
            Err(status) => Reply {
                value: None,
                code: Some(status.code() as i32),
            },
        };
        let mut bytes = serde_json::to_vec(&reply).unwrap();
        bytes.push(b'\n');
        stream.get_mut().write_all(&bytes).await.unwrap();
    }
}

async fn execute(client: &TaskFilesClient, operation: Operation) -> Result<Value, tonic::Status> {
    Ok(match operation {
        Operation::Open(path, mode, expected) => serde_json::to_value(
            client
                .open(&path, FsOpenMode::try_from(mode).unwrap(), expected)
                .await?,
        )
        .unwrap(),
        Operation::Write(id, offset, bytes) => {
            serde_json::to_value(client.write(&id, offset, bytes).await?).unwrap()
        }
        Operation::Close(id) => serde_json::to_value(client.close(&id, 10).await?).unwrap(),
        Operation::Cancel => {
            client.abort_owner().await?;
            Value::Bool(true)
        }
        Operation::Exit => std::process::exit(73),
    })
}
