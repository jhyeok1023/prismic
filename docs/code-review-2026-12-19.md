# 전체 코드 리뷰 (2026-12-19)

v1.2.0(`acc3786`) 기준 전체 코드 리뷰에서 고칠 필요가 있는 문제만 모은 목록이다. 영역별 리뷰어가 코드를 읽어 확인했고, "재현"은 스크래치 하니스로 실제 입력을 넣어 확인한 항목이다. 스타일 지적과 근거가 약한 추정은 뺐다.

- 기본 검사: `cargo fmt --all --check` 통과. SDL3 없이 빌드되는 11개 크레이트(bms, judge, text, config, record, library, skin, discord, log, render, audio)는 clippy 경고 없음, 테스트 302개 통과. 리뷰 환경에 SDL3 개발 라이브러리가 없어 워크스페이스 전체 clippy·테스트는 돌리지 못했다.
- `cargo audit`: 취약점 0건(경고는 아래 "의존성·CI" 참고).
- 우선순위: **P0** 한 파일로 게임이 죽거나 멈춤 / 메모리 안전성, **P1** 기록·점수가 틀어지거나 지원 범위와 어긋남, **P2** 견고성·효율, **P3** 하드닝.

## P0 — 차트·스킨 파일 하나로 죽거나 멈춤

인터넷에서 받은 차트·스킨은 적대적 입력으로 본다. abort(할당 실패)는 #6의 `catch_unwind`로 잡히지 않고, 부팅 스캔·화면 스킨 읽기는 캐시가 없어 실행할 때마다 다시 죽는다.

- [x] **극단적인 BPM·STOP·마디 길이로 수백 GB 할당 → abort** (재현)
  - `crates/prismic-bms/src/timing.rs:12-14, 55-56, 65, 220`, `crates/prismic-library/src/details.rs:130-131`, `src/result.rs:81-84, 158-163`
  - `#BPM 1e-300`, `#STOPxx 1e300`, `#xxx02:1e308`이 모두 통과해 시각이 `i64::MAX`로 포화되고, `note_types_per_second`가 `length_ns / 1초`만큼 `vec!`을 잡는다(129 GB). bmson은 `l`이 큰 노트로 같은 경로에 들어간다. `#xxx02:1e308`은 `inf * 0 = NaN` beat도 만든다.
  - 포화된 시각에 더하는 `time_ns + BAD_WINDOW_NS + 1`(`crates/prismic-judge/src/judge.rs:256`), `note.time_ns + AUTOPLAY_MIN_PRESS_NS`(`src/play.rs:1252`)도 넘친다.
  - 방향: 타이밍을 만들 때 유한하지 않거나 상한(예: 24시간)을 넘는 시각이 나오면 `LoadError`로 거부. 분포·`PlayLog` 열 수에도 상한.
  - 수정: `BeatTiming::build`가 마지막 구간과 마지막 beat의 시각이 유한하고 24시간(`MAX_CHART_TIME_SEC`) 이하인지 보고 아니면 `LoadError::ChartTooLong`. 입력 값 자체는 더 막지 않는다(기믹 차트 호환). 노트 분포 열 수는 `note_distribution_column_count`로 3600열 상한. bmson `y + l`은 `saturating_add`.
- [x] **`#SRC_IMAGESET` 개수 값으로 약 120 GB 할당 → abort** (재현)
  - `crates/prismic-skin/src/select.rs:592-594`
  - 파일의 `count`로 바로 `Vec::with_capacity(count)`. 빈 열은 0으로 읽히고 0번 `#IMAGESET`이 유효해서 반복도 끝까지 돈다. 곡 선택 스킨은 부팅 때 읽으므로 설정을 바꾸기 전까지 실행할 때마다 죽는다.
  - 방향: `count`를 실제 열 수로 자르고 파일 값으로 미리 잡지 않는다.
  - 수정: `count`를 실제 열 수로 자른다.
- [x] **`#BANNER`·`#STAGEFILE`·스킨 경로가 아무 파일이나 읽음 (`/dev/zero`, FIFO)**
  - 차트: `crates/prismic-bms/src/lib.rs:180-194`, `crates/prismic-bga/src/image.rs:36-37`, `src/select_skin.rs:1165`, `src/song_load.rs:353`
  - 스킨: `crates/prismic-skin/src/path.rs:52-58`, `lr2font.rs:65,123`, `image.rs:119`
  - 절대 경로와 `..`가 그대로 `join`된다. 키음·BGA는 `DirectoryIndex`가 `is_file()`만 남기지만 배너·스테이지파일·`#INCLUDE`·`#IMAGE`·`#LR2FONT`는 `fs::read`를 바로 부른다. `/dev/zero`면 메모리 고갈, FIFO면 로더 스레드가 영원히 멈춘다.
  - 방향: `metadata().is_file()` 확인, 크기 상한을 두고 읽기(`File::take`), 차트·스킨 폴더 밖과 절대 경로 거부.
  - 수정: 새 크레이트 `prismic-fs`(`read_regular_file`·`ensure_regular_file`)로 일반 파일만, 크기 상한(차트·이미지 64 MiB, 스킨 텍스트 16 MiB, 키음 512 MiB)을 두고 읽는다. 차트 파일 자체, `.lr2skin` 헤더, 스킨 배경 동영상도 포함. 폴더 밖 경로는 beatoraja처럼 막지 않는다(사용자 결정).
- [x] **`#INCLUDE` 팬아웃으로 스킨 읽기가 사실상 끝나지 않음** (재현)
  - `crates/prismic-skin/src/condition.rs:76-96`
  - 순환과 깊이(16)만 막고, 같은 파일을 여러 번 포함하는 건 막지 않는다. 6갈래 × 깊이 7에 1.17초, 깊이 16이면 약 6¹⁵번 읽는다. 부팅이 화면 스킨을 기다리므로(ADR 0010) 부팅에서 멈춘다.
  - 방향: 포함 파일 수·총 줄 수 상한, 넘으면 `SkinError`.
  - 수정: 실행한 include 1,024회·읽은 줄 1,000,000줄 상한, 넘으면 `SkinError::IncludeLimit`.
- [x] **라이브러리 스캔이 심볼릭 링크 순환을 따라감** (재현)
  - `crates/prismic-library/src/lib.rs:112-132`
  - `loop -> .` 링크 하나면 곡이 41번 나오고, 두 개면 약 2⁴⁰개 폴더를 돈다(20초 뒤에도 안 끝남).
  - 방향: 방문한 `(dev, ino)`를 기록해 건너뛰기, 깊이 상한.
  - 수정: 전역 `(dev, ino)` 방문 집합, 이름순 선순회, 깊이 32. 일반 파일이 아닌 차트 확장자 항목은 건너뛴다. 런처 `collect_skin_files`도 같이 고침.
- [x] **짧은 동영상 BGA로 곡 로딩이 영원히 멈춤** (코드 추적)
  - `crates/prismic-bga/src/stream.rs:331-336, 343-348, 403-405`
  - `filled` 큐(8칸)를 End 표시가 버퍼 없이 차지해 `spare`가 비지 않으면 `is_prerolled()`가 영원히 거짓이다. 7프레임 이하 클립을 두 번 시작하는 차트(`#00104:01`, `#00204:01`)로 멈추고, 취소해도 로드 스레드와 `bga-video` 스레드가 새어 나간다. 큐가 가득 찬 동안 디코딩한 프레임도 조용히 버려진다.
  - 방향: `filled`를 `2 * FRAMES_PER_VIDEO`로 늘리거나 가득 찬 큐를 preroll 완료로 본다. 넘친 프레임은 End처럼 보류.
  - 수정: 못 보낸 항목(프레임·End)을 `blocked`에 들고 있다가 먼저 보내고, 들고 있으면 preroll 완료로 본다. 프레임 0개 클립을 9번 넘게 시작해도 멈추던 경우도 같이 고쳐짐.
- [x] **GPU 인스턴스 버퍼 재할당 실패 시 NULL 핸들로 다음 프레임 세그폴트**
  - `crates/prismic-gpu/src/lib.rs:419-437`, `render_frame`(`:556-564`)
  - 기존 버퍼를 먼저 해제하고 `instance_capacity`를 올린 뒤 `create_instance_buffers()?`가 실패하면 NULL이 남는다. SDL은 바인드 때 NULL을 확인하지 않는다(`SDL_gpu_vulkan.c` `VULKAN_BindVertexBuffers`). 곡 로드 실패로 메뉴에 돌아간 다음 프레임에 죽는다. 작은 BPM으로 곡 길이를 늘리면 노트 분포 그래프 예산이 u32를 넘어 일부러 이 경로를 탈 수 있다.
  - 방향: 새 버퍼를 지역 변수로 먼저 만들고 둘 다 성공하면 교체. `render_frame`은 NULL이면 그리지 않기.
  - 수정: 새 버퍼 둘을 먼저 만들고 성공하면 교체. 실패하면 옛 버퍼와 용량이 남는다. `render_frame`은 버퍼가 NULL이면 스프라이트 없이 clear·submit만 한다.
- [x] **`prismic-sdl-native`의 safe API가 수명 규칙을 문서로만 지킴 (unsound)**
  - `crates/prismic-sdl-native/src/lib.rs:47-58, 67-97, 104-121`
  - `WaylandDisplay::connect()`가 `'static`이고 `Clone + Send`인 `Connection`을 돌려주는데, `Arc<()>` 가드는 `WaylandDisplay` 복제만 센다. `NativeInput`도 창이나 `VideoSubsystem`을 빌리지 않는다. `forbid(unsafe_code)` 크레이트에서 해제된 `wl_display`를 쓸 수 있다. 지금 코드는 필드 선언 순서(`crates/prismic-input/src/wayland.rs:66-72`)에 기대어 맞게 쓰고 있다.
  - 방향: `connect()`가 `Connection`과 가드를 함께 가진 래퍼를 돌려주게 하거나 `unsafe fn`으로 바꾸기. `NativeInput`에 `VideoSubsystem` 복제나 수명 매개변수.
  - 수정: prismic이 `wl_display`를 프로세스 수명 동안 열어 두고 SDL이 `SDL_PROP_GLOBAL_VIDEO_WAYLAND_WL_DISPLAY_POINTER`로 가져다 쓴다. `NativeInput`과 드롭 대기를 없앴다(docs/adr/0038-process-owned-wayland-display.md).

## P1 — 기록·점수 오류, 지원 범위와 어긋남

- [ ] **지뢰 노트가 플레이에서 아무 효과가 없음**
  - `crates/prismic-judge/src/judge.rs:106-108`(판정에서 건너뜀), `crates/prismic-judge/src/gauge.rs:32`(0), `src/play.rs:1234`
  - CLAUDE.md 1.0.0 범위 표는 "지뢰 노트: 지원"이고 `chart.rs:84`는 `damage_raw`를 "게이지 쪽에서" 해석한다고 적었지만, 판정·게이지·믹서 어디서도 쓰지 않는다. 화면에만 그려지고 밟아도 게이지가 줄지 않으며 `#WAV00`도 울리지 않는다.
  - 방향: 구현(레인을 누른 채 지뢰 시각을 지나면 발동, BMS 플레이어 관례)하거나 범위 표를 먼저 고친다.
- [ ] **입력 스레드가 도중에 멈춰도 곡이 계속되고 CLEAR가 저장될 수 있음**
  - `src/play.rs:509-517, 909-914, 934-937, 968-971`, `src/result.rs:416`
  - `listen()`·`wait()` 실패 시 스레드가 끝나고 `judge_complete = true`가 된다. 남은 노트가 POOR가 되지 않아 게이지가 그대로 남고 CLEAR가 저장된다. 패닉이면 반대로 곡이 FadeOut으로 가지 않는다.
  - 방향: `InputShared`에 실패 플래그(드롭 가드로 패닉도 포함), 켜져 있으면 결과·기록 저장을 건너뛴다.
- [ ] **플레이 이벤트 큐가 넘치면 판정이 버려진 채 기록이 저장됨**
  - `src/play.rs:58`(용량 1024), `926-930`
  - 점수·게이지·램프는 메인 스레드가 큐로 받아 계산한다. 메인 스레드가 멈춘 동안(창이 가려져 FIFO acquire가 막히는 등) POOR가 쌓이면 버려지고 로그만 남는다.
  - 방향: `dropped_play_events > 0`이면 결과를 무효로 하고 저장하지 않기, 또는 입력 스레드가 합계를 권위값으로 보낸다.
- [ ] **런처가 읽지 못한 `config.toml`을 기본값으로 덮어씀**
  - `crates/prismic-launcher/src/main.rs:181-187, 373-384`, `crates/prismic-config/src/lib.rs:552`
  - 파싱이 실패하면 `Config::default()`로 시작하고 저장·실행을 누르면 그대로 쓴다. 손으로 고치다 오타를 내면 BMS 폴더·키 설정·오프셋이 모두 사라진다.
  - 방향: 읽기 실패 상태에서는 저장·실행을 막거나 원본을 `config.toml.bak`으로 먼저 복사.
- [ ] **스킨 op 177(BPM 변화)이 곡 선택과 플레이에서 다르게 나옴**
  - 곡 선택: `crates/prismic-library/src/details.rs:86`(`min_bpm != max_bpm || !chart.stops.is_empty()`)
  - 플레이: `src/song_load.rs:288`(`min < max`, STOP 무시)
  - 속도 변화가 STOP뿐인 차트는 곡 선택에서 켜지고 플레이에서 꺼진다. 같은 177을 `select_skin.rs:62`(`OPTION_BPMCHANGE`)와 `skin_property.rs:116`(`OPTION_CHART_BPMCHANGE`)이 따로 정의한다. 아래 "설계" 1번과 같이 고친다.
- [ ] **메인 스레드 패닉 시 프로세스가 끝나지 않고 멈춤**
  - `src/window.rs:180-186, 222-225`, `src/main.rs:82`, `crates/prismic-sdl-native/src/lib.rs:111-120`
  - 되감기(unwind) 중 `gpu`(`NativeInput`)가 `app`보다 먼저 드롭되고, `NativeInput::drop`이 `app` 안의 입력 스레드가 쥔 `WaylandDisplay`를 기다리며 무한 대기한다. 창은 멈추고 BGM은 계속 나온다.
  - 방향: `run`에 드롭 가드로 `app.close()`를 부르거나, `NativeInput::drop`이 시간 제한 뒤 포기.
  - P0 sdl-native 수정으로 `NativeInput::drop` 대기가 없어져 원인은 사라졌다. 실제 패닉으로 확인하지는 않았다.

## P2 — 견고성·효율

차트·스킨 값

- [ ] **bmson 정수 오버플로** (재현): `crates/prismic-bms/src/bmson.rs:387`(`y + l`), `:195`(`start_ns += length_ns`). debug는 패닉, release는 끝 시각이 시작보다 앞선 롱노트가 된다. `saturating_add`·`checked_add`로 바꾸고 `end_y < y`는 거부. (`y + l`은 P0 타이밍 수정에서 `saturating_add`로 고침, `start_ns` 누적은 24시간 상한으로 넘치지 않음)
- [ ] **`#TOTAL`이 NaN·inf·0·음수를 받음**: `crates/prismic-bms/src/parse.rs:285` → `crates/prismic-judge/src/gauge.rs:42, 65, 81`. `NaN`이면 게이지가 NaN이 되어 항상 FAILED. `#BPM`처럼 유한한 양수만 받고 아니면 IIDX 기본식으로.
- [ ] **범위 밖 헤더 경고가 이차 시간** (재현): `crates/prismic-bms/src/parse.rs:253-262`. 서로 다른 헤더 16만 줄(1.3 MB)에 31초, 부팅 때마다 돈다. `BTreeMap`으로 바꾸거나 종류 수 상한.
- [ ] **스킨 정수값 미검증**: `src/skin_budget.rs:44, 48-53, 57, 59-66`(keta·게이지 parts가 스프라이트 예산 `with_capacity`로 그대로), `crates/prismic-skin/src/assembler.rs:289, 322, 619`, `header.rs:226`, `lr2font.rs:170`(debug 오버플로 패닉, 재현). 그리기 쪽과 같은 상한(16자리 등)을 파싱 때 적용하고 `checked_`/`saturating_` 연산.
- [ ] **BGA·이미지 메모리 예산 없음**: `crates/prismic-bga/src/lib.rs:174-185`, `stream.rs:280-282`, `image.rs:21-33`. 같은 동영상을 가리키는 `#BMPxx`마다 디코더와 32 MiB 버퍼를 따로 만든다(1295개면 약 40 GiB). 경로로 중복 제거, 이미지 최대 크기(`ImageReader::limits`), GPU 최대 텍스처 크기 초과 처리.

실행 중

- [ ] **스킨 배경 동영상 시계가 부팅 시각 기준**: `src/select_skin.rs:342, 378-379, 469-474`. 결정·결과 화면에 처음 들어갈 때 부팅 뒤 지난 시간만큼 프레임을 다시 디코딩하느라 영상이 멈춰 보인다. 화면 시작 때 처음부터 다시 재생.
- [ ] **플레이 중 글리프 래스터화(힙 할당)**: `crates/prismic-render/src/skin_draw.rs:239-241, 299-302, 1065`, `crates/prismic-text/src/lib.rs:236-268`. 미리 만드는 크기에 런타임 오프셋 높이가 빠져 있어 플레이 중 할당·아틀라스 업로드가 생길 수 있고, 아틀라스가 차면 캐시 전체를 비운다. 오프셋을 반영한 크기로 미리 만들기.
- [ ] **정적 그래프를 매 프레임 다시 만듦**: `crates/prismic-render/src/result_graph.rs:289-395, 413-423, 620-711`(`skin_draw.rs:1154-1159`에서 매 프레임). 8천 노트 차트면 그래프 하나에 프레임마다 약 8천 스프라이트(0.5 MB 업로드). 노트 분포가 바뀔 때만 다시 만들기.
- [ ] **PipeWire `unsafe`의 SAFETY 주석이 실제 불변식과 다름**: `crates/prismic-pipewire/src/ffi.rs:5-7`, `lib.rs:109-124`. 실제 근거는 콜백 상태가 RT 스레드로 넘어간다는 것(`CallbackState: Send`)인데 이를 확인하지 않고, `state_changed`와 `process`가 같은 상태를 `&mut`로 빌린다. 주석 수정, `assert_send::<CallbackState>()`, `state_changed`는 별도 리스너로.
- [ ] **설정 저장이 고정 임시 파일 이름이고 fsync가 없음**: `crates/prismic-config/src/lib.rs:552-559`. 런처와 게임이 동시에 쓰면 반쯤 쓴 파일이 올라갈 수 있고, 전원이 끊기면 빈 파일이 남을 수 있다. 같은 파일 `:589`의 `sudden_white + lift_white`는 `sudden_white` 검사 전에 더해져 넘친다.
- [ ] **DB가 잠겨 있으면 플레이 기록이 조용히 사라짐**: `crates/prismic-record/src/store.rs:37-41`, `db.rs:57`. 실패하면 로그만 남고 메모리의 최고 기록과 DB가 어긋난다. `busy_timeout` 명시, 실패 기록 재시도.
- [ ] **텍스처 세트 누수**: `src/app.rs:828`. `bind_resident_textures(...)?`가 실패하면 `play`가 `discard` 없이 사라진다.

## P3 — 하드닝

- [ ] 디스플레이 오프셋이 있으면 스킨 키·판정 타이머가 `now`와 다른 축에 있다: `src/play.rs:1353, 1437-1446` vs `1501-1506`.
- [ ] ESC 중단 직후 한 번의 입력이 아직 판정·키음 재생된다: `src/play.rs:603-605, 941`.
- [ ] 키를 누른 채 창 포커스를 되찾으면 새 입력으로 판정된다: `crates/prismic-input/src/wayland.rs:281-283`, `x11.rs:138-140`.
- [ ] 판정 마감 직전에 눌렀지만 늦게 도착한 입력이 이미 POOR 처리된 뒤에 들어온다: `src/play.rs:944-978`.
- [ ] 믹서가 여유(headroom) 없이 ±1.0으로 자른다: `crates/prismic-audio/src/mixer.rs:432-434`.
- [ ] SPIR-V 바이트가 4바이트 정렬을 보장하지 않는다: `crates/prismic-gpu/src/lib.rs:19-20`.
- [ ] FFmpeg 열기에 프로토콜·형식 허용 목록이 없다(`.mp4`로 위장한 HLS·concat): `crates/prismic-bga/src/video.rs:65`.
- [ ] 기록 DB에 잘못된 행 하나가 있으면 기록 전체가 비활성화된다: `crates/prismic-record/src/db.rs:92-95, 284-302`.
- [ ] Discord 소켓을 `/tmp`에서 소유자 확인 없이 찾는다: `crates/prismic-discord/src/transport.rs:16-55`.

## 설계

CLAUDE.md "정하지 않은 구조"에 따라 아래는 결정이 아니라 선택지다. 크레이트 구성·새 의존성은 구현 전에 확인받는다.

- [ ] **스킨 ID 표가 여섯 곳에 흩어짐** (효과 큼, 작업 S)
  - `src/skin_property.rs`, `src/select_skin.rs:44-131`(`mod property` 사본, `rules/skin.md` 위반), `src/song_load.rs:33-43`, `crates/prismic-render/src/skin_state.rs:11-61`, `select_draw.rs:24-38`, `crates/prismic-skin/src/ops.rs`
  - 이미 op 177 불일치(P1)가 생겼다. 플레이 전용 `ChartTraits`(`song_load.rs:265-292`)는 `ChartDetails`가 이미 계산한 값을 다시 만든다.
  - 선택지: (a) ID 표를 `prismic-skin`으로 모으기, (b) 플레이 로드 op를 `ChartDetails`에서 만들기, (c) 최소한 `select_skin.rs` 사본과 `song_load.rs` 상수를 `skin_property.rs`로 합치기.
- [ ] **`PlayScene`에서 순수 상태 분리** (작업 M)
  - `PlaySession` 17필드(`src/play.rs:147-170`), `PlayScene` 29필드(`1113-1149`), `prepare` 250줄(`175-424`, `bar_line_beats`를 두 번 만듦).
  - 종료 상태 기계(`524-590`), `apply_judge_event`(`1424-1472`), START·하이스피드 처리는 이벤트와 시각만 받는 로직인데 `MixerControl`에 묶여 테스트가 오토플레이 4개뿐이다.
  - 선택지: 이벤트 → 상태의 순수 `PlayState`를 뽑아 단위 테스트하고 `PlaySession`은 I/O 껍데기로.
- [ ] **스킨 이미지·폰트 중복 디코딩과 부팅 CPU 과부하** (작업 M)
  - 결과 CLEAR/FAILED 스킨이 같은 CSV를 따로 읽고 이미지도 따로 올린다(ADR 0009 기준 196 MiB × 2). 곡 선택·결정·결과가 `#LR2FONT`도 각자 디코딩한다.
  - 부팅 때 스캔·화면 스킨 4개·플레이 스킨 미리 읽기가 동시에 각자 `available_parallelism − 1` 워커 풀을 띄워 "렌더 스레드 몫 코어 하나"가 지켜지지 않는다(풀 코드가 `prismic-library/src/lib.rs:152`, `prismic-skin/src/image.rs:54`, `prismic-audio/src/lib.rs:244`, `prismic-bga/src/lib.rs:239`에 따로 있음).
  - 선택지: (a) 경로 기준 상주 텍스처와 `SkinImageCache`를 모든 화면으로 확장, (b) 공용 풀·세마포어로 동시성 제한(새 의존성이면 확인 필요), (c) 스킨 읽기를 스캔 뒤로.
- [ ] **부팅 스캔 캐시 없음의 확장성** (작업 M~L, 로그 변경은 몇 분)
  - ADR 0020 실측(112개 80ms)으로 1만 개면 약 7초. 스캔 중 범위 밖 채널 경고가 `WriteMode::Direct` 로거 락에서 줄을 선다(`prismic-log/src/lib.rs:79-80`).
  - 선택지: (a) `records.db`에 (경로, 크기, mtime) 키 캐시, (b) 헤더만 읽고 상세는 지연, (c) 스캔 중 파서 경고를 `debug`로.
- [ ] **`prismic-render` 경계** (작업 S)
  - `prismic-gpu`(`lib.rs:10`)·`prismic-text`(`lib.rs:13`)가 스프라이트 타입 때문에만 render에 의존해서, unsafe FFI 크레이트가 bms·skin(sha2, serde_json, image…)까지 끌고 다시 빌드된다. `SystemFont` 역전도 이 의존 때문이다. ADR 0003이 숫자·글자·BGA를 더하면 다시 보자고 한 조건이 채워졌다.
  - 선택지: (a) `layout.rs`의 스프라이트 타입만 작은 리프 크레이트로, (b) 스킨 런타임까지 분리, (c) 그대로 두고 ADR 0003 갱신.
- [ ] **화면별 값 트레이트·`number()` 중복** (작업 M)
  - `SelectSource`(`select_draw.rs:74`), `PlaySource`(`skin_draw.rs:857`), `ScreenValues`(`select_skin.rs:667`)와 전달만 하는 `SourceWithPresence`(`716-770`). `number()` match가 `select_skin.rs:892`, `result.rs:667`, `play_values.rs:311`에 약 100줄씩 있고, `count`/`total_early_or_late`가 `result.rs:537-559`와 `play_values.rs:243-257`에 다른 코드로 두 번 있다.
  - 선택지: 공통 `SkinValues` 트레이트, 또는 바이너리 안에서 공유 값 부품(`ChartText`, `ScoreCounts`).
- [ ] 그 밖: `App`의 CLI/메뉴 모드를 `Option`으로 런타임 검사(`src/app.rs:497-526`, 생성자 두 개가 필드 15개 중복), `Result<_, String>` 36곳, 글리프 아틀라스 16 MiB 전체 재업로드(`app.rs:713, 731, 790, 917, 1060`, 상주 텍스처로 바인드하면 바뀐 줄만), `ChartDetails::of`가 곡 로드마다 두 번(`song_load.rs:252`, `play.rs:207`), 2.7k줄짜리 `prismic-render/src/tests.rs`.

## 의존성·CI

- [ ] `actions/checkout@v4`(`ci.yml:20`, `release.yml:43, 65`), `actions/upload-artifact@v4`(`release.yml:53`), `actions/download-artifact@v4`(`release.yml:66`)가 SHA가 아닌 태그로 고정돼 있다. Dependabot(`github-actions`)도 없다.
- [ ] 릴리스 파일에 체크섬(`SHA256SUMS`)·빌드 출처 증명이 없다: `release.yml:62-79`.
- [ ] CI가 RPM Fusion 릴리스 RPM을 검증 없이 설치하고(`.github/actions/setup/action.yml:10`), 컨테이너 `fedora:45`가 다이제스트로 고정돼 있지 않다.
- [ ] `workflow_dispatch`로 실행하면 태그·버전 확인을 건너뛰고 아무 브랜치에서 초안 릴리스를 만든다: `release.yml:48-50, 74`.
- [ ] `cargo audit` 경고: `lru 0.16.4` unsound(RUSTSEC-2026-0253, 런처 iced 경로, 0.18.2 이상에서 수정), `ttf-parser 0.25.1` 유지보수 중단(RUSTSEC-2026-0192, 스킨 폰트 파싱 경로). CI에 `cargo audit`/`cargo deny` 단계가 없다.

## 문제 없음으로 확인한 것

- 플레이 화면의 매 프레임 경로(렌더·판정·입력·오디오 콜백)에 힙 할당 없음(글리프 예외는 위 P2).
- 오디오 콜백에 할당·락·로그 없음. 시계 seqlock 순서와 i128 프레임↔ns 변환 정상.
- 판정 윈도우, 게이지(NORMAL, `#TOTAL ÷ N`, CN 2개, 기본 TOTAL 식, 2% 하한), CN 처리가 CLAUDE.md 결정과 일치.
- SQL은 모두 바인딩 매개변수. Discord 프레임 길이 64 KiB 상한, JSON은 `serde_json`.
- `prismic-gpu`의 모든 `unsafe`에 SAFETY 주석, 크기 계산은 `checked_mul`. 세 FFI 크레이트를 뺀 모든 크레이트·바이너리에 `#![forbid(unsafe_code)]`.
- `#RANDOM`/`#IF`는 재귀 없이 명시적 스택, 0 나누기 없음. 렉서 슬라이싱은 ASCII 경계에서만.
- CIM 이미지 크기 계산과 zlib 출력 상한(9150d23), bmson 마디선 상한(e852742)은 완전함.
