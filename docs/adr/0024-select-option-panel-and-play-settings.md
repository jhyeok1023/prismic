# 0024. 곡 선택 옵션 패널과 플레이 설정을 더한다

- 상태: 채택
- 날짜: 2026-12-06

## 배경

- 판정 오프셋·디스플레이 오프셋·오토플레이는 `src/main.rs` 상수였고, BGA를 끌 수 없었다.
- LR2 곡 선택 스킨에는 옵션 패널(op 21~23, 타이머 21~23·31~33)이 있는데 열 방법이 없었다.
- `#CUSTOMOFFSET`(ADR 0023)은 값을 둘 곳이 필요했다.
- 곡 선택 바 그래프 중 DJ LEVEL 분포(`#SRC_BAR_GRAPH` 종류 1)가 없었다(ADR 0021).

사용자 결정:

- 패널은 틀과 지금 있는 기능만 만들고, 키를 누르고 있는 동안 열린다.
- 새 설정은 모두 `[play]`에 둔다. 오프셋은 `[skin.<화면>] offsets` 테이블에 두고 런처에서 고친다.

## 결정

- **설정.**
  - `[play]`: `judge_offset_ms`(기본 0), `display_offset_ms`(기본 0), `autoplay`(false), `bga`(true), `panel_start_key`(`"Tab"`), `panel_select_key`(`"Q"`).
  - 오프셋 범위는 ±99ms이고, 벗어나면 0으로 고친다. 디스플레이 오프셋도 같은 범위를 쓴다.
  - 패널 키는 SDL 키 이름이고, 레인 기본 키(LShift·S·D·F·Space·J·K·L)와 겹치지 않는 키를 기본으로 했다. 모르는 이름이면 경고하고 기본 키를 쓴다.
  - `[skin.<화면>] offsets`: 오프셋 이름 → `{x, y, w, h, r, a}`. 런처는 스킨 헤더가 허용한 축만 보여 준다.
- **BGA 끄기.** 곡 로드에서 BGA 파일을 읽지 않고(디코딩도 그리기도 없다), 스킨 op는 41(BGA ON) 대신 40(BGA OFF)을 켠다. 곡 선택 버튼 72는 beatoraja `Config`처럼 켬 0, 끔 2다.
- **옵션 패널.** beatoraja `MusicSelectInputProcessor`를 따른다. START만 누르고 있으면 패널 1, SELECT만이면 2, 둘 다면 3이 열리고, 떼면 닫힌다.
  - 패널이 바뀌면 앞 패널의 닫힘 타이머(31~33)를 켜고 열림 타이머(21~23)를 끄며, 새 패널은 반대로 한다(beatoraja `MusicSelector.setPanelState`). op 21~23은 그 패널이 열려 있을 때 참이다.
  - 패널이 열린 동안에는 곡 이동·폴더 열기·결정을 막는다.
  - 곡 선택은 evdev·Raw Input을 열지 않으므로 건반은 플레이 기본 키 배치(`DEFAULT_KEYBOARD_BINDINGS`)를 SDL 키로 받는다.
  - 패널 1: 검은 건반 HS +0.25, 흰 건반 −0.25. 플레이 중 START+건반(ADR 0012)과 같은 규칙이고, 기준 BPM은 고른 차트의 곡 시작 BPM이다. **0033에서 배치 옵션으로 바뀌었다.**
  - 패널 3: 1번 건반 BGA 켬/끔, 3번 건반 판정 오프셋 −1ms, 5번 건반 +1ms. 이 배치는 IIDX 자료가 없어 사용자가 정했다.
  - 패널 2: 붙인 기능이 없어 열리기만 한다.
  - 곡 선택 숫자 12(판정 오프셋), 312·313(듀레이션 ms·녹색 숫자), 310·311(HS)이 바뀐 값을 보여 준다.
- **쓰기.** 패널로 바꾼 녹색 숫자·판정 오프셋·BGA는 다음 곡부터 쓴다. 곡이 끝날 때와 게임을 끝낼 때 ADR 0012처럼 `config.toml`을 다시 읽어 그 값만 바꿔 쓴다.
- **DJ LEVEL 분포.** beatoraja `DirectoryBar`처럼 차트마다 28칸 중 하나에 센다. 기록이 없으면 0, 있으면 `min(EX × 27 / (노트 수 × 2), 27)`이다. 칸 27부터 0까지 왼쪽에서 오른쪽으로 그린다(`SkinDistributionGraph`). 스킨에는 바 그래프가 하나뿐이고 마지막 `#SRC_BAR_GRAPH`가 이긴다.

## 결과

- "게임은 설정을 읽기만 한다"(0005)의 예외에 판정 오프셋과 BGA가 더해졌다.
- 디스플레이 오프셋과 오토플레이는 런처에서만 바꾼다.
- 창에 포커스가 없으면 패널 키가 먹지 않는다(SDL 키 이벤트). 레인 키 배치를 바꾸는 설정이 생기면 패널 건반도 그것을 따라야 한다.
- 근거:
  - https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/MusicSelectInputProcessor.java
  - https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/MusicSelector.java
  - https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/bar/DirectoryBar.java
