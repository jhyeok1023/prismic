---
paths:
  - "crates/prismic-bms/**"
---

# 차트 파싱과 시각

- BMS 렉싱과 파싱은 `prismic-bms` 크레이트에서 직접 구현한다. `bms-rs`는 `#LNOBJ`, 03 채널 BPM, 같은 시각 BGA 레이어 처리가 틀려서 쓰지 않는다.
- 차트 시각은 로드할 때 절대 시간으로 변환한다. 변환에 BPM 변경, `#STOP`, 마디 길이 변경을 반영한다.
- BMS와 bmson은 beat(4분음표 수) 기준 타이밍 코어(`timing::BeatTiming`)를 함께 쓴다. BMS는 마디 위치를, bmson은 `y ÷ resolution`을 beat로 바꿔 넣는다.
- bmson은 serde·serde_json으로 읽고 1.0.0 명세 필드만 해석한다. beatoraja 확장 필드(`mine_channels`, `key_channels`, `scroll_events`, `ln_type`, 노트 `t`·`up` 등)는 무시하고 경고 로그를 남긴다(docs/adr/0035-bmson-support.md).
- 플레이 중에는 차트 시각을 다시 계산하지 않는다.
- 차트 시각은 `i64` 나노초로 저장한다. f64는 로드 중 누적에만 쓰고, 오브젝트마다 한 번만 반올림한다. 구간마다 반올림하면서 누적하지 않는다.
- 차트 시각 상한은 24시간(`timing::MAX_CHART_TIME_SEC`)이다. `BeatTiming::build`가 넘거나 유한하지 않은 시각을 `LoadError::ChartTooLong`으로 거부하므로 로드된 차트의 시각 연산은 포화 연산 없이 넘치지 않는다. 입력 BPM·STOP·마디 길이 값 자체는 더 제한하지 않는다(기믹 차트 호환).
- `#RANDOM`은 자체 구현한 SplitMix64로 뽑는다. 같은 입력과 같은 시드면 모든 플랫폼에서 같은 차트가 나와야 한다(리플레이). 알고리즘, 상수, 난수를 뽑는 순서를 바꾸지 않는다.
- 로드 결과가 `HashMap` 순회 순서에 영향을 받으면 안 된다.
- 차트 변환과 판정 로직은 SDL3와 오디오 출력 코드에 의존하지 않는다. 창 없이 테스트할 수 있어야 한다.
