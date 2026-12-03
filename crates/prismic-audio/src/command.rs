/// 게임 스레드가 믹서에 보내는 명령. 콜백에서 해제할 것이 없도록 `Copy`만 담는다.
/// `keysound`는 `KeysoundBank` 인덱스, `frame`은 믹서 절대 프레임, `chart_frame`은 차트 0 기준 프레임이다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MixerCommand {
    /// `frame`에서 재생을 시작한다. 이미 지난 프레임이면 다음 사이클 맨 앞에서 시작한다.
    PlayAt {
        keysound: u16,
        frame: u64,
    },
    /// 차트 0이 믹서 프레임 `chart_zero_frame`이 되도록 타임라인을 시작한다.
    /// 그 시점에 이미 지난 타임라인 이벤트는 재생하지 않는다.
    StartTimeline {
        chart_zero_frame: u64,
    },
    /// 타임라인 진행을 멈춘다. 울리고 있는 보이스는 그대로 둔다.
    StopTimeline,
    /// 타임라인 커서를 `chart_frame` 이후 첫 이벤트로 옮긴다.
    SeekTimeline {
        chart_frame: u64,
    },
    StopAllVoices,
}
