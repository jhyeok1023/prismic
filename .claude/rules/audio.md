---
paths:
  - "crates/prismic-audio/**"
  - "crates/prismic-pipewire/**"
  - "crates/prismic-windows/**"
  - "src/audio_output.rs"
  - "src/preview.rs"
---

# 오디오 출력과 믹서

- Linux 오디오 출력은 `prismic-pipewire` 크레이트에서 PipeWire를 직접 호출한다(SDL3 오디오를 거치지 않는다). 곡마다 스트림을 만들고 파괴하며, `node.latency`로 설정의 버퍼 크기(`quantum_frames`, 기본 128)/48000을 요청하고, 설정에 출력 장치가 있으면 `target.object`로 지정한다. Windows 출력은 `prismic-windows`가 WASAPI 공유 모드로 한다. 장치 믹스 포맷이 48kHz면 IAudioClient3로 `quantum_frames`에 가까운 엔진 주기를 요청하고, 아니면 `AUTOCONVERTPCM`으로 Windows 변환에 맡긴다. 들리는 시각은 `IAudioClock::GetPosition`의 위치·QPC로 계산한다. 믹서와 명령 큐는 백엔드에 의존하지 않는다.
- 키음 믹싱은 직접 구현한다.
- 믹서 샘플레이트는 48kHz 고정(`MIXER_SAMPLE_RATE_HZ`)이다. 장치 레이트가 다르면 출력 쪽(PipeWire, WASAPI) 변환에 맡긴다.
- 키음은 로드 때 디코딩·리샘플링(48kHz)·채널 정리(모노는 모노, 3채널 이상은 스테레오 다운믹스)를 마치고 f32 인터리브로 들고 있는다. 플레이 중에는 디코딩·리샘플링하지 않는다.
- 믹서 출력 콜백에서는 락·할당·해제를 하지 않는다. 게임 스레드와 입력 스레드 → 콜백 명령은 스레드마다 따로 둔 `rtrb` SPSC 큐로 보내고, 명령은 `Copy` 고정 크기 enum이며 키음은 인덱스로만 참조한다(Arc/Box/Vec 금지). 큐가 가득 차면 버리고 드롭 카운터를 올린다.
- 키음 인덱스는 파일이 아니라 구간(`KeysoundBank::with_slices`)을 가리킨다. 구간은 디코딩한 파일 샘플을 복사하지 않고 범위만 가리킨다. BMS는 파일마다 파일 전체 구간 하나, bmson은 노트마다 구간 하나다(docs/adr/0035-bmson-support.md).
- 같은 키음 파일이 다시 시작되면(다른 구간이라도) 이전 보이스를 새 시작 프레임에서 끊는다. BGM과 건반을 구분하지 않는다. IIDX 자료를 찾지 못해 beatoraja(`AbstractAudioDriver.play0`) 관례를 따른 것이다.
- 보이스 풀은 시작 시 고정 크기로 할당한다(기본 256, 32~1024). 가득 차면 가장 오래된 보이스를 교체하고 카운터를 올린다.
- BGM·오토플레이처럼 미리 정해진 재생은 곡 시작 전에 정렬된 타임라인으로 믹서에 넘긴다. 실제 플레이 타임라인에는 BGM만 넣고, 놓친 노트의 키음은 재생하지 않는다. 타임라인과 믹서 상태는 콜백이 아닌 스레드에서 해제한다.
- 출력 백엔드는 매 사이클 "믹서 프레임 F가 들리는 단조 시계 ns"(Linux CLOCK_MONOTONIC, Windows QPC)를 게시한다. 입력 시각(같은 시계 ns)은 이 스냅샷으로 프레임으로 바꾸고, 입력 키음은 `input_schedule_delay_ns(quantum_frames)` 뒤 프레임에 샘플 단위로 예약한다. 판정도 같은 스냅샷을 쓴다.
- 예약 프레임이 이미 렌더됐으면 다음 사이클 맨 앞에서 바로 재생한다. 출력 지연이 예약 지연보다 길면(USB DAC + PipeWire 128프레임 실측: 4.00ms > 3.67ms) 모든 입력 키음이 이렇게 재생된다. 지연을 가장 짧게 두려고 이것을 정상 동작으로 삼고, 예약 지연을 출력 지연에 맞춰 늘리지 않는다. 늦은 재생 카운터(`late_plays`)는 예약보다 1사이클 + 1ms(`LATE_PLAY_MARGIN_FRAMES`)를 넘겨 시작한 재생만 센다. 믹서와 시계는 입력 출처(Wayland, X11, Raw Input)를 모른다.
