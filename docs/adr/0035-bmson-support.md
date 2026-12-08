# 0035. bmson을 지원한다

- 상태: 채택
- 날짜: 2026-12-08

## 배경

- 1.0.0은 `.bmson`을 범위에서 뺐다. BOF:22 "Neon Satellite"처럼 bmson으로만 배포되는 곡이 있어 지원한다.
- bmson은 JSON이고, 노트 위치를 pulse(`y`, 4분음표당 `resolution`)로 적는다.
- 사운드 채널 하나가 긴 오디오 파일(스템) 하나이고, 노트마다 그 파일의 한 구간을 재생한다(`c` 플래그). 예시 곡은 노트의 98%가 이어 재생이다. 지금까지 믹서는 키음을 항상 파일 처음부터 재생했다.

사용자 결정:

- JSON은 serde(derive)와 serde_json으로 읽는다.
- 구간은 디코딩한 파일을 공유하고 범위만 가리킨다(구간마다 복사하지 않는다).
- `total`은 명세대로 상대값으로 해석한다.
- beatoraja 확장 필드는 지원하지 않고 경고 로그만 남긴다.

## 결정

- **범위.** bmson 1.0.0의 `mode_hint`가 `beat-7k`(생략 시 기본값)인 차트만 읽는다. `beat-5k`는 `NotSevenKey`, `beat-10k`·`beat-14k`는 `NotSinglePlay`, 그 밖(`popn-9k` 등)은 `UnsupportedMode`로 거절한다. 확장자 `.bmson`(대소문자 무시)으로 BMS와 구별한다.
- **레인.** x 1–7은 1–7번 건반, 8은 스크래치, 0과 null은 BGM이다. 그 밖의 x는 경고하고 버린다.
- **시각.** beat = `y ÷ resolution`(0이나 null이면 240, 음수면 절댓값). BMS와 같은 beat 기준 타이밍 코어를 쓴다. 같은 pulse에서는 BPM 변경을 먼저 적용하고 그 BPM으로 STOP 길이(`duration` pulse)를 정한다. 0 이하의 BPM과 음수 STOP은 경고하고 버린다.
- **마디선.** `lines`가 있으면 그 위치를 쓴다. null이면 명세대로 마지막 오브젝트까지 4박마다 만든다(jbms-parser는 만들지 않는다).
- **롱노트.** `l > 0`이면 CN이고 끝 키음은 없다. 같은 레인에서 앞 노트와 같은 pulse이거나 롱노트 구간(끝 포함) 안에 있는 노트는 BGM으로 돌린다(jbms-parser와 같다).
- **키음 구간.** jbms-parser `BMSONDecoder`의 계산을 따른다.
  - 채널마다 노트를 y순으로 훑으며 재생 위치를 누적한다. `c`가 false면 위치를 0으로 되돌린다.
  - 같은 pulse를 건너뛴 다음 노트가 `c = true`면 그 노트까지가 길이다. 아니면 파일 끝까지 재생한다.
  - BGM 노트도 위치를 진행시킨다.
  - `Chart::keysounds`에 `KeysoundSlice { file, start_ns, length_ns }`로 남기고, 노트의 `KeysoundId`가 이것을 가리킨다. 같은 구간은 ID를 함께 쓴다. ID가 u16을 넘으면 이후 노트는 무음이다. BMS는 파일마다 파일 전체 구간 하나를 만들어 기존 의미를 유지한다.
- **믹서.** `KeysoundBank`가 디코딩한 파일과 프레임 단위 구간 목록을 함께 들고, 명령의 키음 인덱스는 구간 인덱스다. 구간 경계 프레임은 `시작 + 길이`를 한 번에 반올림해 이어지는 구간 사이에 틈이 생기지 않게 한다.
- **끊김 규칙.** 같은 키음 ID가 아니라 같은 파일이 다시 시작되면 이전 보이스를 끊는다. 파일 끝까지 재생하는 구간(다음 노트가 `c = false`)이 같은 채널의 다음 재생과 겹쳐 두 번 들리지 않게 하려는 것이다. BMS는 파일과 구간이 1:1이라 동작이 같다.
- **total.** `ChartTotal::PercentOfDefault`로 두고, 게이지 TOTAL은 `total ÷ 100 × 7.605N ÷ (0.01N + 6.5)`이다. 생략하면 100이고 음수는 절댓값이다. beatoraja는 bmson `total`을 BMS `#TOTAL`과 같은 절댓값으로 쓰지만, 그러면 예시 곡(982노트, total 100)의 회복량이 노트당 0.1%가 되어 명세 의도(100 = IIDX 기준)와 어긋난다.
- **메타.** 부제는 jbms-parser처럼 `subtitle [chart_name]`이다. 한 곡의 차트들이 제목이 같아 `chart_name`으로만 구별되기 때문이다. `level`은 플레이 레벨이고 난이도(BEGINNER 등)는 명세에 없어 비워 둔다. `subartists`는 ` / `로 잇는다. `eyecatch_image`는 STAGEFILE, `banner_image`는 BANNER, `preview_music`은 미리듣기다. `judge_rank`는 원값만 보관하고 판정에 쓰지 않는다.
- **BGA.** `bga_header`의 id로 이미지를 찾는다. `bga_events`는 기본 레이어, `layer_events`는 오버레이다. `poor_events`는 BMS POOR BGA처럼 읽지 않는다.
- **확장 필드.** `mine_channels`, `key_channels`, `scroll_events`, `info.ln_type`, 노트 `t`·`up`, `bga_sequence` 등 명세 밖 필드는 이름만 경고로 남기고 무시한다.

## 결과

- prismic-bms가 serde·serde_json에 의존한다.
- bmson 지뢰·숨은 노트·스크롤 속도 변경 확장은 동작하지 않는다.
- 같은 곡을 beatoraja와 prismic에서 치면 게이지 회복량이 다르다.
- 근거:
  - bmson 명세: https://bmson-spec.readthedocs.io/en/master/doc/index.html
  - jbms-parser `BMSONDecoder`: https://github.com/exch-bms2/jbms-parser/blob/master/src/bms/model/BMSONDecoder.java
  - beatoraja TOTAL 사용: https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/GrooveGauge.java
