# 0020. 스캔 때 차트를 전부 읽어 곡 선택에 차트 정보를 보여주고, 곡 바를 미끄러지게 움직인다

- 상태: 채택
- 날짜: 2026-12-05

## 배경

ADR 0007의 곡 선택 화면은 헤더만 읽어서 노트 수, BPM 범위, 곡 길이, LN 여부, BPM 변화 op를 몰랐다. 곡 바는 곡을 옮기면 바로 다음 칸으로 갔다. LITONE5 `Select` 스킨에는 아직 처리하지 않는 것이 남아 있었다.

- 숫자: 74(노트 수), 90~92(BPM), 350~353(종류별 노트 수), 364·365(평균 밀도), 368(TOTAL), 1163·1164(곡 길이)
- op: 172·173(LN), 176·177(BPM 변화)
- 커맨드: `#SRC_NOTECHART`, `#SRC_BPMCHART`, `#SRC_SLIDER`, `#SRC_BAR_MY_LAMP`, `#SRC_BAR_RIVAL_LAMP`, `#SRC_BAR_TROPHY`, `#SRC_BAR_GRAPH`
- `#SRC_BAR_LABEL`은 읽었지만 그리지 않았다.

검토한 선택지:

| 항목 | 선택지 | 판단 |
|---|---|---|
| 차트 정보 | 부팅 스캔 때 전체 로드 | 모든 바에 라벨을 붙일 수 있고 구조가 단순하다. 부팅이 느려진다 |
| | 고른 차트만 백그라운드 로드 | 부팅은 그대로다. 값이 늦게 나오고, 고르지 않은 바에는 라벨을 못 붙인다 |
| | 디스크 캐시 | 가장 빠르다. 형식과 무효화 규칙을 정해야 한다 |

폴더 바와 패널(START/SELECT)은 이번 범위 밖이다(사용자 결정). 폴더 바와 `#SRC_BAR_GRAPH`는 ADR 0021에서 구현했다.

## 결정

- **스캔.** 사용자가 부팅 스캔 때 전체 로드를 골랐다. 캐시는 두지 않는다.
  - `prismic_bms::load_library_chart(path, seed)`가 파일을 한 번 읽고, 같은 `#RANDOM` 평가 결과로 DP 검사(1P 채널 있음, 2P 채널 없음)와 전체 변환을 한다. 원래 쓰던 `load_chart_header`는 지웠다.
  - 헤더와 노트를 따로 읽으면 `#IF` 안의 제목과 노트가 서로 다른 분기에서 나올 수 있다.
  - 시드는 고정(`LIBRARY_RANDOM_SEED` = 0)이다. `#RANDOM` 차트의 목록 정보는 실행할 때마다 같은 분기 하나를 보여준다. 플레이는 지금처럼 새 시드로 읽으므로 실제 노트와 다를 수 있다.
  - `prismic_library::ChartDetails`에 요약만 남기고 `Chart`는 버린다. 차트가 늘어도 메모리는 차트마다 요약 크기만 는다.
- **정의를 한곳에 둔다.**
  - 곡 길이(`song_length_ns`), BPM 범위(`bpm_range`), 노트 종류별 초당 분포(`note_types_per_second`)는 `prismic-library`로 옮겼다. 플레이·결과 화면도 이 함수를 쓴다.
  - 노트 수와 TOTAL은 게이지와 같은 `prismic_judge::judged_note_count`·`chart_total`이다. 이를 위해 `prismic-library`가 `prismic-judge`에 의존한다(둘 다 SDL에 의존하지 않는다).
  - BPM 그래프 점(`SpeedChange`)은 `prismic-library`와 `prismic-render`가 같이 쓰므로 `prismic-bms`에 둔다.
- **값 정의.** beatoraja `SongInformation`·`IntegerPropertyFactory`를 따른다. IIDX 화면에 없는 스킨 값이다.
  - 350~353은 건반 일반, 건반 LN, 스크래치 일반, 스크래치 LN 노트 수다. CN은 2개로 세므로 합이 74와 같다. 지뢰(354)는 beatoraja에도 숫자가 없다.
  - main BPM은 판정 대상 노트가 가장 많은 BPM이다. beatoraja는 같은 수일 때 `HashMap` 순회 순서를 따르지만, 여기서는 먼저 나온 BPM을 고른다(CLAUDE.md: 결과가 순회 순서에 좌우되면 안 된다).
  - 평균 밀도는 (노트 수 ÷ 열 수 ÷ 4)보다 적은 초를 뺀 1초당 노트 수다. 곡 선택 노트 분포의 CN 처리는 결과 화면과 같다(ADR 0019).
  - BPM 그래프의 속도 목록에서 STOP은 0이고, 마지막 항목은 곡 길이에 둔다.
- **스킨.** 곡 선택 계열 조립기를 다음과 같이 바꿨다.
  - `#SRC/DST_NOTECHART`는 열 배치가 `_1P`와 같아 같은 처리로 받는다(`LR2SelectSkinLoader`).
  - `#SRC_BPMCHART`는 `SelectObject::BpmChart`가 된다. 그리기는 `SkinBPMGraph.updateTexture`와 같은 사각형을 텍스처로 굽지 않고 매 프레임 흰 1x1로 칠한다. 세로축은 main BPM 대비 1/8~8배의 log10, 가로 끝은 곡 길이 + 1초이고, delay 동안 왼쪽부터 드러난다.
  - `#SRC_SLIDER`는 플레이 스킨과 같은 파서·그리기를 쓰고, 값 1은 `고른 곡 번호 ÷ 곡 수`다(`BarManager.getSelectedPosition`). 마우스 드래그는 없다.
  - `#SRC_BAR_MY_LAMP`: 라이벌이 없으므로 `BarRenderer.getPlayerLamp(rivalSelected = false)`처럼 `#SRC_BAR_LAMP`를 먼저 쓰고, 없는 번호에만 쓴다.
  - 라벨: CN이 있으면 라벨 3(없으면 0), 그다음 지뢰 2, 랜덤 1 순서로 그린다(`BarRenderer`).
  - `#SRC_BAR_RIVAL_LAMP`(라이벌 없음), `#SRC_BAR_TROPHY`(코스 바 전용), `#SRC_BAR_GRAPH`(폴더 바 램프 분포 전용)는 그릴 대상이 없어 경고 없이 무시한다. 폴더나 코스를 구현할 때 다시 연다.
- **바 스크롤.** beatoraja `BarRenderer.input`·`prepare`를 따른다.
  - Up/Down을 처음 누르면 한 칸 움직인다. 누르고 있으면 300ms 뒤부터 50ms마다 한 칸씩 움직인다(beatoraja `Config` 기본값, 설정 파일에는 넣지 않았다).
  - OS 키 반복은 무시하고 SDL 누름·뗌으로 누르고 있는지만 본다.
  - 움직이는 동안 각 칸은 움직임이 끝날 때까지 남은 비율만큼 이웃 칸(다음 곡이면 +1 칸, 앞 곡이면 −1 칸) 자리 쪽으로 옮겨 그린다. 이웃 칸이 가운데 칸이면 ON 자리를 쓴다.

## 결과

- 차트 112개(목록 92개)에서 전체 로드 스캔은 release 빌드 약 80ms, debug 빌드 약 0.9초다. 헤더 스캔은 약 8ms였다. 곡이 많아져 부팅이 길어지면 캐시를 더한다.
- 전체 로드는 범위 밖 채널·커맨드 경고를 차트마다 남기므로 부팅 로그가 길어질 수 있다.
- `#RANDOM` 차트의 노트 수와 그래프는 고정 시드 분기 기준이다.
- 숫자 360~363(최고·끝 밀도), 판정 op 180~183은 아직 없다. `#RANK`를 무시하므로(CLAUDE.md) 판정 op는 켤 근거가 없다.
