# 0018. 레인 커버(SUD+)·LIFT는 흰 숫자로 다루고 녹색 숫자를 고정한다

- 상태: 채택
- 날짜: 2026-12-05

## 배경

레인 커버와 LIFT가 없었다. LITONE5 AC7 스킨의 다음 요소도 움직이지 않았다.

- 커버 슬라이더(type 4)
- `#SRC_HIDDEN`·`#SRC_LIFT` 덮개
- op 270~272

IIDX 자료(https://keionkakimasen.hatenadiary.com/entry/2022/11/12/190000):

- START를 두 번 누르면 SUD+를 켜고 끈다. START를 누른 채 턴테이블을 돌리면 커버가 움직인다.
- 흰 숫자는 레인을 1000으로 본 가린 길이다.
- `BPM × HS × 녹색 = 174800 × (1000 − 흰 숫자) / 1000`
- FHS에서는 커버를 움직여도 녹색 숫자를 고정하고 HS를 다시 계산한다.
- LIFT는 플레이 전 옵션이다.

## 결정

- **상태.** `prismic-render`의 `LaneCover { sudden_plus, sudden_white, lift_white }`가 덮개 상태다.
  - 가린 길이는 SUD+(켰을 때)와 LIFT의 합이다.
  - 합이 1000 이상이면 SUD+ 길이를 0으로 한다. 레인이 다 가려지면 녹색 숫자가 뜻을 잃기 때문이다.
- **스크롤.**
  - 녹색 숫자는 가리지 않은 구간의 시간이다.
  - `lane_beats(green, bpm, cover)` = 보이는 beat ÷ (1 − 가린 길이/1000). 이 값이 레인 전체 길이에 해당하는 beat 수다(`visible_beats`를 바꿈).
  - HS 계산(`hi_speed`, `step_hi_speed`)에도 같은 항을 넣는다.
  - 커버를 움직이면 녹색 숫자는 그대로 두고 `set_visible_beats`만 다시 부른다.
- **LIFT.** beatoraja `LaneRenderer`·`LR2PlaySkinLoader`의 OFFSET_LIFT처럼 다음을 레인 길이(스킨 판정선 y) × LIFT만큼 올린다.
  - 판정선(`#DST_JUDGELINE`)
  - 노트 기준선(노트 바닥, CN 시작 고정 자리, 판정선 아래 자르는 선)
  - 마디선
  - `#SRC_HIDDEN`·`#SRC_LIFT` 덮개. `#SRC_HIDDEN`의 사라지는 선도 함께 올라간다.
  - 이 올림은 ADR 0023부터 DST 오프셋(LIFT = 3)으로 적용한다. 스킨이 DST에 다른 오프셋 id를 적었으면 그것도 더한다.
- **SUD+ 그림.** 스킨의 커버 슬라이더(type 4·5)에 `sudden_white/1000`을 준다(SUD+를 껐으면 0). beatoraja는 lanecover × (1 − lift)를 주는데, 흰 숫자가 레인 전체 기준이라 같은 값이다.
- **op.** 270(START 누름), 271(SUD+ 켬), 272(LIFT 켬)을 플레이 중 op로 둔다. HIDDEN+(273)는 구현하지 않아 거짓이다.
- **숫자.** 14(SUD+ 흰 숫자), 314(LIFT 흰 숫자). 310·311 HS는 가린 길이를 넣어 계산한다.
- **입력.** START는 지금처럼 메인 스레드의 SDL 키 이벤트로 받는다(ADR 0012).
  - START를 두 번 누르는 간격이 300ms 안이면 SUD+를 켜고 끈다. LIFT가 켜져 있어도 같다.
  - START를 누르고 있는 동안 반복 키 이벤트는 무시한다.
  - START를 누른 채 스크래치를 누르면(`PlayEvent::Lane`) 흰 숫자를 50 내린다. 레인을 다 가리게 되면 0으로 돌아간다. SUD+를 껐으면 아무 일도 하지 않는다. 판정과 키음은 그대로 처리한다.
  - 두 값(300ms, 50)은 IIDX 자료가 없어 사용자가 정했다.
- **설정.**
  - `[play] sudden_plus`·`sudden_white`·`lift_white`를 더한다. 범위 밖이면 경고하고 0으로 바꾼다.
  - 곡이 끝나면 녹색 숫자와 SUD+ 두 값만 `config.toml`을 다시 읽어 바꿔 쓴다(ADR 0012의 예외를 넓힘).
  - LIFT는 런처에서만 바꾼다.

## 결과

- 턴테이블을 돌리는 방향과 양으로 커버를 움직이지 않고, 누를 때마다 한 칸씩 내린다(사용자 결정). 위로 올리려면 끝까지 내려 0으로 돌아가야 한다.
- 스크래치 판정과 커버 조작이 같은 누름에서 일어난다. START를 누른 채 친 스크래치 노트도 판정한다.
- HIDDEN+와 `#SRC_HIDDEN`의 HIDDEN+ 덮개 높이는 0으로 둔다.
