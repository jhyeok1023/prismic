# 0016. 플레이 스킨의 숫자·글자·막대·슬라이더를 곡 선택과 같은 부품으로 그린다

- 상태: 채택
- 날짜: 2026-12-05

## 배경

LITONE5 `Play/AC7.lr2skin` 기준으로 플레이 화면에서 빠진 것이 많았다.

- 숫자는 게이지(107·407)만 값이 있었다. SRC_NUMBER 283줄 중 대부분이 보이지 않았다.
- 다음 커맨드는 unsupported로 버려졌다.
  - `#SRC_TEXT`·`#LR2FONT`·`#SRC_BARGRAPH`
  - `#SRC_SLIDER`·`#SRC_HIDDEN`·`#SRC_LIFT`
  - 시스템 이미지(gr 100/101/110/111)

곡 선택·결과 화면은 숫자·글자·막대 그래프·시스템 이미지를 이미 그린다(`select.rs`, `select_draw.rs`). 같은 해석을 플레이에도 써야 한다.

## 결정

- **파싱.** 곡 선택 조립기에 있던 코드를 `prismic-skin`의 `assembler.rs` 공용 함수로 옮기고, 플레이 조립기도 같이 쓴다.
  - 옮긴 것: `#LR2FONT`, `#SRC_TEXT`, `#SRC_BARGRAPH`, 시스템 이미지 자리 만들기
  - 새로 읽는 것: `#SRC_SLIDER`(`Slider`), `#SRC_HIDDEN`·`#SRC_LIFT`(`HiddenCover`). 해석은 beatoraja `LR2SkinCSVLoader`·`LR2PlaySkinLoader.setSrcHidden`·`SkinSlider`·`SkinHidden`을 따른다.
- **그리기.** 숫자·글자·막대 그래프 부품은 `prismic-render`의 새 모듈 `skin_parts`로 옮겨 곡 선택과 플레이가 같이 쓴다.
  - 플레이 전용 슬라이더와 덮개는 `skin_draw`에 둔다.
  - 덮개는 LIFT 높이만큼 올리고, 사라지는 선 아래를 자른다(ADR 0018). HIDDEN+는 구현하지 않는다.
- **값.** `prismic-render`는 `prismic-judge`에 의존하지 않는다(ADR 0003). 그래서 `PlaySource` 트레이트(숫자·글자·막대 값)를 두고, 앱(`src/play_values.rs`)이 매 프레임 할당 없이 `PlayView`로 구현한다.
  - 판정에서 바로 나오는 값은 `SkinState`가 계속 맡는다: 게이지 107·407, 판정 타이밍 525, 지금 랭크 op 200~207, 게이지 구간 op 230~239.
  - 번호와 정의는 beatoraja `IntegerPropertyFactory`·`RateType`·`BooleanPropertyFactory`를 따른다. 상수는 `src/skin_property.rs`에 모아 결과 화면과 같이 쓴다.
  - 점수(100)도 EX 점수다. IIDX에는 EX 점수만 있다.
  - 점수율(102)과 지금 랭크는 지금까지 판정한 노트 기준이다(beatoraja `getNowRate`). 115와 막대 111은 전체 노트 기준이다.
  - 최고 기록과의 차이(152)는 최고 기록 EX를 판정한 노트 비율만큼 줄인 값과 비교한다(beatoraja `getNowBestScore`).
  - 타깃(라이벌) 점수가 없으므로 108·121·151·153은 그리지 않는다(결과 화면과 같다).
  - 곡 길이는 마지막 노트(CN은 끝) 시각이다. 곡 진행 슬라이더(6)와 남은 시간(163·164)에 쓴다. 남은 시간에는 beatoraja처럼 1초를 더한다.
  - 판정 타이밍(525)은 beatoraja처럼 FAST가 양수다.
- **로드 때 op.** 다음 op를 차트로 정한다.
  - 난이도 150~155, LN 172/173, 스테이지파일 190/191, BPM 변화 176/177, 7KEYS 160
  - 판정 폭은 IIDX 고정이므로 판정 랭크는 NORMAL(182)로 둔다.
  - `#BACKBMP`는 읽지 않으므로 194다.
- **시스템 이미지.** 스테이지파일·배너는 곡 로드 스레드가 곡 선택과 같은 크기로 줄여 정적 이미지로 넣는다. 플레이 중에는 곡이 바뀌지 않으므로 스트리밍 텍스처를 쓰지 않는다.
- **시스템 폰트 글자.**
  - 플레이 텍스처 세트의 스트리밍 슬롯 0을 글자 아틀라스로 쓴다(다른 장면 세트와 같다).
  - 플레이 중 글리프를 처음 래스터화하면 할당이 생긴다. 그래서 `prepare`에서 `SkinRenderer::prewarm_text`로 스킨 글자를 키프레임 높이마다 한 번 그려 글리프를 미리 만든다.
- **활성 LN 몸통.** CN을 누르고 있는 동안에는 `#SRC_LN_BODY_ACTIVE`를 쓴다. HCN 그림은 쓰지 않는다(LN은 모두 CN이다).

## 결과

- AC7에서 남는 unsupported 경고는 beatoraja 확장과 마우스 버튼뿐이다: `#IMAGESET`, `#STRETCH`, `#SRC_NOTECHART_1P`, `#SRC_BPMCHART`, `#SRC_TIMING_1P`, `#SRC_SLIDER_REFNUMBER`, `#SRC_BUTTON`, `#CUSTOMOFFSET`. 이번 범위에서 빼기로 했다(사용자 결정).
  - 이 중 `#IMAGESET`·`#SRC_IMAGESET`을 뺀 나머지는 ADR 0023에서 구현했다.
- DST 높이가 키프레임 사이에서 보간되는 글자는 중간 크기 글리프를 플레이 중에 처음 만들 수 있다. LITONE5의 곡 정보 글자는 높이가 고정이라 해당하지 않는다.
- 글자 오브젝트 하나의 스프라이트 몫은 128자로 잡았다. 더 긴 제목은 뒤쪽 글자가 빠진다.
- 레인 커버 숫자(14·314·1312~1327)와 슬라이더 type 4는 ADR 0018에서 채운다.
