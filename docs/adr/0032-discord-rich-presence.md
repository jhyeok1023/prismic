# 0032. Discord Rich Presence는 자체 IPC 크레이트로 보내고 런처에서 끈다

- 상태: 채택
- 날짜: 2026-12-08

## 배경

게임에서 지금 보는 화면과 플레이 중인 곡을 Discord 상태에 띄우려고 한다. 이 기능은 런처에서 끌 수 있어야 한다. Discord 클라이언트는 로컬 IPC를 연다. Linux에서는 `discord-ipc-N` Unix 소켓이고, Windows에서는 `\\.\pipe\discord-ipc-N` named pipe다. 메시지는 `op`, `len`, JSON 프레임이다(https://discord.com/developers/docs/topics/rpc).

검토한 선택지:

| 선택지 | 판단 |
|---|---|
| `discord-rich-presence` 크레이트 | 코드가 짧다. 대신 `uuid` 같은 의존성이 따라오고 API가 그 크레이트에 묶인다 |
| 새 크레이트 `prismic-discord`에서 직접 구현 | 사용자가 골랐다. 프레임은 핸드셰이크와 SET_ACTIVITY 둘뿐이라 짧다. 새 외부 의존성은 `serde_json` 하나다 |

## 결정

- `prismic-discord`(`#![forbid(unsafe_code)]`)가 워커 스레드 하나에서 연결과 전송을 맡는다. 게임은 `DiscordPresence::set`으로 채널에 보내기만 하므로 막히지 않는다.
- 연결이 없으면 15초마다 다시 연결하고, 마지막 상태를 기억해 두었다가 연결되면 보낸다. Discord가 꺼져 있으면 debug 로그만 남긴다. 핸드셰이크가 거절되면(Application ID가 틀리면) 처음 한 번만 warn으로 남긴다.
- Linux는 `XDG_RUNTIME_DIR`·`TMPDIR`·`TMP`·`TEMP`·`/tmp`와, 그 아래 Flatpak(`app/com.discordapp.Discord`)·Snap(`snap.discord`) 폴더에서 0~9번 소켓을 찾는다. Windows는 named pipe를 `std::fs::OpenOptions`로 열어 unsafe 없이 쓴다. 이 경로에는 읽기 타임아웃이 없으므로, 게임을 끝낼 때 워커를 join하지 않는다. 연결은 프로세스가 끝날 때 OS가 닫는다.
- 설정은 `[discord] rich_presence`이고 기본값은 켬이다. 런처 "기타" 탭에서 바꾸고, 게임은 시작할 때 읽는다.
- 곡 선택과 결과 화면에는 문구를 두지 않는다. 이때는 Discord가 애플리케이션 이름(prismic)만 보인다. 곡 정보가 없는 화면에서 "곡 선택 중" 같은 문구는 쓸모가 적다(사용자 결정). 곡이 있는 화면의 문구 가운데 제목이 없을 때 쓰는 대체 문구는 한국어로 고정한다. 게임은 런처 언어를 읽지 않기 때문이다(ADR 0027).

  | 화면 | 첫 줄 / 둘째 줄 |
  |---|---|
  | 부팅·곡 선택 | (없음, 애플리케이션 이름만) |
  | 결정(로딩) | 제목 부제 / 아티스트 · 난이도 ☆레벨 |
  | 플레이 | 로딩과 같고, 플레이 시작 시각부터 경과 시간을 보인다 |
  | 결과 | (없음, 애플리케이션 이름만) |

- 상태는 화면이 바뀔 때만 보낸다. 플레이용 문자열은 곡을 고를 때(CLI는 차트를 다 읽었을 때) 미리 만들어 두고, 플레이를 시작하는 프레임에는 시작 시각만 채운다.

## 결과

- Application ID(`src/presence.rs`의 `DISCORD_APPLICATION_ID`)는 코드에 그대로 둔다. Discord 클라이언트끼리 주고받는 공개값이라 비밀이 아니다. Client Secret과 Bot Token은 이 기능에 쓰지 않으므로 저장소에 두지 않는다.
- 큰 이미지(`assets`)는 쓰지 않는다. 쓰려면 Developer Portal에 이미지를 올려야 한다.
