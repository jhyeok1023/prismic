# 0039. beatoraja Lua 스킨(`.luaskin`)은 로드 때 Lua를 실행해 기존 스킨 모델로 굽는다

- 상태: 채택
- 날짜: 2026-12-20

## 배경

prismic은 LR2 스킨만 읽었다. beatoraja 스킨(예: ModernChic)은 `.luaskin` 파일이 `require`로 Lua 모듈을 불러 스킨 테이블(beatoraja `JsonSkin`과 같은 구조)을 돌려준다. `draw`·`value`·`timer` 같은 필드에는 beatoraja가 매 프레임 부르는 Lua 함수가 들어간다. 그대로 따르면 아래 문제가 생긴다.

- 매 프레임 Lua를 부르면 GC 힙 할당이 생겨 "플레이 중 힙 할당 0" 규칙을 어긴다.
- 스킨 Lua는 `io.open`, `os.*`, `main_state.http_get_lines` 등으로 파일과 네트워크에 접근한다. 남이 만든 스킨을 내려받아 쓰므로 그대로 열어 둘 수 없다.
- Lua 런타임은 C 라이브러리라 빌드 의존성이 늘어난다.

## 결정

- 새 크레이트 `prismic-luaskin`이 `.luaskin`을 읽는다. `mlua`(Lua 5.2 vendored, beatoraja LuaJ와 같은 언어 버전)로 스크립트를 실행하고, 결과 테이블을 기존 `SkinHeader`·`PlaySkin`·`SelectSkin`으로 바꾼다. 렌더러와 앱은 형식을 모른다. `prismic-skin`은 C 빌드 의존 없이 남는다. 크레이트는 `forbid(unsafe_code)`다.
- 앱은 `src/skin_format.rs`에서, 런처는 `skins.rs`에서 확장자로 LR2(`.lr2skin`)와 Lua(`.luaskin`) 로더를 고른다.
- 샌드박스
  - 표준 라이브러리는 coroutine·table·string·bit32·math·package·os만 연다. `os`에서는 시간 함수만 남기고 execute·exit·getenv·remove·rename·tmpname·setlocale을 지운다. `debug`는 열지 않는다.
  - `io`·`dofile`·`loadfile`·`require`는 Rust 대체 함수로 스킨 폴더 안 경로만 연다. 경로를 정규화하고 심볼릭 링크를 따라간 뒤 스킨 폴더 밖이면 거절한다. 파일 쓰기도 스킨 폴더 안만 된다. `load`는 텍스트 청크만 받는다(바이트코드 거절). C 모듈 검색(`cpath`·`loadlib`)은 막는다.
  - `http_*`는 nil과 에러 메시지를 돌려준다.
  - 메모리 512 MiB, 실행 20초를 넘기면 스크립트를 멈춘다.
- 로드 때 굽기. 플레이 중에는 Lua를 부르지 않는다.
  - 가짜 `main_state`가 함수가 읽는 op·숫자·타이머를 기록한다.
  - `draw` 함수: 고정 op(커스텀 옵션, 화면의 시스템 op)만 읽으면 그 자리에서 평가해 거짓이면 오브젝트를 버린다. 런타임 op를 4개 이하로 읽으면 모든 조합을 돌린다. 결과가 AND로 표현되면 `draw_ops`, 아니면 새 `DrawTable`(op 4개, u16 진리표)에 넣는다. 렌더러가 할당 없이 평가한다. 그 밖(5개 이상, 숫자·타이머 의존)은 기본값으로 한 번 평가하고 경고한다.
  - `value`·`timer` 함수: 서로 다른 탐침값으로 두 번 돌려 `number(id)`·`timer(id)`를 그대로 돌려주면 그 번호로 바꾼다. 아니면 로드 때 값을 상수로 쓰고 경고한다. `timer_util.timer_observe_boolean(f)`는 씬 타이머 0과 그리기 조건 `f`로 바꾼다.
  - 스크립트 최상위 실행 때는 곡 난이도 op 중 "없음"(150)을 참으로 둔다. ModernChic 결정 스킨이 최상위에서 난이도 op를 읽는데, 결정 스킨은 곡 없이 미리 읽기 때문이다(docs/adr/0010 참고).
- 좌표: beatoraja는 왼쪽 아래가 원점이라 y를 `스킨 높이 − y − h`로 뒤집는다. 그래프 `angle`은 회전이 아니라 방향이다. 1은 아래 변에서 위로 자라는 세로 막대이고(LR2 `Down`에 음수 높이로 넘긴다), 나머지는 오른쪽으로 자란다(beatoraja `SkinGraph`).
- beatoraja 레인은 `note.dst.h`만큼 길다. `LaneSprites::lane_length`에 넣고, 녹색 숫자·LIFT·SUD+가 이 길이를 기준으로 한다. LR2 스킨은 `None`이라 전처럼 판정선에서 스킨 맨 위까지다.
- 가짜 `main_state.gauge_type()`은 NORMAL(2)을 돌려준다. prismic 게이지는 IIDX NORMAL 하나다.

## 결과

- ModernChic 곡 선택·결정·플레이(7K)·결과 화면을 그린다. ModernChic 4.72 기준으로 건너뛰는 부품은 아래와 같다. 로그에 `unsupported skin parts skipped`로 남는다.

| 부품 | 곡 선택 | 결정 | 플레이 | 결과 | 이유 |
|---|---|---|---|---|---|
| Lua 함수로 계산하는 그래프 값 | 95 | | | 2 | 여러 숫자로 계산(SLOW 비율 등)해 번호로 바꿀 수 없다. `float_number`와 그래프 번호는 번호 체계가 달라 그대로 넘기지 않는다 |
| Lua 함수로 계산하는 숫자·글자·슬라이더 | 4 | | 44 | 4 | 같은 이유 |
| `constantText` | 1 | 12 | 6 | 4 | 고정 글자 부품이 없다 |
| 클릭 동작(`act`) | 51 | | 12 | 22 | 마우스 동작은 없다. 그림은 그린다 |
| 결과 화면 게이지, 타이밍 분포 그래프, 라이벌 램프 | 1 | | | 2 | 렌더러에 부품이 없다 |
| hiterrorvisualizer, 노트 시간선, 연습 모드, 정의 없는 id | | | 6 | | 렌더러에 부품이 없거나 beatoraja도 무시한다 |

- `customEvents`, 스킨 사운드(`audio_play`), `floatvalue`, 숫자 자릿수별 오프셋, 동영상 소스(플레이 스킨)는 건너뛴다.
- TTF 스킨 폰트는 아직 읽지 않고 시스템 폰트로 그린다. 글자 크기는 beatoraja `text.size` 대신 DST 높이를 쓴다. BMFont(`.fnt`)는 `Lr2Font`로 바꿔 쓴다.
- 런처는 커스텀 옵션에 사용자 선택이 없으면 첫 항목을 보여 주고, 로더는 beatoraja `def` 항목을 쓴다. 둘이 다를 수 있다.
- Lua 런타임(C)이 빌드에 들어간다. 스킨 하나를 읽을 때 Lua state를 두 번(헤더, 본문) 만든다.
- 바꿀 수 있는 조건: 플레이 중 Lua 호출을 허용하는 방식(프레임마다 할당하지 않는 Lua 런타임 등)이 생기면 Lua 함수 값 부품을 다시 검토한다.
