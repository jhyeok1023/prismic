# 0026. 키 배치를 `[keys]`로 설정하고 런처에 키설정 탭을 둔다

- 상태: 채택
- 날짜: 2026-12-06

## 배경

- 키 배치는 `prismic-input`의 `DEFAULT_KEYBOARD_BINDINGS`로 고정이었고 `Key`는 10개 키뿐이었다.
- 옵션 패널 키는 `[play] panel_start_key`·`panel_select_key`에 SDL 키 이름으로 있었다.

사용자 결정: 전체 키 지원, `[keys]` 테이블(레인당 키 하나), 패널 키도 같은 곳에서 지정.

## 결정

- **설정.** `[keys]`: `scratch`, `scratch2`, `key1`~`key7`, `panel_start`, `panel_select`. 값은 W3C `KeyboardEvent.code` 이름이다(키보드 배열과 무관한 물리 위치). 빈 문자열은 기본값으로 돌린다. 이름이 맞는지는 `prismic-config`가 아니라 `prismic-input`이 확인하고, 게임은 모르는 이름이면 그 레인의 기본 키와 경고를 쓴다.
- **키 표.** `prismic-input`의 `key.rs` 매크로 표 하나에서 이름, Linux evdev 키, Windows 세트 1 스캔코드(확장 키는 `0xE0xx`), SDL 키 이름이 나온다. 표에 없는 키(Escape, Enter, 숫자패드)는 바인딩할 수 없다. Escape·Enter는 게임이 쓴다.
- **런처.** 키설정 탭에서 항목을 누르면 다음 키(iced `Physical::Code`)를 받는다. Esc는 취소다. 같은 키를 두 곳에 쓸 수 없고(레인끼리, 패널끼리, 레인과 패널 사이) 표에 없는 키는 거부한다. 런처가 키 이름 검증에 `prismic-input`을 쓰므로 의존한다.
- **적용 시점.** 게임이 시작할 때 읽는다. 곡 선택(SDL 키)과 플레이(evdev·Raw Input)가 같은 `[keys]`를 쓴다.

- **스크래치 키 둘.** `scratch`(위)와 `scratch2`(아래)는 같은 스크래치 레인이다. 판정은 둘을 구분하지 않고(누를 때마다 누름, 모두 떼야 뗌), 턴테이블 회전만 키별로 다르다. 입력 크레이트는 `LaneEvent::scratch_held`로 어느 키가 눌려 있는지 알린다. 한 키를 뗐지만 다른 키가 눌려 있으면 `lane_changed = false`인 이벤트를 내고 판정·키빔·레인 커버는 무시한다. 회전 속도는 beatoraja `KeyInputProccessor`를 따른다: 가만히 있으면 −1, 첫째 키 −3, 둘째 키 +1(°/ms ÷ 6), 둘 다 누르면 첫째가 이긴다.

## 트레이드오프

- 옛 `[play] panel_start_key`·`panel_select_key`(SDL 이름)는 옮기지 않고 무시한다. SDL 이름과 코드 이름이 일대일이 아니라 옮기면 틀릴 수 있고, 값이 기본값이 아니었던 사용자만 영향을 받는다.
- 플레이 중 START(Enter)와 녹색 숫자 조작은 고정 키로 남겼다(범위 밖).
- 곡 선택은 SDL 키 이름으로 비교하므로 비 US 배열에서는 물리 위치와 달라질 수 있다. 플레이 입력은 영향이 없다.
