---
paths:
  - "crates/prismic-library/**"
  - "crates/prismic-record/**"
  - "src/app.rs"
  - "src/menu.rs"
  - "src/result.rs"
  - "src/song_folder.rs"
  - "src/song_load.rs"
  - "src/preview.rs"
---

# 화면 흐름과 기록

- 곡 끝과 ESC 중단은 beatoraja `BMSPlayer` 상태 전이를 따른다(IIDX 자료 없음). 곡 끝은 페이드아웃 타이머(2)를 켜고 스킨 `#FADEOUT` ms 뒤에 결과로 간다. 노트가 남은 ESC는 FAILED 타이머(3)를 켜고 판정·키음을 멈춘 뒤 `#CLOSE` ms 뒤에 FAILED 결과로 간다. 연출 중 ESC를 다시 누르면 건너뛴다(docs/adr/0017-play-end-and-failed.md).
- 인자 없이 실행하면 부팅 화면에서 `config.bms.folders`를 전부 스캔하고(`prismic-library`, 캐시 없음, 폴더 하나 = 곡 하나) 곡 선택 화면으로 간다. 스캔은 별도 스레드에서 `prismic_bms::load_library_chart`로 차트를 고정 시드로 전부 읽고 곡 선택 표시용 요약(`prismic_library::ChartDetails`)만 남긴다(docs/adr/0020-select-chart-details-and-bar-scroll.md). 1P 노트 채널이 있고 2P 노트 채널이 없고(DP를 지원할 때까지의 임시 규칙), 1P 건반 6·7번(x8·x9)에 노트가 있는(5K 제외, beatoraja 분류) 차트만 목록에 넣는다. 곡 바 제목은 그 바가 보여주는 차트의 `#TITLE`이다(docs/adr/0006-boot-and-song-select.md). 창은 바로 띄우고 화면 스킨(곡 선택·결정·결과)도 모두 별도 스레드에서 읽는다. 스캔과 화면 스킨 읽기·업로드가 모두 끝나야(설정이 없거나 읽지 못한 스킨은 끝난 것으로 본다) 곡 선택으로 간다(docs/adr/0010-boot-waits-for-screen-skins.md).
- 곡 선택 화면은 설정의 곡 선택 스킨(LR2 `#INFORMATION` 종류 5)으로 그리고, 없거나 읽지 못하면 글자 화면으로 그린다. 런타임은 `prismic-render`의 `select_draw`(`SelectRenderer`·`SelectState`)이고 플레이와 같은 DST 해석을 `SkinClock` 트레이트로 같이 쓴다. 해석은 beatoraja `LR2SelectSkinLoader`·`BarRenderer`·`SkinNumber`·`SkinTextImage`를 따른다.
- 곡 선택 최상위는 폴더 바뿐이다: 디스크 폴더(곡이 설정 루트 바로 아래면 그 루트, 더 깊으면 루트 바로 아래 팩 폴더. 중첩 폴더는 없다)(docs/adr/0032-disk-folder-one-level-below-root.md), ALL SONGS, LEVEL n, 램프 폴더. 폴더 안은 조건에 맞는 차트만 고를 수 있는 곡 바다. Enter로 열고 Esc·Backspace로 닫는다. 폴더 바 램프 분포는 폴더 안 차트를 차트 단위로 센다(IIDX 30 クリアランプ可視化)(docs/adr/0021-select-folders.md).
- 곡 선택에서 Enter → 결정 화면(LR2 종류 6 스킨, 곡 선택과 같은 런타임) → 플레이 → 결과 → 곡 선택(`src/app.rs`). 곡(차트·플레이 스킨·키음·BGA·키 바인딩)은 결정 화면 동안 별도 스레드에서 읽는다. 결정 화면의 페이드아웃은 로드와 플레이 텍스처 업로드가 끝난 뒤에만 시작한다. 플레이 스킨의 NOW LOADING(op 80)은 쓰지 않고 op 81은 로드 때 참이다. 키음·BGA 디코딩 워커는 렌더 스레드 몫으로 코어 하나를 남긴다(docs/adr/0008-scene-transition-and-texture-sets.md).
- 곡 선택 미리듣기는 `src/preview.rs`의 스레드가 곡마다 키음 하나짜리 믹서와 PipeWire 스트림을 만들고 지운다. 파일은 `#PREVIEW`, 없으면 차트 폴더의 `preview*`·`_preview*` 오디오 파일(beatoraja 관례), 그것도 없으면 무음이다. 지연 없이 한 번만 재생한다(IIDX 근거는 2차 자료뿐)(docs/adr/0015-song-preview.md).
- 결과 화면은 LR2 결과 스킨(종류 7)을 곡 선택과 같은 런타임으로 그린다. 결과 스킨은 로드 때 `#IF,90/91`로 CLEAR/FAILED 연출을 고르므로 부팅 때 두 벌을 읽어 VRAM에 둔다. `.pskin`은 그릴 때 `result.clear`로 가르므로 한 벌만 읽는다(docs/adr/0041-native-skin-groups-shapes-and-events.md). 기록 비교 op는 플레이 전 최고 기록과 비교한다(docs/adr/0014-play-records-sqlite.md). 결정·결과 화면 텍스처는 플레이 중에 올리지 않는다(docs/adr/0009-result-screen.md).
- 페이스메이커 타깃 점수(최대 EX의 n/27 올림, NEXT)는 곡을 읽을 때 플레이 전 최고 기록으로 정하고, 플레이 중에는 판정한 노트 비율만큼(beatoraja `nowrivalscore`), 결과 화면은 그 타깃 그대로 비교한다(docs/adr/0034-pacemaker.md).
- 결과 화면 게이지·노트 분포 그래프의 데이터(`PlayLog`: 500ms마다 게이지, 노트별 판정)는 곡 시작 전에 잡은 버퍼에 플레이 중 기록하고, ESC로 중단하면 그 뒤를 기록하지 않는다. 그래프는 흰 1x1을 칠한 사각형으로 그리고 beatoraja `SkinGaugeGraphObject`·`SkinNoteDistributionGraph`를 따른다(docs/adr/0019-result-graphs-and-buttons.md).
- 플레이 기록은 `prismic-record`가 실행 파일 옆 `records.db`(SQLite, `rusqlite` bundled)에 저장한다. 차트 키는 파일 바이트의 SHA-256(`ChartMeta::sha256`)이다. 기록 스레드 하나만 DB를 열고, 메인 스레드는 메모리의 최고 기록만 고친다. 램프·EX·콤보·미스 카운트는 따로 갱신한다. ESC로 끝낸 플레이는 FAILED 램프와 플레이 횟수만 반영한다(docs/adr/0014-play-records-sqlite.md).
