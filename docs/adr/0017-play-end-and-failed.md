# 0017. 곡 끝·FAILED 연출은 beatoraja 상태 전이를 따른다

- 상태: 채택
- 날짜: 2026-12-05

## 배경

곡이 끝나면 페이드아웃 없이 곧바로 결과 화면으로 갔다. ESC도 바로 끝냈다. 그래서 스킨의 다음 연출이 하나도 나오지 않았다.

- 페이드아웃(타이머 2)
- FAILED(타이머 3, LITONE5 `csv/common/failed.csv`)
- 풀콤보(타이머 48)
- 리듬(140)·콤보(446) 타이머

IIDX의 곡 끝 대기 시간과 중단 연출 시간은 자료를 찾지 못했다. 사용자 결정으로 beatoraja 관례를 따른다.

## 결정

beatoraja `BMSPlayer`의 STATE_PLAY → STATE_FINISHED / STATE_FAILED 전이를 따른다.

- **곡 끝.**
  - 조건: 믹서가 끝났고 입력 스레드가 모든 노트를 판정했다(지금까지와 같다).
  - 페이드아웃 타이머를 켜고, 스킨 `#FADEOUT` ms 뒤에 결과로 간다.
  - 판정과 믹서가 끝난 뒤 스킨 `#FINISHMARGIN` ms를 더 기다린 다음 페이드아웃 타이머를 켠다(beatoraja STATE_FINISHED, ADR 0023). 처음에는 LR2 스킨에서 0이라 무시했지만, LR2 스킨도 `#FINISHMARGIN`을 쓸 수 있어 바꿨다.
- **ESC.**
  - 노트가 남았으면 FAILED 타이머를 켠다. 그리고 판정을 멈추고(입력 스레드 종료), 믹서에 `StopTimeline`·`StopAllVoices`를 보낸다. 스킨 `#CLOSE` ms 뒤에 FAILED 결과로 간다.
  - 노트를 다 판정한 뒤의 ESC는 곡 끝과 같이 페이드아웃이다. beatoraja `stopPlay`가 노트 끝 뒤에는 STATE_FINISHED로 가는 것을 따른다.
  - 연출 중에 ESC를 다시 누르면 연출을 건너뛰고 바로 끝낸다. beatoraja는 두 번째 ESC를 무시하지만, 긴 `#CLOSE`를 기다리지 않게 하려고 바꿨다.
  - 오디오가 시작하기 전의 ESC는 기다리지 않고 바로 끝낸다.
- **스킨이 없으면** `#FADEOUT`·`#CLOSE`를 0으로 보고 바로 끝낸다.
- **풀콤보(48).** 판정한 노트 수가 총 노트 수(CN은 2개)와 같고 BAD·POOR가 없을 때, 마지막 판정 시각에 켠다. 空POOR는 콤보를 끊지 않으므로 보지 않는다.
- **콤보(446).** 콤보가 이어지는 판정(PGREAT~GOOD)마다 다시 켠다.
- **리듬(140).**
  - beatoraja `RhythmTimerProcessor`는 마디선마다 다시 시작한다. 경과 시간은 `deltatime × (100 − BPM/60)/100`으로 누적한다.
  - 이 식은 BPM이 높을수록 오히려 느려지는 등 의도가 분명하지 않다. 그래서 "마디선에서 다시 시작하고, 1 beat에 1000ms 흐른다"로 바꿨다.
  - 시각이 아니라 beat로 재므로 STOP 동안 멈춘다.
- `PlaySession::update`는 `PlayStatus { Playing, Finished }`를 돌려준다. 앱은 `Finished`일 때만 `finish`를 부른다.

## 결과

- FAILED 연출 동안 판정과 키음이 멈춘다. 스킨 그림(BGA·노트)은 차트 시각을 따라 계속 움직인다. 오디오 시계는 멈추지 않는다.
- 리듬 타이머는 beatoraja와 값이 다르다. 이 타이머로 박자에 맞춰 움직이는 스킨 오브젝트는 마디 안에서 beat에 비례해 움직인다.
- 근거: https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/BMSPlayer.java, https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/RhythmTimerProcessor.java
