# 0023. 플레이 스킨의 그래프·타이밍 표시·오프셋을 구현한다

- 상태: 채택
- 날짜: 2026-12-06

## 배경

ADR 0016 이후에도 플레이 스킨 로더는 다음 커맨드를 unsupported로 버렸다.

- `#SRC_NOTECHART_1P`, `#SRC_BPMCHART`, `#SRC_TIMING_1P`
- `#SRC_SLIDER_REFNUMBER`, `#SRC_BUTTON`, `#STRETCH`
- `#CUSTOMOFFSET`, `#SETOPTION`, `#JUDGETIMER`, `#FINISHMARGIN`
- BPM·STOP 선(`#SRC_LINE`·`#DST_LINE` 인덱스 2·4)

사용자 결정은 "`#IMAGESET`·`#SRC_IMAGESET`(beatoraja 확장)을 뺀 플레이 스킨 커맨드를 모두 구현한다"이다. PM 캐릭터와 2P·3P는 지원 범위 밖이라 뺀다. IIDX에는 이런 스킨 기능이 없으므로 모두 beatoraja 해석을 따른다.

## 결정

- **공용 파서.** 곡 선택 조립기의 노트 차트·BPM 차트·버튼·색 파서를 `prismic-skin`의 `assembler.rs`로 옮기고 플레이 조립기도 같이 쓴다(ADR 0016과 같은 방식).
- **노트 차트·BPM 차트.** 결과 화면 부품(`result_graph.rs`)을 그대로 쓴다.
  - 데이터는 곡 로드 때 `prismic_library::ChartDetails::of`로 만든다.
  - 판정 분포 열은 곡 시작 전에 잡은 `NoteDistribution`의 칸만 플레이 중에 올리고, 결과 화면 분포와 같은 값을 낸다.
  - 플레이 중에는 beatoraja처럼 지금 시각에 3px 흰 커서를 그린다.
- **타이밍 표시(`#SRC_TIMING_1P`).** beatoraja `SkinTimingVisualizer`를 따른다.
  - 칸 수는 2 × judge_width + 1이고, 가운데 → PGREAT…POOR 띠를 안쪽부터 그린다. 판정 창은 `prismic_judge::JUDGE_WINDOWS`에서 받고 숫자를 다시 쓰지 않는다. 10ms마다 alpha 0.25 격자선을 긋는다.
  - 최근 판정 100개를 선으로 그리고 FAST가 오른쪽이다. 오래될수록 흐려지고, draw_decay면 높이가 줄어 가운데로 모인다. POOR 이하(공POOR 포함)는 넣지 않는다.
  - 최근 판정은 `SkinState`의 고정 링 버퍼에 둔다. 플레이 중 할당은 없다.
- **BPM·STOP 선.** 스킨이 정의했을 때만 그린다. IIDX에는 이 선이 없으므로 beatoraja처럼 기본 선을 만들지 않는다. BPM 선은 타이밍 구간의 BPM이 앞 구간과 다른 곳, STOP 선은 `chart.stops` 위치이고 beat 축에서 마디선과 같이 스크롤한다. 홀수(2P)·6·7(TIME 선) 인덱스는 계속 경고한다.
- **`#SRC_SLIDER_REFNUMBER`.** 숫자 값 v를 `|v − min| / (max − min)`으로 0~1에 넣는다. min > max면 범위를 뒤집는다(beatoraja `RateProperty`).
- **`#SRC_BUTTON`.** 버튼 값은 숫자와 번호 공간이 다르다(beatoraja에서 72는 버튼으로 BGA, 숫자로 최대 점수다). 그래서 `PlaySource`·`SelectSource`에 `button`을 따로 두고 기본은 숫자 값이다. HS-FIX(55)는 1(STARTBPM)이다. prismic의 녹색 숫자는 곡 시작 BPM 기준이기 때문이다.
- **`#STRETCH`.** 곡 선택과 같이 `#DST_IMAGE`에만 붙인다.
- **`#CUSTOMOFFSET`·DST 오프셋.**
  - DST 21열부터를 오프셋 id로 읽고, 로더가 beatoraja처럼 기본 id를 붙인다: 판정선·LIFT = LIFT(3), 덮개 = LIFT + HIDDEN_COVER(5), 판정 문자·콤보 = JUDGE(32) + LIFT, 노트 = NOTES(30).
  - 값은 사용자 오프셋(설정 `[skin.<화면>] offsets`, ADR 0024)과 런타임 오프셋의 합이다. 런타임은 LIFT = 레인 길이 × LIFT 비율만큼 위로, LANECOVER(4) = SUD+ 높이만큼 아래로, HIDDEN_COVER = 0이다. LIFT를 따로 처리하던 코드(ADR 0018)는 이 경로로 옮겼다.
  - 적용은 beatoraja `SkinObject`를 따른다: y는 위가 양수, w·h는 가운데를 기준으로 늘고, alpha는 0~1 값에 더한다. 기준 위치에 상대적으로 그리는 콤보 숫자는 크기만 더한다.
  - 플레이 스킨의 내장 오프셋(All·Notes·Judge·Judge Detail)도 beatoraja `LR2SkinHeaderLoader`처럼 헤더에 덧붙인다.
- **`#SETOPTION`.** 활성 `#IF` 블록 안에서만 op를 쓰고, 뒤에 나오는 `#IF`가 그 값을 본다.
- **`#JUDGETIMER`.** 폭탄 타이머를 켜는 가장 나쁜 판정이다(기본 1 = GREAT까지).
- **`#FINISHMARGIN`.** 판정과 믹서가 끝난 시각부터 이만큼 기다려 페이드아웃 타이머를 켠다(beatoraja `BMSPlayer` STATE_FINISHED). ADR 0017을 고쳤다.
- **무시.** `#DST_NOTE2`·`#DST_NOTE_EXPANSION_RATE`는 beatoraja 주석상 PMS 전용이라 경고 없이 버린다.
- **빈 값.** 커버 켬/끔·BPM별 듀레이션(1312~1327)을 채운다. 녹색 숫자처럼 LIFT를 뺀 길이다.

## 결과

- LITONE5 AC7에서 남는 unsupported 경고는 `#IMAGESET`·`#SRC_IMAGESET`·PM·2P/3P·TIME 선뿐이다.
- 노트 차트는 곡 길이(초)만큼 열이 생기므로 스프라이트 몫을 곡마다 계산해 미리 잡는다(`skin_budget.rs`).
- 근거:
  - https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2PlaySkinLoader.java
  - https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinTimingVisualizer.java
  - https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinObject.java
  - https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/BMSPlayer.java
