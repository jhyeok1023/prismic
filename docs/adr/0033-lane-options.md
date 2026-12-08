# 0033. 배치 옵션(RANDOM 등)과 `#IMAGESET`을 더한다

- 상태: 채택
- 날짜: 2026-12-08

## 배경

- 곡 선택에서 START(Tab)로 여는 패널 1에 쓸 수 있는 항목이 없었다. LITONE5 곡 선택 스킨의 패널 1은
  `#SRC_IMAGESET`으로 RANDOM(버튼 42), GAUGE(40), HS-FIX(55), DP 옵션(54)을 그리는데, `#IMAGESET`·`#SRC_IMAGESET`을
  지원하지 않아 아무것도 그려지지 않았다.
- 패널 1에 붙어 있던 기능은 HS ±0.25(ADR 0024)뿐이었고, 이 스킨은 패널 1에 HS를 표시하지 않는다.
- 배치 옵션은 플레이에도 없었다.

사용자 결정:

- 배치 옵션을 플레이까지 구현한다. 키 배치는 IIDX를 따른다.
- S-RANDOM은 beatoraja를 그대로 따른다(CN 레인 고정과 연타 회피).
- 고른 옵션은 `config.toml`에 남긴다.
- 곡 선택 패널 1의 HS 변경은 없앤다. IIDX 일반 옵션 화면에도 HS가 없고, HS는 플레이 중 START+건반으로 바꾼다(ADR 0012).
- 기록은 옵션을 구분하지 않는다.

## 결정

- **옵션.** OFF, RANDOM, R-RANDOM, S-RANDOM, MIRROR. 순서는 IIDX 옵션 화면의 위에서 아래 순서이고, 스크래치는 어느 옵션에서도 움직이지 않는다.
  - MIRROR: n번 건반 → 8−n번 건반.
  - RANDOM: 1~7번 건반의 순열 하나를 차트 전체에 쓴다.
  - R-RANDOM: 정규 배치를 1~6칸 돌린 6가지와 미러 배치를 1~6칸 돌린 6가지 중 하나다. 정규·미러 자체는 나오지 않는다.
  - S-RANDOM(IIDX 자료 없음, beatoraja `SRandomizer`): 같은 시각의 노트(지뢰·보이지 않는 노트 포함)마다 레인을 1:1로 새로 뽑는다.
    - 롱노트는 끝 시각까지(끝 시각 포함) 원래·새 레인을 묶어 두고 다른 노트에 주지 않는다.
    - 노트는 마지막 노트가 40ms보다 오래 전인 레인에 먼저 놓는다. 모자라면 가장 오래 쉰 레인에 놓는다.
    - 지뢰와 빈 레인은 남은 레인을 받고 연타 계산에 넣지 않는다.
- **적용.** `prismic_bms::apply_lane_option`이 곡 로드 직후 차트의 노트·보이지 않는 노트 레인을 바꾸고 `(time_ns, lane)`로 다시 정렬한다. 판정·렌더·오토플레이는 바뀐 차트만 본다.
  - 난수는 `#RANDOM`과 같은 SplitMix64를 쓰지만 시드를 따로 뽑는다. `#RANDOM` 결과와 뽑는 순서는 바뀌지 않는다.
  - 시드는 플레이마다 새로 뽑고 남기지 않는다.
- **패널 1.** IIDX 옵션 화면처럼 SW1(1번, 흰 건반)은 아래(다음 옵션), SW2(2번, 검은 건반)는 위(이전 옵션)이고 끝에서 순환한다. 순환은 IIDX SW7과 beatoraja를 따른 것이다(SW1·SW2의 순환 자료는 없다). 나머지 건반에는 기능이 없다.
- **저장.** `[play] lane_option`(`off`·`random`·`r-random`·`s-random`·`mirror`, 기본 `off`)이다. 모르는 값이면 경고하고 OFF로 쓴다. 패널로 바꾸면 ADR 0024의 다른 값처럼 곡이 끝날 때와 게임을 끝낼 때 쓴다. 런처 UI는 없다.
- **기록.** 옵션을 구분하지 않고 최고 기록에 반영한다. DB 스키마는 그대로다. IIDX에서 점수를 저장하지 않는 것은 EXTRA 옵션과 RANDOM+·MIRROR+뿐이고, 공식 스코어 CSV에도 옵션 필드가 없다.
- **스킨 값.**
  - 버튼 42는 beatoraja `Random` 순서다: OFF 0, MIRROR 1, RANDOM 2, R-RANDOM 3, S-RANDOM 4. 곡 선택·플레이·결과 화면이 같은 값을 쓴다.
  - 버튼 43(2P)·54(DP)는 0이다.
  - 곡 선택의 버튼 40(게이지)은 NORMAL만 구현하므로 beatoraja `GrooveGauge.NORMAL`(2)이다.
- **`#IMAGESET`·`#SRC_IMAGESET`(곡 선택 스킨만).**
  - `#IMAGESET,_,gr,x,y,w,h,divx,divy`는 `#SRC_IMAGE`와 같은 소스 하나를 목록에 더한다. 읽지 못한 줄은 건너뛰고, 뒤 인덱스는 beatoraja처럼 하나씩 당겨진다.
  - `#SRC_IMAGESET,cycle,timer,ref,count,index…`는 값 `ref`로 소스를 고르고, 뒤따르는 `#DST_IMAGE`가 위치를 정한다.
    - 값이 없거나 음수면 그리지 않고, 소스 수 이상이면 첫 소스를 쓴다.
    - 소스 안 프레임은 `cycle`·`timer`로 돈다.
    - 없는 인덱스를 가리키면 경고하고 그 오브젝트를 버린다(beatoraja는 로드가 실패한다).
  - 플레이·결과 스킨의 `#IMAGESET`은 지원하지 않는다.

## 결과

- 곡 선택에서 HS를 바꿀 수 없다.
- 같은 배치를 다시 칠 수 없다(셔플 시드를 남기지 않는다).
- `#SRC_IMAGESET`에 `#STRETCH`가 붙으면 늘이기는 적용하지 않고 미지원 경고만 남긴다.
- 근거:
  - IIDX 31 옵션 도움말(배치 옵션, SW1·SW2, 검은/흰 건반, 스크래치 고정): https://p.eagate.573.jp/game/2dx/31/howto/play/option.html
  - OFF와 점수 저장 예외: https://remywiki.com/Beatmania_IIDX
  - R-RANDOM 12패턴: http://sion-lab.net/glossary/bm2dx , https://www.nicovideo.jp/watch/sm25594341
  - 스코어 CSV 필드: https://bemaniwiki.com/?beatmania+IIDX+31+EPOLIS/e-amusement
  - S-RANDOM: https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/pattern/Randomizer.java
  - R-RANDOM 비교: https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/pattern/LaneShuffleModifier.java
  - `#IMAGESET`: https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/lr2/LR2SkinCSVLoader.java , https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinSourceImage.java
