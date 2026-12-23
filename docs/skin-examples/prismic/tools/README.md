# prismic 스킨 그림 만들기

`img/`의 그림은 모두 여기 스크립트가 만든다. 그림을 고치려면 PNG가 아니라 스크립트를 고친다.

- `metal.py`: 깎은 금속 판, 유리 창, 네온, 삼잎 문양을 그리는 도구
- `make_images.py`: 플레이 화면 그림과 네 화면이 같이 쓰는 그림을 하나씩 만드는 함수들
- `make_screen_images.py`: 곡 선택·결정·결과 화면 그림을 만드는 함수들. 쓰는 법은 같다

```sh
pip install numpy scipy pillow
python3 make_images.py <글꼴 폴더>                 # 전부
python3 make_images.py <글꼴 폴더> frame_left bomb  # 함수 이름을 준 것만
python3 make_screen_images.py <글꼴 폴더>          # 곡 선택·결정·결과
```

글꼴 폴더에는 [google/fonts](https://github.com/google/fonts)의 파일 셋을 이 이름 그대로 넣는다. 모두 SIL OFL 1.1이고 저장소에는 넣지 않는다.

| 파일 | 쓰는 곳 |
|---|---|
| `ofl/michroma/Michroma-Regular.ttf` | 이름표, 숫자 |
| `ofl/tektur/Tektur[wdth,wght].ttf` | 판정 문자, 콤보 |
| `ofl/chakrapetch/ChakraPetch-Bold.ttf` | 작은 글자 |

고친 뒤에는 `tools/skin-preview`(저장소 루트)로 화면을 확인한다.
