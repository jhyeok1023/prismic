#![forbid(unsafe_code)]

//! Discord Rich Presence. 로컬 Discord 클라이언트에 IPC로 지금 상태를 알린다.

mod ipc;
mod transport;

use std::io::{Read, Write};
use std::sync::mpsc::{self, Receiver, RecvTimeoutError, Sender};
use std::time::{Duration, Instant};

use ipc::{Connection, IpcError};

/// Discord가 꺼져 있거나 연결이 끊겼을 때 다시 연결을 시도하는 간격.
const RECONNECT_INTERVAL: Duration = Duration::from_secs(15);

/// Discord 상태 표시줄에 보일 내용. 모두 `None`이면 애플리케이션 이름만 보인다.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Activity {
    /// 첫 줄. 128자를 넘으면 잘린다.
    pub details: Option<String>,
    /// 둘째 줄. 128자를 넘으면 잘린다.
    pub state: Option<String>,
    /// 경과 시간을 보일 기준 시각(Unix 초).
    pub start_unix_sec: Option<i64>,
}

/// 연결과 재연결은 워커 스레드가 맡으므로 호출자는 막히지 않는다.
/// 값을 버리면 워커가 연결을 닫고, Discord가 상태를 지운다.
pub struct DiscordPresence {
    sender: Sender<Activity>,
}

impl DiscordPresence {
    /// `application_id`는 Discord Developer Portal의 애플리케이션 ID다.
    /// 스레드를 만들지 못하면 경고를 남기고 아무것도 보내지 않는 값을 돌려준다.
    pub fn start(application_id: &'static str) -> Self {
        let (sender, receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name("discord-presence".into())
            .spawn(move || run(application_id, &receiver, transport::connect));
        // 끝낼 때 join하지 않는다. Discord가 응답하지 않으면 워커가 소켓 읽기·쓰기 타임아웃(transport.rs의
        // `IO_TIMEOUT`, 5초)까지 막혀 있어서, join하면 게임 종료가 그만큼 늦어진다. 프로세스가 끝나면 OS가 연결을 닫는다.
        if let Err(error) = spawned {
            log::warn!("failed to start the discord presence thread: {error}");
        }
        Self { sender }
    }

    /// 지금 연결돼 있지 않으면 마지막 값만 기억해 두었다가 연결되면 보낸다.
    pub fn set(&self, activity: Activity) {
        // 워커가 없으면 보낼 곳이 없을 뿐이다.
        let _ = self.sender.send(activity);
    }
}

fn run<S, C>(application_id: &str, receiver: &Receiver<Activity>, mut connect: C)
where
    S: Read + Write,
    C: FnMut() -> std::io::Result<S>,
{
    let mut latest: Option<Activity> = None;
    let mut connection: Option<Connection<S>> = None;
    let mut next_attempt = Instant::now();
    let mut rejection_logged = false;
    loop {
        if connection.is_none() && Instant::now() >= next_attempt {
            match connect()
                .map_err(IpcError::from)
                .and_then(|stream| Connection::handshake(stream, application_id))
            {
                Ok(mut connected) => {
                    log::info!("connected to discord");
                    if let Some(activity) = &latest {
                        send(&mut connected, activity, &mut next_attempt);
                    }
                    connection = Some(connected);
                }
                Err(IpcError::Rejected(message)) if !rejection_logged => {
                    log::warn!("discord rejected application id {application_id}: {message}");
                    rejection_logged = true;
                    next_attempt = Instant::now() + RECONNECT_INTERVAL;
                }
                Err(error) => {
                    log::debug!("discord is not reachable: {error}");
                    next_attempt = Instant::now() + RECONNECT_INTERVAL;
                }
            }
        }
        let received = if connection.is_some() {
            receiver.recv().map_err(|_| RecvTimeoutError::Disconnected)
        } else {
            receiver.recv_timeout(next_attempt.saturating_duration_since(Instant::now()))
        };
        match received {
            Ok(activity) => {
                if let Some(connected) = &mut connection
                    && !send(connected, &activity, &mut next_attempt)
                {
                    connection = None;
                }
                latest = Some(activity);
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return,
        }
    }
}

/// 연결이 끊겼으면 거짓을 돌려주고 다음 재연결 시각을 정한다.
fn send<S: Read + Write>(
    connection: &mut Connection<S>,
    activity: &Activity,
    next_attempt: &mut Instant,
) -> bool {
    match connection.set_activity(activity) {
        Ok(()) => true,
        Err(error) => {
            log::info!("lost the discord connection: {error}");
            *next_attempt = Instant::now() + RECONNECT_INTERVAL;
            false
        }
    }
}

#[cfg(all(test, unix))]
mod tests {
    use std::io::{Read, Write};
    use std::os::unix::net::UnixStream;

    use serde_json::{Value, json};

    use super::*;

    fn read_frame(stream: &mut UnixStream) -> (u32, Value) {
        let mut header = [0u8; 8];
        stream.read_exact(&mut header).unwrap();
        let op = u32::from_le_bytes(header[..4].try_into().unwrap());
        let len = u32::from_le_bytes(header[4..].try_into().unwrap()) as usize;
        let mut body = vec![0u8; len];
        stream.read_exact(&mut body).unwrap();
        (op, serde_json::from_slice(&body).unwrap())
    }

    fn write_frame(stream: &mut UnixStream, op: u32, value: &Value) {
        let body = value.to_string();
        stream.write_all(&op.to_le_bytes()).unwrap();
        stream
            .write_all(&u32::try_from(body.len()).unwrap().to_le_bytes())
            .unwrap();
        stream.write_all(body.as_bytes()).unwrap();
    }

    #[test]
    fn activity_set_before_connecting_is_sent_after_the_handshake() {
        let (client, mut server) = UnixStream::pair().unwrap();
        let (sender, receiver) = mpsc::channel();
        sender
            .send(Activity {
                details: None,
                state: None,
                start_unix_sec: None,
            })
            .unwrap();
        let mut client = Some(client);
        let worker = std::thread::spawn(move || {
            run("123", &receiver, || {
                client
                    .take()
                    .ok_or_else(|| std::io::ErrorKind::NotFound.into())
            });
        });

        let (op, handshake) = read_frame(&mut server);
        assert_eq!((op, handshake), (0, json!({ "v": 1, "client_id": "123" })));
        write_frame(
            &mut server,
            1,
            &json!({ "cmd": "DISPATCH", "evt": "READY" }),
        );

        let (op, command) = read_frame(&mut server);
        assert_eq!(op, 1);
        assert_eq!(command["cmd"], "SET_ACTIVITY");
        assert_eq!(command["args"]["activity"], json!({}));
        write_frame(
            &mut server,
            1,
            &json!({ "cmd": "SET_ACTIVITY", "evt": null }),
        );

        sender
            .send(Activity {
                details: Some("제목".into()),
                state: Some("아티스트".into()),
                start_unix_sec: Some(10),
            })
            .unwrap();
        let (_, command) = read_frame(&mut server);
        assert_eq!(command["args"]["activity"]["state"], "아티스트");
        assert_eq!(command["args"]["activity"]["timestamps"]["start"], 10);
        write_frame(
            &mut server,
            1,
            &json!({ "cmd": "SET_ACTIVITY", "evt": null }),
        );

        drop(sender);
        worker.join().unwrap();
    }
}
