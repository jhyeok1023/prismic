# 0029. 로그는 실행 파일 옆 Logs 폴더에 파일로 남기고 기본 레벨은 info로 한다

- 상태: 채택
- 날짜: 2026-12-06

## 배경

배포 후 사용자 문제를 분석하려면 사용자가 로그를 보낼 수 있어야 한다. 이전에는 `env_logger`가 stderr로만 `warn` 이상을 냈고, 곡 로드·판정 요약 같은 진단 정보는 `println!`이라 필터링도 파일 저장도 안 됐다. 패닉 원인은 남지 않았고, Windows에서는 콘솔 창이 없으면 어떤 출력도 볼 수 없다.

## 결정

- `log` 파사드는 그대로 두고 구현을 `flexi_logger`로 바꾼다. 크기·개수 기준 회전과 정리를 직접 만들면 버그가 나기 쉽다. 새 크레이트 `prismic-log`가 게임과 런처의 초기화를 맡는다(`#![forbid(unsafe_code)]`).
- 로그 파일은 실행 파일 옆 `Logs/`에 둔다(`config.toml`, `records.db`, `Skins/`와 같은 규칙). 게임은 `prismic_rCURRENT.log`, 런처는 `prismic-launcher_rCURRENT.log`다. 2 MiB를 넘으면 시각이 붙은 이름으로 바꾸고 5개만 남긴다. 실행할 때는 이어 쓴다. 실행마다 `session:` 줄(버전, OS, 커널, CPU 수, 경로)로 시작을 구분한다.
- 기본 필터는 `info,symphonia=warn`이고 `RUST_LOG`가 있으면 그것을 따른다. symphonia는 OGG 키음 하나를 열 때마다 `info`를 두 줄 내서, 곡 하나에 수천 줄이 쌓이고 회전이 빨라지기 때문이다. 곡 로드·판정 요약 등 진단 정보는 모두 `log`로 남기고 `println!`은 쓰지 않는다. 메시지는 영어이고 `모듈: 내용` 접두사를 붙인다.
- 파일은 버퍼링하지 않고 바로 쓴다(`WriteMode::Direct`). 패닉 직후 프로세스가 죽어도 마지막 줄이 남아야 한다. 로그는 매 프레임이 아니라 곡 단위·이벤트 단위로 남기므로 비용이 작다.
- 로그 폴더를 만들 수 없으면 stderr로만 출력하고 계속 실행한다.
- stderr 복제는 디버그 빌드와 Linux에서만 한다. release Windows 빌드는 `windows_subsystem = "windows"`라 콘솔이 없다.
- 패닉 훅은 스레드 이름, 위치, 메시지와 `RUST_BACKTRACE`와 무관한 백트레이스를 `error`로 남긴다. 사용법 오류도 `error`로 남긴다.
- 시작 시 환경 정보는 `info`로 남긴다: 게임 버전, OS, SDL 버전과 비디오 드라이버, GPU 드라이버·장치 이름·드라이버 버전, present mode, 오디오 출력 설정(PipeWire 요청 버퍼와 대상 장치, WASAPI 주기와 버퍼), 입력 장치.
- stolen voices나 dropped commands가 0이 아니거나 late plays가 입력의 5%를 넘은 플레이는 오디오 로그를 `warn`으로 남긴다. late plays는 예약보다 1사이클 + 1ms를 넘겨 시작한 입력 키음만 센다. 출력 지연이 예약 지연보다 길어 다음 사이클에 바로 재생한 것은 정상 동작이라 past-schedule plays로 따로 센다(`.claude/rules/audio.md`).
- 플레이가 끝나면 키음 지연을 나눠 볼 수 있게 다음을 남긴다. late plays 수만으로는 키음이 몇 ms 밀렸는지, 어디서 밀렸는지 알 수 없기 때문이다.
  - 입력 키음 예약 지연, 출력 지연(백엔드가 게시한 "들리는 시각 − 사이클 시각"), 콜백 지연(PipeWire 사이클 시각부터 콜백이 실제로 돈 순간까지). 지연은 최솟값·평균·최댓값이다.
  - past-schedule plays 수와, 그 재생이 예약보다 늦게 시작한 정도: 평균, 최댓값과 그때의 차트 시각, 1·3·5·10·20ms 경계 분포.
  - 입력 스레드가 끝날 때 입력 경로(커널 입력 시각부터 키음 명령을 큐에 넣기까지)의 최솟값·평균·최댓값과 최댓값의 차트 시각.

## 결과

- 사용자는 `Logs/` 폴더의 파일만 보내면 된다.
- 크레이트가 늘고 `flexi_logger`와 그 의존성(`jiff` 등)이 들어온다. 라이선스는 모두 `about.toml` 허용 목록 안이다.
- Windows release에서는 로그 파일이 유일한 진단 수단이다. 실제 Windows에서 콘솔 없이 로그가 생기는지는 아직 확인하지 못했다.
- Windows 빌드 번호는 이 크레이트(unsafe 금지)가 얻지 못해 로그에 없다. 필요하면 `prismic-windows`에서 남긴다.
