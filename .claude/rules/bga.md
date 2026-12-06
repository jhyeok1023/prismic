---
paths:
  - "crates/prismic-bga/**"
  - "src/bga_assets.rs"
---

# BGA

- BGA 파일 찾기와 디코딩은 `prismic-bga`가 맡는다. SDL·GPU에 의존하지 않는다. 동영상은 Linux와 Windows 모두 FFmpeg(`ffmpeg-next`, LGPL 공유 빌드)로 디코딩한다(docs/adr/0004-bga-ffmpeg-streaming.md).
- BGA 이미지는 로드 때 전부 디코딩해 GPU에 올린다. 레이어(07)용 검은색 투명 사본도 로드 때 만든다.
- BGA 동영상은 로드 때 열고 첫 프레임들을 채운다. 플레이 중에는 디코드 스레드 하나가 화면 차트 시각을 따라 앞서 디코딩한다. 메인 스레드는 미리 만든 프레임을 꺼내 업로드만 하고, 디코더를 기다리지 않는다. 동영상 끝은 컨테이너 길이가 아니라 디코더의 EOF로 안다.
- BGA 레이어와 영역 맞춤은 IIDX에 없으므로 beatoraja `BGAProcessor`를 따른다. POOR BGA(채널 06)는 BMS 기능이지만 IIDX는 판정과 상관없이 BGA를 계속 재생하므로 그리지도 읽지도 않는다(사용자 결정).
