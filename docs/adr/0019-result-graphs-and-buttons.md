# 0019. 결과 화면의 게이지·노트 분포 그래프, 버튼, `#STRETCH`, 빠진 숫자를 그린다

- 상태: 채택
- 날짜: 2026-12-05

## 배경

ADR 0009는 결과 화면의 게이지 그래프, 노트 분포 그래프, 버튼, `#STRETCH`를 미루고 unsupported 경고만 남겼다. LITONE5 `Result/csv`는 이것들을 모두 쓴다.

- `graph.csv`: `#SRC_GAUGECHART_1P`, `#SRC_BUTTON` 42/43/54, `#STRETCH,6`
- `reverseside.csv`: `#SRC_NOTECHART_1P` 0/1/2
- `score.csv`: `#SRC_BUTTON` 370/371
- `result.csv`: 배경 `#STRETCH,3`

숫자 21~26(현재 시각), 370/371(클리어 램프), 372~377(판정 차이 통계)도 값이 없어 그려지지 않았다.

## 결정

범위, ESC 그래프 처리, `chrono` 추가는 사용자가 정했다. 해석은 beatoraja를 따른다(IIDX에 해당 자료가 없는 스킨 기능이다).

- **파싱.** 곡 선택 계열 조립기(곡 선택·결정·결과 공용)에 `SelectObject::GaugeChart`·`NoteChart`·`ImageIndex`를 더한다(`LR2ResultSkinLoader`, `LR2SkinCSVLoader`).
  - 그래프는 SRC 이미지를 쓰지 않고 흰 1x1(시스템 이미지 111)을 색으로 칠해 그린다.
  - 그래프 DST는 DST 폭·높이 대신 SRC의 그래프 크기(11·12번 열)를 쓰고, DST y를 그래프 **아래 변**으로 읽는다(beatoraja `y = 높이 − values[4]`). LITONE5 프레임 이미지 안에 들어가는 것으로 확인했다.
  - `#SRC_BUTTON`은 마우스 입력이 없으므로 값으로 칸을 고르는 그림(`ImageIndex`)으로만 쓴다. 15번 열이 양수면 칸을 값 수만큼 묶고 묶음 안에서 애니메이션한다.
  - `#STRETCH`는 beatoraja처럼 `#DST_IMAGE`에만 붙는다. 번호 0~10은 `StretchType`과 같고 범위 밖(−1)은 기본(늘이기)이다. 플레이 스킨 조립기는 바꾸지 않았다.
- **그리기.** `prismic-render`의 `result_graph` 모듈. 값은 `SelectSource::gauge_history`·`note_distribution`(기본 구현은 빈 값)으로 받는다.
  - 게이지: `SkinGaugeGraphObject`의 NORMAL 색(그룹 2)으로 경계 위·아래 바탕과 계단선을 그린다. x는 시각 ÷ 곡 길이다.
  - 노트 분포: `SkinNoteDistributionGraph`처럼 1초 한 열, 노트 한 칸(5px 중 4px), 세로 20칸부터 10단위로 늘려 100칸까지. `no_gap`이면 분류마다 사각형 하나로 합친다.
  - 둘 다 DST 타이머 기준 `delay`만큼 왼쪽부터 드러난다.
- **플레이 중 기록.** `PlayLog`(`src/result.rs`)를 곡 시작 전에 다 잡아 두고 플레이 중에는 늘리지 않는다.
  - 게이지는 차트 시각 500ms마다 한 번, 한 프레임에 많아야 하나(beatoraja `BMSPlayer.render`). 곡 길이(마지막 노트, CN은 끝)를 넘으면 멈춘다.
  - ESC로 중단하면 그 뒤는 기록하지 않아 그래프 선이 거기서 끝난다. beatoraja는 0으로 채우지만 사용자가 정했다.
  - 노트마다(CN은 시작·끝 따로) 판정과 판정 차이를 남긴다. 空POOR는 노트에 붙지 않아 뺀다.
- **노트 분포 분류.** CN은 시작과 끝을 모두 판정하므로 beatoraja의 `ignoreLNEnd`가 참인 경우를 따른다: 몸통은 시작~끝 초에 세고 끝 초에서는 몸통 대신 끝으로 센다. 판정 분포는 지뢰를 빼고 판정 없음 0, PGREAT 1 … POOR 5. FAST/SLOW는 GREAT~POOR의 SLOW를 +4 칸에 둔다(판정 차이 0은 FAST).
- **숫자.**
  - 21~26: 결과를 만든 순간의 로컬 시각. 표준 라이브러리에 시간대 변환이 없고, sdl3 0.23은 `SDL_TimeToDateTime`을 감싸지 않으며, 본 바이너리는 unsafe 금지라 `chrono`(`clock`만)를 더했다.
  - 370/371: beatoraja `ClearType` 번호. 게이지가 NORMAL뿐이라 CLEAR는 5, FULL COMBO는 8이다. 371은 이전 최고 기록 램프다.
  - 372/373: 이름은 duration이지만 beatoraja 값은 판정 차이 절댓값의 평균이다. POOR와 판정 없는 노트는 1초로 세고 판정 대상 노트 수로 나눈다(`AbstractJudgeManager.completeScoreStatistics`).
  - 374~377: PGREAT~BAD의 판정 차이(ms 정수, FAST 양수, ±150ms 안)의 평균과 모표준편차(`TimingDistribution`).
  - 버튼 42/43/54(랜덤·DP 옵션)는 레인 옵션이 없으므로 늘 0(OFF)이다.
  - op 182(판정 NORMAL)는 플레이 화면처럼 참이다(ADR 0016).
- 이 ADR은 ADR 0009의 "게이지 그래프와 노트 분포 그래프는 이번에 구현하지 않는다"를 대체한다.

## 결과

- 결과 화면 스프라이트가 그래프마다 수백 개 늘어난다(게이지는 샘플마다 최대 3개, 노트 분포는 `no_gap`이 아니면 노트마다 1개). 스프라이트 용량(32768)으로 충분하다.
- 노트 분포 열 수는 곡 길이로 정하므로 BGM만 남은 곡 끝은 그래프에 없다(beatoraja는 모델의 마지막 시각을 쓴다).
- 그래프 색은 beatoraja 기본값으로 고정이다. 스킨이 색을 바꾸는 beatoraja 확장은 읽지 않는다.
