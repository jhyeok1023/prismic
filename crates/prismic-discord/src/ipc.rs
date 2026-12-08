//! Discord 클라이언트와 주고받는 로컬 RPC 프레임. 형식은 Discord RPC 문서를 따른다.
//! https://discord.com/developers/docs/topics/rpc

use std::io::{self, Read, Write};

use serde_json::{Value, json};

use crate::Activity;

const OP_HANDSHAKE: u32 = 0;
const OP_FRAME: u32 = 1;
const OP_CLOSE: u32 = 2;
const RPC_VERSION: u32 = 1;
/// 응답은 사용자 정보 정도라 수 KB다. 깨진 길이로 큰 버퍼를 잡지 않게 막는다.
const MAX_FRAME_BYTES: usize = 64 * 1024;
/// Discord는 details·state를 128자까지만 받는다.
const MAX_FIELD_CHARS: usize = 128;

#[derive(Debug)]
pub(crate) enum IpcError {
    Io(io::Error),
    /// 핸드셰이크를 거절했다. Application ID가 틀리면 이렇게 된다.
    Rejected(String),
    Malformed(&'static str),
}

impl std::fmt::Display for IpcError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Io(error) => write!(f, "{error}"),
            Self::Rejected(message) => write!(f, "handshake rejected: {message}"),
            Self::Malformed(what) => write!(f, "malformed frame: {what}"),
        }
    }
}

impl From<io::Error> for IpcError {
    fn from(error: io::Error) -> Self {
        Self::Io(error)
    }
}

pub(crate) struct Connection<S> {
    stream: S,
    nonce: u64,
}

impl<S: Read + Write> Connection<S> {
    pub(crate) fn handshake(mut stream: S, application_id: &str) -> Result<Self, IpcError> {
        write_frame(
            &mut stream,
            OP_HANDSHAKE,
            &handshake_payload(application_id),
        )?;
        let (op, body) = read_frame(&mut stream)?;
        match op {
            OP_FRAME => Ok(Self { stream, nonce: 0 }),
            OP_CLOSE => Err(IpcError::Rejected(
                body.get("message")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned(),
            )),
            _ => Err(IpcError::Malformed("unexpected handshake reply")),
        }
    }

    /// Discord가 명령을 거절하면(`evt: ERROR`) 연결은 살아 있으므로 `Ok`로 돌려주고 경고만 남긴다.
    pub(crate) fn set_activity(&mut self, activity: &Activity) -> Result<(), IpcError> {
        self.nonce += 1;
        let payload = set_activity_payload(activity, std::process::id(), self.nonce);
        write_frame(&mut self.stream, OP_FRAME, &payload)?;
        let (op, body) = read_frame(&mut self.stream)?;
        if op == OP_CLOSE {
            return Err(IpcError::Io(io::ErrorKind::ConnectionAborted.into()));
        }
        if body.get("evt").and_then(Value::as_str) == Some("ERROR") {
            log::warn!("discord rejected the activity: {}", body["data"]);
        }
        Ok(())
    }
}

fn handshake_payload(application_id: &str) -> Value {
    json!({ "v": RPC_VERSION, "client_id": application_id })
}

fn set_activity_payload(activity: &Activity, pid: u32, nonce: u64) -> Value {
    let mut fields = serde_json::Map::new();
    if let Some(details) = &activity.details {
        fields.insert("details".into(), truncated(details).into());
    }
    if let Some(state) = &activity.state {
        fields.insert("state".into(), truncated(state).into());
    }
    if let Some(start_unix_sec) = activity.start_unix_sec {
        fields.insert("timestamps".into(), json!({ "start": start_unix_sec }));
    }
    json!({
        "cmd": "SET_ACTIVITY",
        "args": { "pid": pid, "activity": fields },
        "nonce": nonce.to_string(),
    })
}

fn truncated(text: &str) -> String {
    text.chars().take(MAX_FIELD_CHARS).collect()
}

fn write_frame(writer: &mut impl Write, op: u32, payload: &Value) -> io::Result<()> {
    let body = payload.to_string();
    let len = u32::try_from(body.len()).map_err(|_| io::ErrorKind::InvalidInput)?;
    let mut frame = Vec::with_capacity(8 + body.len());
    frame.extend_from_slice(&op.to_le_bytes());
    frame.extend_from_slice(&len.to_le_bytes());
    frame.extend_from_slice(body.as_bytes());
    writer.write_all(&frame)?;
    writer.flush()
}

fn read_frame(reader: &mut impl Read) -> Result<(u32, Value), IpcError> {
    let mut header = [0u8; 8];
    reader.read_exact(&mut header)?;
    let [o0, o1, o2, o3, l0, l1, l2, l3] = header;
    let op = u32::from_le_bytes([o0, o1, o2, o3]);
    let len = u32::from_le_bytes([l0, l1, l2, l3]) as usize;
    if len > MAX_FRAME_BYTES {
        return Err(IpcError::Malformed("frame too long"));
    }
    let mut body = vec![0u8; len];
    reader.read_exact(&mut body)?;
    let value = serde_json::from_slice(&body).map_err(|_| IpcError::Malformed("invalid JSON"))?;
    Ok((op, value))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frame_round_trips() {
        let mut bytes = Vec::new();
        write_frame(&mut bytes, OP_FRAME, &json!({ "a": 1 })).unwrap();
        assert_eq!(&bytes[..4], &1u32.to_le_bytes());
        assert_eq!(&bytes[4..8], &7u32.to_le_bytes());
        let (op, value) = read_frame(&mut bytes.as_slice()).unwrap();
        assert_eq!((op, value), (OP_FRAME, json!({ "a": 1 })));
    }

    #[test]
    fn oversized_frame_is_rejected() {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(&OP_FRAME.to_le_bytes());
        bytes.extend_from_slice(&u32::MAX.to_le_bytes());
        assert!(matches!(
            read_frame(&mut bytes.as_slice()),
            Err(IpcError::Malformed(_))
        ));
    }

    #[test]
    fn handshake_payload_has_version_and_client_id() {
        assert_eq!(
            handshake_payload("123"),
            json!({ "v": 1, "client_id": "123" })
        );
    }

    #[test]
    fn set_activity_payload_omits_missing_fields() {
        let activity = Activity {
            details: None,
            state: None,
            start_unix_sec: None,
        };
        assert_eq!(
            set_activity_payload(&activity, 42, 7),
            json!({
                "cmd": "SET_ACTIVITY",
                "args": { "pid": 42, "activity": {} },
                "nonce": "7",
            })
        );
    }

    #[test]
    fn set_activity_payload_has_state_and_start_time() {
        let activity = Activity {
            details: Some("x".repeat(200)),
            state: Some("artist".into()),
            start_unix_sec: Some(1_700_000_000),
        };
        let payload = set_activity_payload(&activity, 1, 1);
        let fields = &payload["args"]["activity"];
        assert_eq!(fields["details"].as_str().unwrap().len(), MAX_FIELD_CHARS);
        assert_eq!(fields["state"], "artist");
        assert_eq!(fields["timestamps"]["start"], 1_700_000_000);
    }
}
