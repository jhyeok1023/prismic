---
paths:
  - "crates/prismic-bga/**"
  - "src/bga_assets.rs"
---

# BGA

- BGA 파일 찾기와 디코딩은 `prismic-bga`가 맡는다. SDL·GPU에 의존하지 않는다. 동영상은 FFmpeg(`ffmpeg-next`)로 디코딩한다(docs/adr/0004-bga-ffmpeg-streaming.md).
- BGA 이미지는 로드 때 전부 디코딩해 GPU에 올린다. 레이어(07)용 검은색 투명 사본도 로드 때 만든다.
- BGA 동영상은 로드 때 열고 첫 프레임들을 채운다. 플레이 중에는 디코드 스레드 하나가 화면 차트 시각을 따라 앞서 디코딩한다. 메인 스레드는 미리 만든 프레임을 꺼내 업로드만 하고, 디코더를 기다리지 않는다. 동영상 끝은 컨테이너 길이가 아니라 디코더의 EOF로 안다.
- BGA 레이어와 영역 맞춤은 IIDX에 없으므로 beatoraja `BGAProcessor`를 따른다. POOR BGA(채널 06)는 BMS 기능이지만 IIDX는 판정과 상관없이 BGA를 계속 재생하므로 그리지도 읽지도 않는다(사용자 결정).
- 차트가 가리키는 파일(차트 파일, 키음, BGA, `#BANNER`·`#STAGEFILE`)은 일반 파일일 때만 크기 상한을 두고 읽는다(`prismic_fs::read_regular_file`, 동영상은 `ensure_regular_file`). 상한은 쓰는 크레이트에 둔다. 차트 폴더 밖이나 `..` 경로는 막지 않는다(beatoraja와 같음).
