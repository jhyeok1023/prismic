# skin-preview

`.pskin` 스킨(플레이·곡 선택·결정·결과)을 게임과 같은 렌더러(`prismic-render`, `prismic-gpu`)로 그려 PNG와 동영상으로 저장한다. 차트·점수·BGA는 가짜이고, 화면과 GPU가 없는 곳에서도 돈다. 게임 빌드에 끼지 않도록 워크스페이스 밖에 있다.

필요한 것: SDL 3.4, ImageMagick(`import`), Xvfb, Vulkan 드라이버(GPU가 없으면 lavapipe). `video.sh`는 ffmpeg도 쓴다.

## 스크린샷

```sh
tools/skin-preview/preview.sh <skin.pskin> <출력 접두어> <폭> <높이> <ms,ms,…> [key=value …]
tools/skin-preview/preview.sh docs/skin-examples/prismic/play.pskin /tmp/shot- 1920 1080 -1500,6000 sud=300 lift=100
```

파일 이름은 `<접두어><시각>.png`다. 화면 종류는 스킨의 `screen`을 따른다.

### 플레이

시각은 첫 마디 시작이 0이고 READY는 −2500이다.

| key | 뜻 |
|---|---|
| `end` | 차트 길이(ms, 기본 60000). 1500ms 뒤에 페이드아웃한다 |
| `judge`, `judge-from` | `judge-from`(기본 0)부터 이 판정만 낸다. PGREAT 0, GREAT 1, GOOD 2, BAD 3, POOR 4. 처음부터 `judge=0`이면 풀콤보다 |
| `fail` | 이 시각에 게이지가 바닥난다 |
| `gauge` | 시작 게이지(%, 기본 22) |
| `sud`, `lift` | SUD+와 LIFT의 흰 숫자 |
| `start` | 이 시각부터 600ms 동안 START를 누른다 |
| `bga=0`, `stagefile=0`, `best=0` | BGA, 스테이지파일, 내 기록이 없는 차트로 본다 |
| `opt:<제목>=<번호>` | 스킨 옵션. 번호는 선언 순서로 0부터다 |

### 곡 선택·결정·결과

시각은 장면 시작이 0이다.

| key | 뜻 |
|---|---|
| `moves`, `move` | `move`(기본 1000)부터 곡을 `moves`번 아래로 옮긴다. 키를 누르고 있을 때처럼 두 번째부터 50ms 간격이다 |
| `folders=1` | 폴더 목록(최상위)을 보여 준다 |
| `spring` | 0이면 `classic`, 1이면 `spring` 스크롤로 바꾼다. 없으면 스킨 값을 따른다 |
| `start`, `setting` | 이 시각부터 1500ms 동안 옵션 패널 1(START), 3(START+SELECT)을 연다 |
| `fail=1`, `fc=1` | FAILED, FULL COMBO 결과로 본다 |
| `end` | 이 시각에 페이드아웃을 시작한다 |
| `stagefile=0`, `best=0`, `opt:<제목>=<번호>` | 플레이와 같다 |

## 동영상

```sh
tools/skin-preview/video.sh <skin.pskin> <출력.mp4> <시작 ms> <끝 ms> [key=value …]
```

1280×720, 30fps다. 8초 구간에 1분 남짓 걸린다.
