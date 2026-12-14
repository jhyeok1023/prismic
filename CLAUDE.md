# prismic

- 지원 대상: Linux, Windows
- 언어와 라이브러리: Rust, SDL3(`sdl3` 크레이트)

## 용어

- 차트: BMS 파일 하나. 노트 배치와 키음 정의를 담는다.
- 키음: 노트를 칠 때 재생되는 개별 오디오 파일.
- 7K SP: 7개 건반과 스크래치 1개를 혼자 치는 모드.
- 판정 오프셋: 입력 시각에 더하는 보정값(ms).
- 디스플레이 오프셋: 노트를 그리는 위치에 더하는 보정값(ms).

이 문서와 코드에서는 위 용어만 쓴다. 같은 대상을 다른 이름으로 부르지 않는다.

## 빌드와 확인 명령

- 빌드: `cargo build`
- 실행: `cargo run`
- 테스트: `cargo test --workspace`
- 포맷 검사: `cargo fmt --all --check`
- 린트: `cargo clippy --workspace --all-targets -- -D warnings`
- Windows 교차 린트: `cargo clippy --workspace --all-targets --target x86_64-pc-windows-gnu -- -D warnings`(환경 설정은 docs/adr/0022-windows-wasapi-and-raw-input.md)

변경을 마치기 전에 테스트, 포맷 검사, 린트를 모두 통과시킨다.

## 1.0.0 지원 범위

| 항목 | 결정 |
|---|---|
| 파일 형식 | `.bms`, `.bme`, `.bml`, `.bmson`(1.0.0, `beat-7k`만) |
| 키 모드 | 7K SP |
| `#RANDOM`, `#IF` | 지원 |
| 롱노트(`#LNTYPE 1`, `#LNOBJ`) | 지원 |
| 지뢰 노트 | 지원 |
| 배치 옵션 | OFF, RANDOM, R-RANDOM, S-RANDOM, MIRROR(스크래치 고정) |
| BGA(이미지, 동영상) | 지원 |
| 텍스트 인코딩 | Shift_JIS 기본, EUC-KR(CP949)과 UTF-8은 자동 감지 |

- 표에 없는 형식(`.pms`)과 모드(5K, DP)는 1.0.0에서 구현하지 않는다. 범위를 넓힐 때는 이 표를 먼저 고친다.
- 파서가 범위 밖 채널이나 커맨드를 만나면 경고 로그를 남긴다.

## 동작 기준

- 차트 형식은 BMS지만 게임 동작은 beatmania IIDX를 최대한 따른다. 판정, 게이지, 점수, 롱노트, 키음 재생이 모두 여기에 해당한다.
- BMS 플레이어(LR2, beatoraja)의 관례와 IIDX 동작이 다르면 IIDX를 따른다.
- IIDX에 없는 BMS 기능(지뢰 노트 등)만 BMS 플레이어 관례를 따른다.
- IIDX 판정 윈도우 같은 수치는 공식 자료가 없다. 실측 자료를 근거로 쓰고, 그 출처를 주석에 적는다.
- 판정 폭은 IIDX 고정값을 쓰고 `#RANK`·`#DEFEXRANK`는 무시한다. 게이지 회복량은 `#TOTAL`로 정한다.
- 게이지는 IIDX NORMAL만 구현한다. PGREAT·GREAT 회복량은 `#TOTAL ÷ 노트 수`이고, 노트 수는 CN을 시작과 끝 2개로 센다. `#TOTAL`이 없으면 IIDX 식 `7.605×N÷(0.01×N+6.5)`을 쓴다. 하한은 2%다(IIDX 자료가 없어 사용자가 정함).
- `#LNTYPE 1`·`#LNOBJ` 롱노트는 CN으로 처리한다. 스크래치 레인 롱노트도 CN이다(BSS 아님).
- IIDX 자료가 없는 판정 세부 규칙(공POOR 범위, 판정 대상 노트 선택, 빈 곳을 누를 때 키음)은 beatoraja 관례를 따르고 해당 위치를 주석에 링크한다.

## 설계 결정

영역별 상세 결정은 `.claude/rules/`에 있고, 해당 경로의 파일을 읽을 때 자동으로 로드된다. 이 목록에는 나중에 바꾸기 어렵거나, 틀려도 겉으로 드러나지 않는 결정만 둔다. 결정을 바꾸거나 더할 때는 해당 파일을 고친다.

| 파일 | 영역 |
|---|---|
| `.claude/rules/chart-time.md` | 차트 파싱과 시각 |
| `.claude/rules/audio.md` | 오디오 출력과 믹서 |
| `.claude/rules/input-judge.md` | 입력과 판정 |
| `.claude/rules/rendering.md` | 렌더링과 창 |
| `.claude/rules/skin.md` | 스킨과 텍스트 |
| `.claude/rules/config.md` | 설정과 런처 |
| `.claude/rules/screens.md` | 화면 흐름과 기록 |
| `.claude/rules/bga.md` | BGA |

- 근거와 배경이 긴 결정은 `docs/adr/NNNN-<english-title>.md`에 둔다.

## 정하지 않은 구조

- 이 문서에 없는 구조 결정(크레이트 구성, 트레이트 계층, 모듈 분리, 외부 의존성 추가, 설정 파일 형식 등)은 직접 정하지 않는다.
- 그런 결정이 필요해지면 구현하기 전에 선택지와 트레이드오프를 제시하고 사용자 확인을 받는다.

## 코드 규칙

- 포맷은 `rustfmt`, 린트는 `clippy`를 따른다. 경고를 남기지 않는다.
- 네이밍은 Rust 표준 관례를 따른다(타입은 `UpperCamelCase`, 함수·변수는 `snake_case`, 상수는 `SCREAMING_SNAKE_CASE`).
- 상수는 `const`로 선언한다. 런타임 초기화가 필요하면 `static`을 쓴다.
- 매 프레임 도는 코드에서는 힙 할당을 하지 않는다. `Vec`·`String` 생성, `format!`, `Box::new`, `collect()`를 쓰지 않고, 버퍼는 미리 할당해서 재사용한다. 플레이 중 힙 할당 0이 목표다.
- `unsafe`는 FFI 경계 모듈에만 쓴다. `prismic-pipewire`·`prismic-gpu`·`prismic-windows`·`prismic-sdl-native`를 뺀 모든 크레이트와 바이너리는 `#![forbid(unsafe_code)]`다.

## 주석

주석은 코드로 표현할 수 없는 것만 쓴다. 기본값은 주석 없음이다.

- 주석을 쓰기 전에 이름부터 고친다. 설명용 변수를 만들거나 함수를 뽑아서 주석이 필요 없게 한다.
- 단위는 이름에 넣는다. `offset` 대신 `offset_ms`, `time` 대신 `time_sec`처럼 쓴다.
- 코드가 무엇을 하는지는 적지 않는다. 왜 그렇게 하는지만 적는다.
- 언뜻 잘못돼 보이거나 관례와 다른 코드에는 이유를 적는다. 예: 일부러 할당을 피하려고 이터레이터 체인 대신 미리 잡은 버퍼에 쓰는 곳.
- BMS의 비표준 동작을 따르는 코드에는 근거 링크(hitkey 문서 항목 또는 참고 구현의 해당 위치)를 적는다.
- IIDX 동작을 따르는 코드에는 근거 링크(실측 자료나 위키 항목)를 적는다.
- 버그를 고친 코드가 다시 고쳐지면 안 되는 이유가 있다면 그 이유를 적는다.
- 모든 `unsafe` 블록 바로 위에 `// SAFETY:` 주석으로 지켜지는 불변식을 적는다.
- `///` 문서 주석은 다른 모듈이 쓰는 `pub` API에만 쓴다. 호출자가 지켜야 할 약속(단위, 전제 조건, 에러와 패닉 조건)만 적고 내부 구현은 적지 않는다.
- 다음 주석은 쓰지 않는다: 코드를 그대로 읽어주는 주석, 작성자·날짜·변경 이력, 주석 처리해서 남겨둔 코드, 섹션 구분선.

## 작업 방식

- 변경을 설명할 때 변경 사유와 트레이드오프를 같이 적는다.
- SDL3 함수의 동작은 SDL3 위키로, `sdl3` 크레이트 API는 `Cargo.lock`에 고정된 버전의 docs.rs 문서로 WebFetch해서 확인한다.
- BMS 커맨드 동작은 hitkey의 BMS command memo로 확인한다.
- IIDX 동작은 기억으로 구현하지 않는다. 자료를 찾아 확인하고, 찾지 못하면 사용자에게 묻는다.
- 요청받은 범위만 구현한다.

## 함정

- SDL2 자료(`wiki.libsdl.org/SDL2/`, `sdl2` 크레이트 예제)를 참고하지 않는다. SDL3에서 함수 이름과 동작이 많이 바뀌었다.
- `sdl3` 크레이트는 0.x 버전이라 마이너 버전이 바뀌어도 API가 깨질 수 있다. docs.rs는 `latest`가 아니라 `Cargo.lock`과 같은 버전이 들어간 URL만 쓰고, 옛 버전의 예제 코드를 참고하지 않는다.
- 참고 구현의 코드는 복사하지 않는다. 동작을 비교하는 용도로만 본다.

## 레퍼런스

BMS:

- BMS command memo: https://hitkey.bms.ms/cmds.htm
- 키맵 표(7K 채널 매핑): https://hitkey.bms.ms/cmds.htm#KEYMAP-TABLE

SDL3:

- SDL3 위키: https://wiki.libsdl.org/SDL3/
- SDL2→SDL3 마이그레이션 가이드: https://github.com/libsdl-org/SDL/blob/main/docs/README-migration.md
