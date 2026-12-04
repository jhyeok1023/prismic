use prismic_bms::{BgaEvent, BgaImageId, BgaLayer};

/// 동영상 하나를 처음부터 재생하는 구간. `end_ns`는 같은 레이어가 다른 BGA로 바뀌거나 같은 동영상이 다시
/// 시작되는 시각이고(포함하지 않음), 그런 이벤트가 없으면 `i64::MAX`다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct Segment {
    pub(crate) start_ns: i64,
    pub(crate) end_ns: i64,
}

/// 베이스·레이어 채널에서 `video`가 나올 때마다 처음부터 재생한다(beatoraja `BGAProcessor.getBGAData`).
/// 같은 시각에 같은 레이어 이벤트가 여럿이면 뒤의 것만 남으므로 길이 0인 구간은 만들지 않는다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/play/bga/BGAProcessor.java
pub(crate) fn video_segments(events: &[BgaEvent], video: BgaImageId) -> Vec<Segment> {
    let mut segments: Vec<Segment> = Vec::new();
    for (index, event) in events.iter().enumerate() {
        if event.image != video || event.layer == BgaLayer::Poor {
            continue;
        }
        let end_ns = events[index + 1..]
            .iter()
            .find(|later| {
                later.layer == event.layer
                    || (later.image == video && later.layer != BgaLayer::Poor)
            })
            .map_or(i64::MAX, |later| later.time_ns);
        if end_ns <= event.time_ns {
            continue;
        }
        if segments
            .last()
            .is_some_and(|last| last.start_ns == event.time_ns)
        {
            continue;
        }
        segments.push(Segment {
            start_ns: event.time_ns,
            end_ns,
        });
    }
    segments
}
