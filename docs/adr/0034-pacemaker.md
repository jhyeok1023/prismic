# 0034. 페이스메이커(타깃 스코어)를 더한다

- 상태: 채택
- 날짜: 2026-12-08

## 배경

- LITONE5 플레이 스킨의 그래프 영역은 타깃 막대(바 그래프 114·115), 타깃 점수(121), 타깃과의 차이(153), 타깃 이름(문자 1)을 그리는데 값이 없어 0이나 빈 칸이었다.
- 결과 스킨도 타깃 점수(151), 차이(153), 비율(157), 타깃 갱신·동점 op(336·1336)를 쓴다.

사용자 결정:

- 타깃 목록은 LITONE5 곡 선택 스킨의 타깃 목록(beatoraja 기본 `targetlist`) 11개와 같게 한다: A-, A, A+, AA-, AA, AA+, AAA-, AAA, AAA+, MAX, NEXT. MY BEST는 스킨 목록에 칸이 없어 뺀다. 그래프 없음, PACEMAKER n%, 라이벌·전국 평균 같은 네트워크 타깃은 하지 않는다.
  - 처음에는 IIDX 공식 목록에서 MY BEST, AAA, AA, A, NEXT를 골랐으나, 곡 선택 스킨이 버튼 77로 11칸 목록을 그린다는 것을 확인하고 바꿨다.
- 곡 선택 패널 1(START)에서 스크래치로 고른다(IIDX: START를 누른 채 턴테이블).
- 플레이 화면과 결과 화면 모두에 넣는다.

## 결정

- **타깃.** 스킨 목록 순서(A- → … → MAX → NEXT → A-)로 돈다. 기본은 NEXT다(IIDX 기본인 "그래프 없음"은 구현하지 않는다).
  - 고정 단계: beatoraja `StaticTargetProperty`처럼 `ceil(최대 EX × n/27)`. A- 17, A 18, A+ 19, AA- 20, AA 21, AA+ 22, AAA- 23, AAA 24, AAA+ 25, MAX 27이다. A·AA·AAA는 DJ LEVEL 최소 점수(6/9·7/9·8/9)와 같아 `result::dj_level`의 경계와 맞는다. ±단계는 IIDX에 없는 beatoraja 단계다.
  - NEXT: A, A+, AA, AA+, AAA, AAA+, DJ AUTO(최대 EX) 중 최고 기록보다 높은 첫 단계. A+는 A·AA 중간(13/18), AA+는 15/18, AAA+는 AAA·최대 중간(17/18)이다. 최고 기록이 단계와 같을 때의 IIDX 자료가 없어 beatoraja `NextRankTargetProperty`처럼(`nowscore < target`) 다음 단계로 간다. 기록이 없으면 A다.
  - PACEMAKER NEXT+는 공식 도움말에 단계가 적혀 있지 않아 하지 않는다.
- **진행 중 타깃.** IIDX가 그래프를 어떻게 올리는지 자료가 없어 beatoraja `ScoreDataProperty.nowrivalscore`를 따른다: `타깃 × 판정한 노트 수 ÷ 노트 수`(내림). MY BEST의 기존 진행 값(`getNowBestScore`)과 같은 식이다.
- **계산 시점.** 타깃 점수와 이름은 곡을 읽을 때 한 번 정하고(`PlayInfo::with_target`), 결과 화면은 같은 값을 받는다. 이름은 `&'static str`이라 플레이 중에 할당하지 않는다. 스킨은 최고 기록을 읽기 전에 읽으므로 LR2 폰트 텍스처는 모든 타깃 이름의 글자를 넣어 고른다.
- **스킨 값.** beatoraja `SkinProperty` 번호를 쓴다.
  - 숫자 121·151(타깃 점수), 122·123·157·158(타깃 비율과 소수점 둘째 자리), 153(플레이: 현재 EX − 진행 중 타깃, 결과: 최종 EX − 타깃).
  - 바 그래프 114(진행 중 타깃 ÷ 최대 EX). 최종값 막대 113(최고 기록 최종)·115(타깃 최종)는 0이라 그리지 않는다. IIDX 스코어 그래프는 판정한 만큼만 올라가기 때문이다(사용자 결정). beatoraja는 최종 비율을 주고, LITONE5는 이것을 처음부터 목표 높이까지 그리는 반투명 테두리 박스로 그린다. 잘라 그리면 위 테두리가 잘리는 문제도 이 결정으로 함께 사라진다.
    - 고침(2026-12-23, 사용자 결정): `prismic-play` 스킨은 타깃의 최종 점수를 반투명 막대로 그린다. IIDX 34 ZINRAI 플레이 화면도 타깃 막대에만 최종 높이의 반투명 기둥을 세워 둔다(https://www.youtube.com/watch?v=mWOlm84JWPs). 스킨이 `target.ex ÷ score.max-ex`로 높이를 구하고, 113·115는 LITONE5 화면이 바뀌지 않게 0으로 둔다.
  - 문자 1(`STRING_RIVAL`): `PACEMAKER AAA-`, `PACEMAKER NEXT AA+`처럼 보여 준다.
  - 버튼 77(beatoraja 타깃 버튼): 스킨 목록에서의 위치(A- 0 … MAX 9, NEXT 10). 곡 선택 스킨은 이 값으로 목록 그림 칸을 고른다. 숫자 77(플레이 횟수)과 번호가 같아서, 버튼 값을 따로 주지 않으면 플레이 횟수 칸이 그려진다.
  - 결과 op 336(EX > 타깃), 1336(EX = 타깃).
- **패널 1.** 스크래치 키(`[keys] scratch`·`scratch2`)를 누르면 다음 타깃이다. 키보드 스크래치는 방향이 없어 한 방향으로만 돈다. 패널 1의 TARGET SCORE GRAPH 목록(버튼 77)이 따라 움직인다.
- **저장.** `[play] target`(`a-`·`a`·`a+`·`aa-`·`aa`·`aa+`·`aaa-`·`aaa`·`aaa+`·`max`·`next`, 기본 `next`). 모르는 값이면 경고하고 NEXT로 쓴다. 패널로 바꾸면 ADR 0024의 다른 값처럼 곡이 끝날 때와 게임을 끝낼 때 쓴다. 런처 UI는 없다.

## 결과

- 자기 최고 기록을 타깃으로 고를 수 없다. 최고 기록은 그래프의 BEST 막대(112·113)와 숫자 152로 따로 보인다.
- NEXT의 A+(13/18)와 고정 단계 A+(19/27)는 이름이 같지만 값이 다르다. NEXT는 IIDX 정의, 고정 단계는 beatoraja 정의다.
- 근거:
  - 타깃 목록·AAA 등의 정의·NEXT 단계: https://p.eagate.573.jp/game/2dx/31/howto/play/score_graph.html
  - 기본값: https://remywiki.com/Beatmania_IIDX
  - NEXT 경계 비교, 고정 비율 타깃의 올림: https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/TargetProperty.java
  - 진행 중 타깃: https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/ScoreDataProperty.java
  - 스킨 번호와 op: https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java , https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/property/BooleanPropertyFactory.java
