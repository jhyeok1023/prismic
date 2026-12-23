# prismic 스킨 형식(`.pskin`)

prismic 자체 스킨 형식의 명세다. 결정의 배경은 docs/adr/0040-native-skin-format.md와 docs/adr/0041-native-skin-groups-shapes-and-events.md에 있다.

- 형식 버전: 1(초안). 버전 1을 구현하는 동안에는 호환을 약속하지 않고 바뀔 수 있다.
- 표시: 각 항목 끝에 붙은 **(나중)**은 문법만 정해 두고 2~3단계(기존 기능과 같게 만들기)가 끝난 뒤 구현한다. 나머지는 기존 LR2·Lua 경로가 그리는 것과 같게 만드는 데 필요하다.

## 1. 파일

- 문법은 [KDL v2](https://kdl.dev/spec/)다. 인코딩은 UTF-8이다.
- 확장자는 `.pskin`이다. 파일 하나가 화면 하나(플레이, 곡 선택, 결정, 결과)다.
- 경로는 모두 스킨 폴더(처음 읽은 `.pskin` 파일이 있는 폴더) 기준 상대 경로이고, 구분자는 `/`다. `include`한 파일 안의 경로도 마찬가지다. 스킨 폴더 밖을 가리키는 경로(`..`로 나가거나 절대 경로)는 컴파일 오류다. 가져온 LR2 스킨이 `Theme` 아래 다른 스킨 파일을 쓰는 경우는 가져오기가 경로를 그대로 적고, 컴파일러가 LR2 출처 문서에만 `Skins/` 안 경로를 허용한다.
- 단위는 속성 이름에 넣는다(`at-ms`, `cycle-ms`). 이름에 단위가 없는 길이는 px(스킨 기준 해상도의 픽셀)이고 소수를 쓸 수 있다.
- 색은 `"#rrggbb"` 또는 `"#rrggbbaa"` 문자열이다. 투명도는 `alpha`(0.0~1.0)로 따로 줄 수 있다. 둘 다 있으면 곱한다.

## 2. 문서 구조

최상위 노드는 아래 순서와 상관없이 놓을 수 있다. 다만 `pskin`은 첫 노드여야 한다.

```kdl
pskin version=1 screen="play" width=1920 height=1080
meta title="My Play" maker="me"

// 자원
image "frame" path="img/frame.png"
font "digits" path="font/digits.fnt"

// 사용자 설정
option "판정 위치" { choice "가운데"; choice "위" }

// 장면 시간
scene input-start-ms=500 fade-out-ms=500

// 그리는 목록(문서 순서대로 그린다)
draw {
    sprite { src image="frame"; x=0 y=0 w=1920 h=1080 }
}
```

| 노드 | 뜻 |
|---|---|
| `pskin` | 형식 버전, 화면(`play`·`select`·`decide`·`result`), 기준 해상도(`width`·`height`). 필수 |
| `meta` | 제목, 만든 사람. 런처가 보여 준다 |
| `image`·`atlas`·`font`·`video` | 자원(3절) |
| `option`·`file-option`·`offset` | 사용자 설정(4절) |
| `scene` | 장면 시간(5절) |
| `timer` | 사용자 타이머(9.6절) |
| `const`·`template`·`include` | 재사용(6절) |
| `draw` | 그리는 부품 목록. 여러 개 있으면 문서 순서대로 이어 붙인다 |

모르는 노드나 속성은 컴파일 오류다(오타를 조용히 넘기지 않으려는 것). 다른 버전에서 생긴 노드도 마찬가지다.

## 3. 자원

### 3.1 이미지

```kdl
image "frame" path="img/frame.png"
image "bg" file-option="배경"            // 사용자가 고른 파일(4.2절)
image "stagefile" system="stagefile"     // 곡마다 바뀌는 이미지
```

- `path`, `file-option`, `system` 중 하나만 쓴다.
- `system`은 `stagefile`, `backbmp`, `banner`다. 곡을 고를 때마다 바뀌고, 고정 크기 스트리밍 텍스처로 올라간다(기존 100~102번 자리와 같다).
- 읽는 형식은 PNG, JPEG, `.cim`이다(기존 `prismic-skin` 디코더와 같다).

### 3.2 아틀라스

이미지의 한 영역을 같은 크기 칸으로 나눈 것이다. 부품의 `src`가 이름으로 가리킨다.

```kdl
atlas "judge" image="judge" x=0 y=0 w=300 h=480 cols=1 rows=6
```

- `x`·`y`·`w`·`h`를 빼면 이미지 전체다.
- 칸 번호는 왼쪽 위에서 시작해 가로로 먼저 센다(LR2 `div`와 같다).

### 3.3 글꼴

```kdl
font "digits" path="font/digits.fnt"    // BMFont
font "lr2" path="font/title.lr2font"    // LR2 비트맵 글꼴
font "ui" path="font/ui.ttf" size=24    // TTF·OTF (나중)
font "sys" system=#true size=24         // 시스템 글꼴
```

- 비트맵 글꼴에 없는 글자는 시스템 글꼴로 그린다.
- 가변 글꼴은 `wght` 400으로 맞춘다(기존 `prismic-text`와 같다).
- 글리프는 스킨 크기 × 화면 배율로 만든다. 그래서 스킨 해상도보다 큰 화면에서도 흐려지지 않는다. 높이가 애니메이션으로 바뀌면 가장 큰 높이로 한 번 만들고 줄여 그린다.
- `scale`(그룹의 `scale` 포함)이나 `h`의 `spring`·`follow`·`tween`으로 `key` 높이보다 커진 글자는 늘려 그리므로 흐려진다. 오래 보이는 크기를 `h`에 적는다.

### 3.4 동영상

```kdl
video "bg-movie" path="movie/bg.mp4"
```

- 디코더가 EOF에 닿으면 다시 열어 반복한다. 부품의 `src video="bg-movie"`로 쓴다.

## 4. 사용자 설정

### 4.1 옵션

```kdl
option "판정 위치" default="가운데" {
    choice "가운데"
    choice "위"
}
```

- 사용자 선택은 `config.toml` `[skin.<화면>] options`에 제목과 라벨 인덱스(0부터, `choice` 순서)로 저장한다(기존과 같다). 없거나 범위 밖이면 `default`, 그것도 없으면 첫 라벨이다.
- 식에서 `option("판정 위치") == "위"`로 쓴다. 로드 때 값이 정해지므로 컴파일 때 상수로 접힌다.

### 4.2 파일 선택

```kdl
file-option "배경" pattern="img/bg/*.png" default="night"
```

- `pattern`의 `*`는 파일 이름 안에서만 맞춘다. 후보는 이름순이다.
- 사용자 선택은 `[skin.<화면>] files`에 확장자를 뺀 파일 이름으로 저장한다(기존과 같다).

### 4.3 오프셋

```kdl
offset "판정 위치 보정" axes="x y w h alpha angle"
```

- 사용자가 런처에서 고치는 값이다. `[skin.<화면>] offsets`에 제목으로 저장한다(기존과 같다). `axes`에 없는 축은 0이다.
- 부품은 `offset="판정 위치 보정"`으로 이 값을 더한다(7.4절).
- 게임이 정하는 내장 오프셋은 이름이 `sys.`로 시작한다. 선언하지 않고 쓴다.

| 내장 오프셋 | 값 | LR2·beatoraja 번호 |
|---|---|---|
| `sys.scratch-angle` | 스크래치 회전 각도 | 1 |
| `sys.lift` | LIFT만큼 위로 | 3 |
| `sys.lanecover` | SUD+만큼 아래로 | 4 |
| `sys.hidden-cover` | HIDDEN+만큼 위로 | 5 |
| `sys.notes` | 노트 레인 전체 | 30 |
| `sys.judge` | 판정 문자 | 32 |

## 5. 장면 시간

```kdl
scene input-start-ms=500 load-start-ms=0 load-end-ms=1000 play-start-ms=1000 \
      fade-out-ms=500 close-ms=1500 finish-margin-ms=0 scene-ms=0
```

뜻은 기존 `SceneTimes`와 같다. 빠진 값은 0이다.

## 6. 재사용

컴파일 때 펼친다. 펼친 결과는 그냥 노드를 그 자리에 쓴 것과 같다.

### 6.1 상수

```kdl
const lane-w=60 judge-y=830
```

- 숫자 값을 쓸 자리에 `"$lane-w"`처럼 문자열로 쓰면 그 값이 들어간다. 다른 문자열 안의 `{lane-w}`도 그 값으로 바뀐다.

### 6.2 템플릿

```kdl
template "key-beam" lane x {
    sprite timer="key.on.{lane}" {
        src image="beam"
        key at-ms=0   x="$x" y=0 w=60 h=800 alpha=1.0 ease="out-quad"
        key at-ms=100 alpha=0.0
    }
}

draw {
    use "key-beam" lane="scratch" x=100
    use "key-beam" lane=1 x=180
}
```

- 템플릿의 인자는 노드 인자로 선언하고, 속성으로 넘긴다. 모든 인자를 넘겨야 한다.
- 템플릿은 다른 템플릿을 쓸 수 있다. 펼치는 깊이는 16, 펼친 노드 수는 100,000까지다(무한 확장 방지).

### 6.3 반복

```kdl
repeat lane in="scratch 1 2 3 4 5 6 7" index=i {
    use "key-beam" lane="$lane" x="100 + $i * 62"
}
```

- `in`은 공백으로 나눈 값 목록이다. `index`를 주면 0부터 센 번호가 그 이름에 들어간다.
- 숫자 자리에 쓴 `"$x + 1"` 같은 식은 컴파일 때 상수로 계산한다(8절 문법, 상수만 허용).

### 6.4 포함

```kdl
include "common/lanes.kdl"
```

- 포함할 파일의 확장자는 자유다. 런처는 스킨 폴더의 `.pskin`을 모두 스킨으로 보여 주므로 포함할 파일은 `.kdl` 같은 다른 확장자를 쓴다.
- 포함한 파일에는 `pskin` 노드가 없고, 나머지 노드를 그 자리에 붙인다. 순환과 깊이(16)를 검사한다.

## 7. 부품 공통 규칙

`draw` 안의 부품은 모두 아래 속성과 자식을 쓸 수 있다.

### 7.1 그림 소스 `src`

```kdl
src image="judge" x=0 y=0 w=300 h=80               // 이미지 영역
src atlas="judge" cells="0..3" cycle-ms=100        // 아틀라스 칸 애니메이션
src video="bg-movie"
```

- `cells`는 `"3"`, `"0..3"`(끝 포함), `"0 2 4"` 형식이다. 빠지면 아틀라스의 모든 칸이다.
- `cycle-ms` 동안 칸을 한 바퀴 돈다. `cycle-timer`(타이머 이름)를 주면 그 타이머 기준으로 돌고, 타이머가 꺼져 있으면 첫 칸이다. 빠지면 장면 시작 기준이다(beatoraja `SkinSourceImage.getImageIndex`와 같다).
- 숫자·판정 같은 부품은 칸에 뜻이 있다. 각 부품 절에 적는다.

### 7.2 위치와 애니메이션

움직이지 않는 부품은 속성으로 위치만 준다.

```kdl
sprite x=0 y=0 w=1920 h=1080 { src image="frame" }
```

움직이는 부품은 `key` 자식을 쓴다.

```kdl
sprite timer="judge" ease="out-quad" after-end="hide" pivot="center" blend="add" {
    src atlas="judge" cells="0"
    key at-ms=0   x=810 y=500 w=300 h=80 alpha=1.0
    key at-ms=200 y=490
    key at-ms=500 alpha=0.0
}
```

| 속성 | 값 | 기본 | 뜻 |
|---|---|---|---|
| `timer` | 타이머 이름(9.1절) | `scene` | `at-ms`의 0점. 타이머가 꺼져 있으면 그리지 않는다 |
| `ease` | 이징 이름(부록 A) | `linear` | 키프레임 사이 보간의 기본값. `key`의 `ease`가 그 구간만 덮어쓴다 |
| `after-end` | `hold`·`hide`·`loop` | `hold` | 마지막 키프레임 뒤 동작 |
| `loop-from-ms` | 정수 | 0 | `after-end="loop"`일 때 이 시각부터 끝까지 반복 |
| `pivot` | `center`·`top-left`·`top`·`top-right`·`left`·`right`·`bottom-left`·`bottom`·`bottom-right` | `center` | 회전 중심 |
| `blend` | `alpha`·`add` | `alpha` | 합성 방식 |
| `show-when` | bool 식(8절) | 참 | 거짓이면 그리지 않는다 |
| `offset` | 오프셋 이름 목록(쉼표로 나눔. 제목에 공백이 들어갈 수 있다) | 없음 | 7.4절 |
| `fit` | `stretch`·`inner`·`outer`·`outer-trim`·`width`·`width-trim`·`height`·`height-trim`·`no-expand`·`no-resize`·`no-resize-trim` | `stretch` | 그림을 사각형에 맞추는 방법(beatoraja `StretchType`, LR2 `#STRETCH` 0~10) |

`key` 속성: `at-ms`(필수), `x`·`y`·`w`·`h`, `color`, `alpha`, `angle`(도, 시계 방향), `ease`(이 `key`에서 다음 `key`까지 구간의 이징).

- `ease`는 구간을 시작하는 `key`에 적는다. 마지막 `key`에 적으면 이어지는 구간이 없어 효과가 없다. 구간마다 다를 필요가 없으면 부품이나 `track`의 `ease`로 준다.
- 부품에 `key`가 있으면 `x`·`y`·`w`·`h`·`color`·`alpha`·`angle`은 부품 속성이 아니라 `key`에 적는다. 둘 다 쓰면 컴파일 오류다.
- `key`가 없는 부품은 `timer`가 켜진 시각에 끝난 것으로 본다. `after-end="hide"`를 주면 바로 사라지므로, `track`으로 움직이는 부품은 `track`에 `after-end="hide"`를 준다.
- 첫 `key`에는 `x`·`y`·`w`·`h`가 모두 있어야 한다. 그 뒤 `key`에서 빠진 값은 앞 `key` 값을 그대로 쓴다.
- `key`는 `at-ms` 순서대로 적어야 한다. 같은 시각이 둘이면 먼저 적은 것이 앞이다.
- 첫 `key`보다 이른 시각에는 그리지 않는다.
- 음수 `w`·`h`는 반대쪽 모서리 기준 사각형으로 바꾼다(`x += w; w = -w`). 그림을 뒤집지는 않는다(beatoraja `LR2SkinCSVLoader` DST_IMAGE와 같다).

### 7.3 그리기 조건

- `show-when` 식에서 로드 때 정해지는 부분(옵션, 화면 고정 상태)은 컴파일 때 접는다. 전체가 거짓으로 접히면 부품을 만들지 않는다.
- 남은 식은 매 프레임 평가한다(할당 없음, 8.4절).

### 7.4 오프셋 적용

- `offset`에 적은 오프셋 값을 모두 더해 적용한다. `x`는 오른쪽, `y`는 위쪽이 양수다. `w`·`h`는 가운데를 기준으로 키우고, `angle`은 더하고, `alpha`는 더한 뒤 0~1로 자른다(beatoraja `SkinObject.applyOffsets`와 같다).

### 7.5 변형

`key`의 사각형과 별개로, 그린 뒤에 적용하는 변형이 있다. 기본값은 변형 없음이다. UI 연출(튀어 오르기, 흔들기)은 사각형 대신 변형을 움직이는 것이 편하다.

| 속성 | 기본 | 뜻 |
|---|---|---|
| `scale` | 1.0 | `pivot` 기준 균등 확대 |
| `scale-x`·`scale-y` | 1.0 | `pivot` 기준 축별 확대. `scale`과 곱한다 |
| `move-x`·`move-y` | 0 | 평행 이동(px, `y`는 아래가 양수) |
| `rotate` | 0 | `pivot` 기준 회전(도). `angle`에 더한다 |
| `shear-x`·`shear-y` | 0 | `pivot` 기준 기울이기. `shear-x=0.2`면 아래로 1px 갈 때마다 왼쪽으로 0.2px, `shear-y=0.2`면 오른쪽으로 1px 갈 때마다 위로 0.2px 민다. 둘 다 주면 한꺼번에 민다 |

- 부품 속성으로 고정값을 주거나, 7.6절 트랙과 7.7절 물리·전환으로 움직인다.
- 계산 순서는 7.8절이다.

### 7.6 속성 트랙

`key`는 모든 속성을 같은 시간축에서 움직인다. 속성 하나를 다른 타이머·다른 길이·다른 이징으로 움직이려면 `track`을 쓴다(osu!lazer의 속성별 transform과 같은 방식).

```kdl
sprite x=810 y=500 w=300 h=80 {
    src atlas="judge" cells="0"
    track "scale" timer="judge" {
        key at-ms=0   value=1.3 ease="out-elastic-half"
        key at-ms=400 value=1.0
    }
    track "alpha" timer="judge" after-end="hide" {
        key at-ms=600  value=1.0 ease="in-quad"
        key at-ms=1000 value=0.0
    }
}
```

- 대상 속성: `x`·`y`·`w`·`h`·`alpha`·`angle`·`color`(7.2절 값을 덮어쓴다), `scale`·`scale-x`·`scale-y`·`move-x`·`move-y`·`rotate`·`shear-x`·`shear-y`(7.5절 변형).
- `track`의 `timer`·`ease`·`after-end`·`loop-from-ms`는 7.2절과 뜻이 같다. 타이머가 꺼져 있으면 그 트랙은 첫 `key` 값을 쓴다(부품을 숨기지 않는다). 첫 `key`보다 이른 시각도 첫 `key` 값이다.
- `track`의 `key`는 `value` 하나만 갖는다. `color` 트랙의 `value`는 색 문자열이다.
- 속성 하나에 `track`은 하나만 둘 수 있다. `key`와 `track`이 같은 속성을 움직이면 `track`이 이긴다.

**값으로 움직이는 트랙**: `timer` 대신 `input`(수 식)을 주면 시간 대신 그 값이 축이 된다. `key`는 `at-ms` 대신 `at`을 쓴다.

```kdl
track "color" input="gauge.value" {
    key at=0  value="#ff4040"
    key at=80 value="#ffff40" ease="in-out-sine"
    key at=100 value="#40ff40"
}
```

### 7.7 물리와 전환

`spring`·`follow`·`tween`은 목표값을 따라가는 상태를 프레임 사이에 들고 있다. 목표가 바뀌면 지금 값에서 이어서 움직인다.

```kdl
sprite x=1500 y=40 w=120 h=32 {
    src image="combo-badge"
    spring "scale" target=1.0 duration-ms=400 bounce=0.5 {
        kick on="combo" velocity=4.0
    }
    spring "y" target="lanecover.on ? 60 : 40" duration-ms=300 bounce=0
    follow "move-x" target="rate.progress * 400" half-life-ms=80
    tween "alpha" target="lanecover.on ? 1 : 0" duration-ms=200 ease="out-quint"
}
```

**`spring`**: 감쇠 조화 진동자. 값은 Apple SwiftUI `Spring(duration:bounce:)`과 같은 방식으로 준다.

| 속성 | 기본 | 뜻 |
|---|---|---|
| `target` | | 목표값(수 식). 매 프레임 평가한다 |
| `duration-ms` | 500 | 체감 길이. 질량 1에서 강성 = (2π ÷ 길이)²다 |
| `bounce` | 0 | 0~1 미만. 감쇠비 = 1 − `bounce`다. 0이면 넘치지 않고(임계 감쇠), 클수록 더 넘쳐 흔들린다 |
| `initial` | | 장면 시작 때 값. 빠지면 그때의 `target` |

- 이 변환식은 Apple 문서의 예(`Spring(duration: 0.5, bounce: 0.3)` = 질량 1, 강성 157.9, 감쇠 17.6과 `Spring(mass: 1, stiffness: 100, damping: 10)` = 길이 0.63, bounce 0.5)와 맞는다. https://developer.apple.com/documentation/swiftui/spring
- 음수 `bounce`(과감쇠)는 Apple 변환식을 확인하지 못해 받지 않는다.
- 목표가 바뀌어도 지금 속도를 이어받아 새 목표로 간다(Apple `Spring.update(value:velocity:target:deltaTime:)`과 같은 방식).

- 자식 `kick on="<타이머>" velocity=<값/초>`: 그 타이머가 켜지거나 다시 켜질 때 속도를 더한다. 판정·콤보마다 튀어 오르는 연출에 쓴다.
- 자식 `snap on="<타이머>"`: 그 타이머가 켜지면 값을 `target`으로 바로 맞추고 속도를 0으로 만든다.

**`follow`**: 넘치지 않는 지수 감쇠 따라가기. `half-life-ms`마다 목표까지 남은 거리가 절반이 된다. 게이지·점수 막대를 부드럽게 움직이는 데 쓴다.

**`tween`**: 목표가 바뀔 때마다 지금 값에서 새 목표까지 `duration-ms`(필수) 동안 `ease`(기본 `linear`)로 움직인다. osu-framework의 `FadeTo`·`MoveTo`와 같은 연출이다. 켜고 끄는 상태에 쓴다.

- 움직이는 도중에 목표가 또 바뀌면 그때 값에서 새로 출발하고 시간도 처음부터 센다. 속도는 이어지지 않는다(이어지게 하려면 `spring`).
- 목표가 매 프레임 바뀌는 값(진행률 등)에는 `follow`를 쓴다. `tween`은 바뀔 때마다 다시 출발해서 도착하지 못한다.
- `initial`을 주면 장면이 시작될 때 그 값에서 목표로 움직인다. `spring`·`follow`도 `initial`을 받는다.

공통 규칙:

- 대상 속성은 7.6절과 같다. `color`에는 쓸 수 없다. 같은 속성에 `track`과 물리·전환을 함께 둘 수 없다.
- `spring`·`follow`는 프레임 사이 시간 `dt`로 닫힌 해(해석해)를 써서 한 번에 갱신한다. 그래서 프레임레이트가 달라도 같은 궤적을 따르고, `dt`가 커도 발산하지 않는다. 한 프레임의 `dt`는 100ms에서 자른다(창 이동 등으로 멈췄다 돌아올 때 튀지 않게).
- 상태(값, 속도)는 컴파일 때 정한 크기의 배열에 둔다. 플레이 중 할당이 없다.
- 상태는 장면이 시작될 때 처음으로 돌아간다. 같은 장면에서 시간을 되돌리는 일은 없다.

### 7.8 계산 순서

한 부품을 그릴 때 아래 순서로 계산한다.

1. `show-when`이 거짓이면 그리지 않는다.
2. `key`로 사각형·색·알파·각도를 정한다(타이머가 꺼졌거나 첫 `key` 전이면 그리지 않는다). `key`가 없으면 부품 속성 값이다.
3. `track`과 물리·전환이 덮어쓰는 속성을 바꾼다.
4. 오프셋을 더한다(7.4절).
5. 변형을 적용한다. `pivot` 기준으로 `scale`, `shear`, `rotate`를 적용한 뒤 `move-x`·`move-y`만큼 옮긴다.
6. 그룹 안이면 그룹의 변형·색·알파를 적용한다(7.9절).

### 7.9 그룹

여러 부품을 한꺼번에 움직이고, 흐리게 하고, 자른다.

```kdl
group x=600 y=200 w=720 h=400 timer="ready" {
    clip radius=16
    tween "alpha" target="lanecover.changing ? 0.3 : 1" duration-ms=200 ease="out-quint"
    rect x=0 y=0 w=720 h=400 fill="#101018"
    text value="chart.title" font="sys" x=24 y=24 w=672 h=32
}
```

- 7.2~7.7절 속성과 자식을 쓸 수 있다. `src`·`blend`·`fit`은 없다.
- 자식 좌표는 그룹 사각형의 왼쪽 위 기준이다. 그룹의 `w`·`h`는 `pivot`과 `clip`에만 쓰고 자식 크기를 바꾸지 않는다. 자식까지 키우려면 `scale`을 쓴다.
- 그룹이 그려지지 않으면(`show-when` 거짓, 타이머 꺼짐, `hide`로 끝남) 자식도 그리지 않는다. 자식의 물리와 사용자 타이머는 계속 진행한다.
- 그룹의 색과 알파는 자식마다 곱한다. 겹친 자식은 서로 비쳐 보인다.
- `clip`은 그룹 사각형 밖을 자른다. `radius`(기본 0)는 모서리 반지름(px)이다. 그룹의 변형을 따라 돌고 기운다. 겹친 `clip`은 모두 적용하고 깊이는 4까지다. 스킨 하나에 256개까지 둘 수 있다.
- 그룹 안에 그룹과 모든 부품을 둘 수 있다. 깊이는 16까지다.

## 8. 식

### 8.1 형과 값

- 형: `bool`, `int`(i32), `float`(f32), `string`(문자열 값 참조와 리터럴만. 연산 없음), 열거형(9절의 각 열거형).
- 리터럴: `12`, `0.5`, `true`, `false`, `"문자열"`. 열거형 값은 이름만 쓴다(`judge.last == pgreat`). 다른 쪽 피연산자의 형으로 이름을 찾는다.

### 8.2 문법

우선순위가 높은 것부터:

| 연산 | 형 |
|---|---|
| `( )`, 함수 호출, 이름 | |
| `!`, 단항 `-` | bool, 수 |
| `*` `/` `%` | 수 |
| `+` `-` | 수 |
| `<` `<=` `>` `>=` | 수 → bool |
| `==` `!=` | 같은 형 → bool |
| `&&` | bool |
| `\|\|` | bool |
| `c ? a : b` | |

- 이름 안의 `-`는 뒤에 글자가 올 때만 이름의 일부다(`score.count.empty-poor`). 그래서 빼기는 띄어 쓴다(`a - b`).
- `int`와 `float`이 섞이면 `float`으로 계산한다. `int` 나눗셈은 0 쪽으로 자르고, 0으로 나누면 0이다(그리기 도중 패닉하지 않게 한다). `float` 나눗셈도 0으로 나누면 0이다.
- 내장 함수: `min`, `max`, `abs`, `clamp(x, lo, hi)`, `floor`·`ceil`·`round`(정수를 돌려준다), `int(x)`(0 쪽으로 자름), `float(x)`, `has(x)`, `option("제목")`(string, 로드 때 상수), `timer.on("이름")`(bool).

### 8.3 값이 없을 때

- 지금 정할 수 없는 값(기록이 없는 곡의 최고 점수 등)은 "없음"이다. 없음이 들어간 산술 결과는 없음이고, 비교는 거짓이다.
- 숫자 부품은 값이 없으면 그리지 않는다(기존 `Option<i32>`의 `None`과 같다). 막대·슬라이더는 0으로 본다.
- `has(x)`는 `x`가 없음이 아닌지 돌려준다.

### 8.4 컴파일

- 상수 부분을 접은 뒤 스택 바이트코드로 바꾼다. 식 하나의 최대 스택 깊이는 16, 명령 수는 256이다. 넘으면 컴파일 오류다.
- 형이 안 맞거나 모르는 이름이면 파일·줄·열과 함께 컴파일 오류를 낸다.

## 9. 이름

모든 값·타이머는 소문자와 `.`·`-`로 된 이름이다. 레인 이름은 `scratch`, `1`~`7`이다. 판정 이름은 `pgreat`, `great`, `good`, `bad`, `poor`, `empty-poor`(空POOR)다.

이 표가 LR2·beatoraja 번호와 이름의 대응이다. 가져오기는 이 표를 쓰고, 표에 없는 번호는 경고하고 그 부품을 건너뛴다. 표는 기존 앱이 값을 주는 번호를 모두 담는다(`src/skin_property.rs`, `src/select_skin.rs`, `prismic_skin::ops`, `prismic-render`의 타이머).

### 9.1 타이머

| 이름 | 켜지는 때 | 화면 | 번호 |
|---|---|---|---|
| `scene` | 장면 시작(항상 켜짐) | 모두 | 0 |
| `input-start` | 입력을 받기 시작 | 모두 | 1 |
| `fade-out` | 장면을 나가기 시작 | 모두 | 2 |
| `failed` | 게이지가 0이 되어 끝남 | play | 3 |
| `songbar-change` | 곡 바 이동 | select | 11 |
| `panel.on.<n>`·`panel.off.<n>` | 옵션 패널 n(1~3) 열림·닫힘 | select | 21~23·31~33 |
| `ready` | READY | play | 40 |
| `play` | 차트 시각 0 | play | 41 |
| `judge` | 판정 | play | 46 |
| `full-combo` | 풀콤보 | play | 48 |
| `bomb.<lane>` | 그 레인 판정(봄) | play | 50~57 |
| `hold.<lane>` | 그 레인 CN 누르는 중 | play | 70~77 |
| `key.on.<lane>`·`key.off.<lane>` | 그 레인 키 누름·뗌 | play | 100~107·120~127 |
| `rhythm` | 박자 | play | 140 |
| `end-of-note` | 마지막 노트 판정 | play | 143 |
| `combo` | 콤보 증가 | play | 446 |

레인 번호 대응: `scratch` = +0, `1`~`7` = +1~+7(beatoraja 1P 순서).

### 9.2 bool 값

| 이름 | 뜻 | 번호 |
|---|---|---|
| `judge.last` | 열거형(판정 이름, 없음). `judge.last == pgreat` | 241~246 |
| `judge.last-fast`·`judge.last-slow` | 마지막 판정이 PGREAT이 아니고 FAST·SLOW | 1242·1243 |
| `judge.has-good`·`has-bad`·`has-poor` | 그 판정이 하나 이상 | 2243~2245 |
| `gauge.full` | 게이지 100% | 240 |
| `lanecover.changing`·`lanecover.on`·`lift.on` | START 누름·SUD+ 켬·LIFT 켬 | 270~272 |
| `bga.on`·`bga.extend` | BGA 켬·확장 | 30·31(40 = 끔) |
| `chart.has-ln`·`chart.has-bpm-change` | 차트에 CN·BPM 변화가 있음 | 172·173, 176·177 |
| `chart.has-stagefile`·`has-banner`·`has-backbmp` | 이미지 있음 | 190~195 |
| `chart.seven-key` | 7K 차트 | 160 |
| `chart.difficulty` | 열거형 `none`·`beginner`·`normal`·`hyper`·`another`·`insane` | 150~155 |
| `chart.judge-rank` | 열거형 `very-hard`·`hard`·`normal`·`easy`·`very-easy` | 180~184 |
| `replay.has` | 리플레이 있음(항상 거짓) | 196, 1196, 1199, 1202 |
| `bar.kind` | 열거형 `folder`·`song`. `bar.playable` | 1·2, 5 |
| `bar.lamp` | 열거형(9.5절) | 100~105 |
| `result.clear`·`result.fail` | 클리어·실패 | 90·91 |
| `result.updated.score`·`.max-combo`·`.miss`·`.rank`·`.target` | 기록 갱신 | 330~336 |
| `result.draw.score` 등 | 기록과 같음 | 1330~1336 |

DJ LEVEL은 열거형 값으로 준다(9.4절).

### 9.3 수 값

점수·비율은 정수부와 소수부를 나눈 LR2 번호(예: 102·103) 대신 `float` 하나다. 가져오기는 `int(score.rate)`, `int(score.rate * 100) % 100`으로 바꾼다.

| 이름 | 형 | 뜻 | 번호 |
|---|---|---|---|
| `score.ex` | int | 지금 EX 점수 | 71(play), 100, 101 |
| `score.max-ex` | int | 최대 EX 점수 | 72 |
| `score.rate` | float | 지금까지 친 노트 기준 점수율(%) | 102·103 |
| `score.total-rate` | float | 전체 노트 기준 점수율(%) | 115·116 |
| `score.combo`·`score.max-combo` | int | 콤보·최대 콤보 | 104·105, 75(play) |
| `score.count.<판정>` | int | 판정 수 | 110~114, 420 |
| `score.fast.<판정>`·`score.slow.<판정>` | int | FAST·SLOW 판정 수 | 410~419, 421·422 |
| `score.fast-total`·`score.slow-total` | int | FAST·SLOW 합계 | 423·424 |
| `score.combo-break` | int | 콤보 끊김 수 | 425 |
| `score.miss` | int | 미스 카운트 | 76 |
| `score.to-next-rank` | int | 다음 DJ LEVEL까지 점수 | 154 |
| `best.ex`·`best.rate`·`best.max-combo`·`best.miss` | | 이전 최고 기록 | 150·170, 183·184, 173, 176 |
| `best.diff-ex`·`best.diff-max-combo`·`best.diff-miss` | int | 최고 기록과 차이 | 152·172, 175, 178 |
| `target.ex`·`target.rate` | | 페이스메이커 타깃 | 121·151, 122·123·157·158 |
| `target.diff-ex` | int | 타깃과 차이 | 153 |
| `target.max-combo`·`target.miss` | int | 타깃의 최대 콤보·미스(옛 경로에 값이 없다) | 없음 |
| `gauge.value` | float | 게이지(%) | 107·407 |
| `chart.notes` | int | 노트 수 | 74, 106 |
| `chart.notes.normal`·`.ln`·`.scratch`·`.scratch-ln` | int | 종류별 노트 수 | 350~353 |
| `chart.level` | int | 레벨 | 96 |
| `chart.bpm.now`·`.min`·`.max`·`.main` | float | BPM | 160, 91, 90, 92 |
| `chart.density` | float | 평균 밀도 | 364·365 |
| `chart.total` | float | `#TOTAL` | 368 |
| `chart.length-sec` | int | 곡 길이(초). 분·초는 식으로 나눈다 | 1163·1164 |
| `play.time-sec`·`play.left-sec` | int | 지난·남은 시간(초) | 161~164 |
| `hispeed`·`green`·`duration-ms` | float·int·int | HS, 녹색 숫자, 표시 시간 | 310·311, 313, 312 |
| `lanecover.white`·`lift.white` | int | SUD+·LIFT 흰 숫자 | 14, 314 |
| `green.<sud>.<bpm>`·`duration-ms.<sud>.<bpm>` | int | SUD+ `on`·`off` × BPM `now`·`main`·`min`·`max`별 값 | 1312~1327 |
| `judge-timing-ms` | int | 판정 오프셋 | 12 |
| `timing.avg-abs-ms`·`timing.avg-ms`·`timing.stddev-ms` | float | 판정 차이 통계 | 372~377 |
| `record.play-count`·`.clear-count` | int | 곡 플레이·클리어 수 | 77·78 |
| `player.play-count`·`.clear-count`·`.fail-count` | int | 전체 | 30~32 |
| `folder.song-count` | int | 폴더 곡 수 | 300 |
| `clock.year`·`.month`·`.day`·`.hour`·`.minute`·`.second` | int | 결과를 만든 로컬 시각 | 21~26 |
| `result.clear-type`·`target.clear-type` | 열거형 | beatoraja `ClearType` | 370·371 |
| `setting.lane-option` | 열거형 `off`·`random`·`r-random`·`s-random`·`mirror` | 배치 옵션 | 42 |
| `setting.target` | int | 페이스메이커 타깃 칸 | 77 |
| `setting.hs-fix`·`setting.bga`·`setting.dp-option` | int | 버튼 칸 | 55, 72, 54 |

### 9.4 비율(0~1)

| 이름 | 번호(막대 = LR2 종류 + 100) |
|---|---|
| `rate.lanecover` | 4·5 |
| `rate.progress` | 6·101 |
| `rate.select-position` | 1 |
| `rate.score`·`rate.score-final` | 147·110, 111 |
| `rate.best-now`·`rate.best` | 112, 113 |
| `rate.target-now`·`rate.target` | 114, 115 |
| `rate.<판정>` | 140~144 |
| `rate.max-combo` | 145 |

DJ LEVEL 열거형 `aaa`·`aa`·`a`·`b`·`c`·`d`·`e`·`f`: `score.rank`(지금까지, 200~207·340~347), `result.rank`(300~307), `best.rank`(320~327).

### 9.5 문자열

| 이름 | 번호 |
|---|---|
| `chart.title`·`.subtitle`·`.full-title` | 10~12 |
| `chart.genre` | 13 |
| `chart.artist`·`.subartist`·`.full-artist` | 14~16 |
| `target.name` | 1 |
| `folder.path` | 1000 |

곡 바 램프 열거형(`bar.lamp`): `no-play`·`failed`·`clear`·`full-combo`. prismic 게이지는 IIDX NORMAL 하나라 이 넷뿐이다. 가져오기는 LR2 `#SRC_BAR_LAMP` 번호 0·1·3·6을 차례로 이 이름에 맞춘다(`src/select_skin.rs`의 `bar_lamp`).

### 9.6 사용자 타이머

스킨이 조건이나 값의 변화로 타이머를 만든다. 이름은 `my.`로 시작해야 한다.

```kdl
timer "my.full-gauge" on="gauge.full"          // 거짓→참이 될 때 켜진다
timer "my.ex-up" on-change="score.ex"          // 값이 바뀔 때마다 다시 켜진다
timer "my.danger" on="gauge.value < 30" off-when-false=#true
timer "my.pgreat" on-event="judge" when="judge.last == pgreat"   // PGREAT마다 다시 켜진다
```

- `on`: bool 식이 거짓에서 참으로 바뀌는 프레임에 켠다(이미 켜져 있으면 다시 켠다). `off-when-false`면 거짓이 될 때 끈다.
- `on-change`: 수 식의 값이 바뀌는 프레임에 다시 켠다.
- `on-event`: 그 타이머가 켜지거나 다시 켜질 때마다 켠다. `when`(bool 식)을 주면 참일 때만 켠다. `off-when-false`면 사건이 났는데 `when`이 거짓일 때 끈다. 게임 타이머나 먼저 선언한 사용자 타이머만 쓸 수 있다.
  - 판정 종류처럼 같은 값이 이어지는 것은 `on`으로 잡을 수 없다. `on="judge.last == pgreat"`는 PGREAT이 이어지면 첫 번째에만 켜진다.
  - 한 프레임에 여러 번 켜진 타이머는 마지막 하나만 본다. 장면이 시작될 때 이미 켜져 있던 타이머는 사건이 아니다.
- 켜진 시각은 `on`·`on-change`는 그 변화를 알아챈 프레임의 화면 시각이고, `on-event`는 원래 타이머가 켜진 시각이다. 매 프레임 평가하고 상태는 고정 배열에 둔다.
- beatoraja Lua의 `timer_util.timer_observe_boolean`은 가져오기가 `on`으로 바꾼다.

## 10. 부품

### 10.1 모든 화면

**`sprite`**: 그림 하나. 7절 규칙 그대로다.

**`rect`**: 그림 없이 그리는 사각형.

```kdl
rect x=780 y=40 w=440 h=330 fill="#101018" fill-to="#202040" fill-angle=90 radius=12 \
     border-width=2 border-color="#ffffff40" shadow-size=16 shadow-color="#00000080" shadow-y=4
```

- `fill`(기본 흰색)에서 `fill-to`까지 선형 그라데이션이다. `fill-to`가 없으면 단색이다. `fill-angle`은 진행 방향(도, 0 = 오른쪽, 90 = 아래)이다. 부품의 `color`·`alpha`를 전체에 곱한다.
- `radius`(기본 0)는 짧은 변의 절반까지다. 0이면 돌리거나 기울여도 가장자리를 다듬지 않는다. 이어 붙인 사각형 사이에 틈이 보이지 않게 하려는 것이다.
- 테두리는 사각형 안쪽에 그린다. `border-color`는 기본 흰색이고 `border-width`가 있어야 쓸 수 있다.
- `shadow-size`는 흐려지는 폭(px)이고 `shadow-x`·`shadow-y`만큼 옮긴다. `shadow-color`는 기본 검은색이다. `shadow-x`·`shadow-y`·`shadow-color`는 `shadow-size`가 있어야 쓸 수 있다. 그림자는 사각형 밖에만 그리므로 반투명한 사각형 밑으로 비치지 않는다.
- `fill-angle`은 `fill-to`가 있어야 쓸 수 있다. `fit`은 없다. 스킨 하나에 1024개까지 둘 수 있다.

**`number`**: 정수 값을 숫자 그림으로 그린다.

```kdl
number value="score.ex" digits=5 align="right" pad="blank" spacing=0 {
    src atlas="digits"
    key at-ms=0 x=1500 y=40 w=24 h=32      // 한 자리 칸 크기
}
```

- `value`: int 식. 없음이면 그리지 않는다.
- 칸 뜻(프레임 하나당): 10칸이면 0~9. 11칸이면 10번이 채움 칸(`pad="filler"`). 24칸이면 0~9, 채움, 부호, 음수 0~9, 음수 채움(LR2 `#SRC_NUMBER`와 같다). 프레임이 여럿이면 `cycle-ms`로 돈다.
- `align`: `left`·`right`·`center`. `pad`: `blank`·`zero`·`filler`.
- `decimals=N`: `float` 값의 소수 N자리를 점 칸과 함께 그린다 **(나중)**.

**`text`**

```kdl
text value="chart.title" font="title" align="center" { key at-ms=0 x=960 y=100 w=800 h=32 }
text literal="STAGE 1" font="ui" x=100 y=100 h=24
```

- `value`(string 이름) 또는 `literal` 중 하나다.
- 글자 높이는 `h`다. 넓이가 `w`를 넘으면 가로로 줄인다(기존과 같다).
- `x`는 `align`이 `left`면 왼쪽 끝, `center`면 가운데, `right`면 오른쪽 끝이다. `number`는 `align`과 상관없이 `x`가 자릿수 전체 칸의 왼쪽 끝이다.

**`bar`**: 비율 막대. `value`(0~1 float 식), `direction`(`right`·`left`·`up`·`down`).

**`slider`**: 값에 따라 움직이는 그림. `value`(0~1), `direction`(`up`·`right`·`down`·`left`), `range`(px).

**`image-index`**: int 값에 따라 칸을 고른다. `value`(int·열거형 식), `cells-per-value`(값 하나가 쓰는 칸 수, 그 칸을 `cycle-ms` 동안 돈다).

**`image-set`**: 값에 따라 `src` 자식 여럿 중 하나를 고른다. `value`(int 식).

### 10.2 플레이 화면

**`notes`**: 노트 레이어 자리. 하나만 둔다. 마디선을 먼저 그리고 노트를 그린다.

```kdl
notes offset="sys.notes, sys.lift" {
    lane "scratch" x=100 w=80 judge-y=830 note-h=12 length=830 {
        note       { src atlas="notes" cells="0" }
        ln-start   { src atlas="notes" cells="1" }
        ln-end     { src atlas="notes" cells="2" }
        ln-body    { src atlas="notes" cells="3" }
        ln-body-active { src atlas="notes" cells="4" }
        mine       { src atlas="notes" cells="5" }
    }
    // lane "1" … lane "7"
    bar-line  { src image="line"; key at-ms=0 x=100 y=829 w=560 h=2 }
    bpm-line  { src image="line"; key at-ms=0 x=100 y=829 w=560 h=2 }    // (선택)
    stop-line { src image="line"; key at-ms=0 x=100 y=829 w=560 h=2 }    // (선택)
}
```

- 레인 이름은 `scratch`, `1`~`7`이다. 없는 레인은 그리지 않는다. 노트 그림 자식은 `src` 하나만 받는다.
- `bar-line`·`bpm-line`·`stop-line`은 `sprite`와 같은 부품이고, 판정선 위치에 놓인 선 하나의 자리다. 선마다 판정선까지 남은 거리만큼 위로 옮겨 그린다(beatoraja `LaneRenderer`). 레인 폭에서 선 폭을 추측하지 않으려고 좌표를 직접 쓴다.

- `lane`: `x`·`w`는 레인 가로 위치이자 노트 폭, `judge-y`는 판정선(노트 아래 변이 닿는 y), `note-h`는 노트 높이다(LR2 `#DST_NOTE` 첫 줄의 `x`·`w`, `y + h`, `h`).
- `length`가 없으면 판정선에서 스킨 맨 위까지다(LR2 동작). 녹색 숫자, LIFT, SUD+가 이 길이를 기준으로 한다(beatoraja 스킨은 `note.dst.h`).
- `offset`은 모든 레인의 노트 위치·크기에 더한다.

**`judge-line`**: 판정선 그림. `sprite`와 같고 레이어 뜻만 다르다.

**`now-judge`**: 판정 문자와 콤보. 하나만 둔다.

```kdl
now-judge shift-by-combo=#true offset="sys.judge" {
    judge "pgreat" timer="judge" { src atlas="judge" cells="0..1" cycle-ms=40; key at-ms=0 x=810 y=500 w=200 h=80 }
    combo "pgreat" digits=4 align="center" { src atlas="combo-pg"; key at-ms=0 x=20 y=0 w=50 h=80 }
    // great, good, bad, poor, empty-poor
}
```

- 콤보 좌표는 판정 문자 기준이다. `x`는 판정 문자 왼쪽 끝에서, `y`는 판정 문자 아래 변에서 잰 콤보 아래 변이다. 콤보에는 위치 오프셋을 다시 더하지 않는다(판정 문자의 오프셋을 물려받는다). 콤보는 PGREAT·GREAT·GOOD일 때만 그린다(beatoraja `SkinJudge.prepare`).
- `shift-by-combo`면 콤보 폭의 절반만큼 판정 문자를 왼쪽으로 민다.
- `judge`는 `sprite`, `combo`는 `number`와 같은 속성을 받는다(`combo`에는 `value`가 없다). 종류 이름은 `judge.last` 열거형 이름이다.

**`gauge`**: 그루브 게이지.

```kdl
gauge cells=50 step-x=10 step-y=0 animation="random" anim-range=3 anim-cycle-ms=33 {
    src atlas="gauge"
    key at-ms=0 x=100 y=1000 w=10 h=30
}
```

- 키프레임 크기는 칸 하나, `step-x`·`step-y`는 칸 사이 간격(px)이다. `cells` 기본값은 50이다.
- 칸 뜻은 기존 `#SRC_GROOVEGAUGE`와 같다(켜진 빨강·파랑, 꺼진 빨강·파랑, `ex=#true`면 8칸, `flicker`면 빛나는 칸 추가).
- `animation`: `random`(기본)·`increase`·`decrease`·`flicker`. `anim-range` 기본 3, `anim-cycle-ms` 기본 33.

**`bga`**: BGA 영역. 키프레임과 `show-when`만 쓰고 `src`는 없다.

**`hidden-cover`**: HIDDEN+ 덮개. `disappear-line-y`, `line-follows-lift`, `follows-hidden-cover`(기존 `HiddenCover`와 같다).

**`timing-chart`**: 최근 판정 차이 그래프. `judge-width-ms`(필수), `line-width`(1~4, 기본 1), `colors`(필수, 7개: 가운데, 선, PGREAT, GREAT, GOOD, BAD, POOR), `decay`. `src`는 없다(흰 칸을 칠한다). 부품의 색·알파는 `colors`에 곱하고, 변형은 그래프 전체에 건다(아래 `gauge-chart`·`note-chart`·`bpm-chart`도 같다).

색 목록(`colors`)은 `"#rrggbb #rrggbbaa …"`처럼 공백이나 쉼표로 나눈 문자열이고, 개수가 정확해야 한다.

**`hit-error`**, **`note-timeline`** **(나중)**: ADR 0039에서 건너뛰던 beatoraja 부품.

### 10.3 곡 선택·결정·결과 화면

**`bar-list`**: 곡 바 레이어. 하나만 둔다(곡 선택).

```kdl
bar-list center=8 {
    body "song"   { src atlas="bar" cells="0" }
    body "folder" { src atlas="bar" cells="1" }
    slot 0 { off { key at-ms=0 x=1000 y=-60 w=900 h=60 } }
    slot 8 { on  { key at-ms=0 x=960 y=480 w=900 h=60 }
             off { key at-ms=0 x=1000 y=480 w=900 h=60 } }
    // … 칸 수는 기존 BAR_SLOT_COUNT와 같다
    title "song" font="bar" align="left" { key at-ms=0 x=80 y=12 w=700 h=36 }
    level "hyper" digits=2 { src atlas="level-digits"; key at-ms=0 x=20 y=14 w=20 h=30 }
    lamp "full-combo" { src atlas="lamp" cells="3"; key at-ms=0 x=0 y=0 w=10 h=60 }
    label "cn" { src image="cn-label"; key at-ms=0 x=800 y=10 w=60 h=20 }
    graph kind="lamp" { src atlas="bar-graph"; key at-ms=0 x=700 y=40 w=180 h=8 }
}
```

- 스크롤: `scroll="classic"`(기본)은 beatoraja `BarRenderer`처럼 움직인다. 한 칸 움직이는 동안 남은 비율만큼 이웃 칸 쪽으로 자리만 선형으로 옮긴다. `scroll="spring"`이면 목록 위치가 7.7절 `spring`으로 선택한 곡을 따라간다(`scroll-duration-ms`, `scroll-bounce`). 사용자 설정(`[select] bar_scroll = "classic"`·`"spring"`)이 있으면 스킨 값보다 우선한다. 설정이 `spring`이어도 스킨이 `scroll="spring"`이면 스킨의 길이와 bounce를 쓰고, `classic`이면 기본값(300ms, bounce 0)을 쓴다.
- 칸은 0~59(beatoraja `SkinBar`와 같은 60칸)이고 `center`가 선택한 곡 칸이다. `on`은 선택한 칸에서만 쓴다. 선택한 칸에 `on`이 없으면 `off`를 쓴다.
- 스프링은 같은 목록 안에서 선택이 바뀔 때마다(여러 칸을 건너뛰어도) 쓴다. 목록 끝과 처음은 이어져 있어 가까운 쪽으로 돈다. 폴더를 열거나 닫아 목록이 바뀌면 스프링 없이 바로 옮긴다.
- 스프링으로 움직이는 동안에는 이웃 칸과 자리뿐 아니라 크기·색·각도·배율도 섞는다. 가운데 칸에는 가장 가까운 바가 오므로 `on` 모양은 스크롤이 절반을 넘을 때 새 바로 넘어간다.
- 이웃 칸이 없는 양 끝 칸은 스크롤 중에 움직이지 않는다. 끝 칸은 화면 밖에 두는 것이 좋다.
- 바 부품 좌표는 그 칸 본문의 왼쪽 위 기준이다. 칸의 `move-x`·`move-y`는 바 부품도 함께 옮기지만 `scale`·`rotate`는 본문에만 건다.
- 종류 이름: `body`는 `song`·`folder`, `title`은 `song`·`folder`·`normal`(`song`·`folder`가 없을 때 쓴다. LR2 제목 번호 2·4·0이다. 그 밖의 번호는 곡 바가 그 종류를 만들지 않으므로 가져오기가 버린다), `level`은 `chart.difficulty` 이름, `lamp`·`player-lamp`는 `bar.lamp` 이름이다. `label`은 `ln`·`cn`·`mine`·`random`(LR2 `#SRC_BAR_LABEL` 0·3·2·1)이다. CN 차트는 `cn`을 그리고, 없으면 `ln`을 그린다(beatoraja `BarRenderer`). LR2 4번은 곡 바가 쓰지 않으므로 가져오기가 버린다.
- `lamp`가 없는 램프는 `player-lamp`(LR2 `#SRC_BAR_MY_LAMP`)를 쓴다.
- `body`는 `src` 하나만 받는다(위치는 칸에서 온다). `slot`의 `on`·`off`는 `src` 없는 키프레임 묶음이다. `title`은 `text`, `level`은 `number`(`value` 없음), 나머지는 `sprite`와 같은 속성을 받는다.
- `graph kind="lamp"`는 프레임 하나가 `bar.lamp` 수(4)칸, `kind="rank"`는 28칸(점수율 27등분, beatoraja `DirectoryBar`)이다.
- `center`와 그 칸의 `slot`은 필수다. `scroll-duration-ms`(기본 300)·`scroll-bounce`(기본 0)는 `scroll="spring"`일 때만 쓴다.

**`gauge-chart`**·**`note-chart`**·**`bpm-chart`**: 기존 `GaugeChart`·`NoteChart`·`BpmChart` 속성을 kebab-case로 쓴다(`delay-ms`, `line-width`, `kind="notes|judge|early-late"`, `background=#false`, `order-reverse`, `no-gap`, `no-gap-x`, `colors`). `bpm-chart` `colors`는 6개(기본, 최소, 최대, 그 밖, STOP, 바뀌는 선)이고 필수다. `background`는 `gauge-chart`와 `note-chart`에 있고, 끄면 바탕을 칠하지 않아 스킨이 그린 창이 비친다. 이 셋은 어느 화면에서나 쓸 수 있지만, 화면이 데이터를 주지 않으면 그리지 않는다(플레이 화면은 게이지 기록을 주지 않는다). `note-chart`는 플레이 중에 지금 곡 위치에 흰 세로선을 긋는다.

10.2절 부품은 플레이 화면, `bar-list`는 곡 선택 화면에서만 쓸 수 있다. `notes`·`now-judge`·`bar-list`는 스킨에 하나뿐이다.

**`result-gauge`** **(나중)**: 결과 화면 게이지 그래프.

## 11. 가져오기 규칙

LR2·Lua 스킨을 스킨 문서로 바꿀 때 지키는 규칙이다.

- 옵션 제목, 라벨, 파일 선택, 오프셋 제목은 원본 그대로 쓴다. 기존 `config.toml` 설정이 그대로 맞는다.
- `#IF`와 로드 때 정해지는 op는 가져오기 때 평가한다. 그래서 같은 스킨이라도 설정마다 가져온 결과가 다르다(캐시 키에 설정이 들어가는 이유).
- LR2 `acc`는 0 → `linear`, 1 → `in-quad`, 2 → `out-quad`, 3 → `step`으로 바꾼다.
- LR2 DST 대표값(타이머, loop, ease, blend, pivot)은 0이 아닌 첫 키프레임 값을 쓴다(beatoraja `SkinObject.setDestination`). loop −1은 `after-end="hide"`, `0 ≤ loop < 끝`이면 `after-end="loop"`와 `loop-from-ms`, 나머지는 `hold`다.
- LR2 DST 키프레임은 모든 값을 적는다(빠진 값 이어받기를 쓰지 않는다). 가져온 결과를 다시 내보내도 같게 하려는 것이다.
- LR2 `filter` 열은 렌더러가 쓰지 않으므로 버린다.
- beatoraja 좌표는 왼쪽 아래 원점이라 `y`를 `높이 − y − h`로 바꾼다.
- Lua `draw`·`value` 함수는 식으로 바꾼다. 바꾸지 못하면 경고하고 그 부품을 건너뛴다. 남은 부품 목록은 가져오기 보고서에 적는다.
- 이름표(9절)에 없는 번호는 경고하고 그 부품을 건너뛴다.

## 부록 A. 이징

`t`는 구간 안 진행도(0~1)다. `in`은 천천히 시작, `out`은 천천히 끝, `in-out`은 둘 다다. 곡선은 Robert Penner 이징 함수이고, 이름 구성은 osu-framework `Easing`과 맞췄다.

- `out-<곡선>`은 `1 − in(1 − t)`, `in-out-<곡선>`은 `in` 곡선을 반씩 이어 붙인 것이다. 그래서 `in-out-elastic`·`in-out-back`은 Penner의 별도 in-out 식(진동 주기·넘침 상수가 다르다)과 조금 다르다.

| 이름 | 뜻 |
|---|---|
| `linear` | t |
| `step` | 0(구간이 끝날 때 다음 값으로 바뀐다) |
| `in-quad`·`out-quad`·`in-out-quad` | 2제곱 |
| `in-cubic`·`out-cubic`·`in-out-cubic` | 3제곱 |
| `in-quart`·`out-quart`·`in-out-quart` | 4제곱 |
| `in-quint`·`out-quint`·`in-out-quint` | 5제곱 |
| `out-pow10` | 1 − (1 − t)¹⁰ |
| `in-sine`·`out-sine`·`in-out-sine` | 사인 |
| `in-expo`·`out-expo`·`in-out-expo` | 지수 |
| `in-circ`·`out-circ`·`in-out-circ` | 원 |
| `in-back`·`out-back`·`in-out-back` | 살짝 뒤로 갔다가 출발·지나쳤다가 돌아옴 |
| `in-elastic`·`out-elastic`·`in-out-elastic` | 탄성 진동 |
| `out-elastic-half`·`out-elastic-quarter` | `out-elastic`의 진동수를 1/2·1/4로 줄인 것(prismic 정의. 이름만 osu-framework와 같다) |
| `in-bounce`·`out-bounce`·`in-out-bounce` | 튕김 |
| `cubic-bezier(x1, y1, x2, y2)` | CSS `cubic-bezier`와 같다. 컴파일 때 `x1`·`x2`가 0~1인지 검사한다 |
| `steps(n)` | n단계 계단 |

- `back`·`elastic`은 0~1 밖으로 넘친다. 알파는 그린 뒤 0~1로 자르고, 크기·위치는 자르지 않는다.
- `cubic-bezier`는 고정 횟수 뉴턴법으로 풀고, 할당하지 않는다.
