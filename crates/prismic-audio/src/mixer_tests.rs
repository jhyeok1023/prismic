use std::sync::Arc;

use super::*;
use crate::tuning::LATE_PLAY_MARGIN_FRAMES;

fn mono(samples: &[f32]) -> Keysound {
    Keysound {
        channels: KeysoundChannels::Mono,
        samples: samples.into(),
    }
}

fn stereo(samples: &[f32]) -> Keysound {
    Keysound {
        channels: KeysoundChannels::Stereo,
        samples: samples.into(),
    }
}

fn bank(sounds: Vec<Keysound>) -> Arc<KeysoundBank> {
    Arc::new(KeysoundBank::whole_files(sounds))
}

fn render_frames(render: &mut MixerRender, frames: usize) -> Vec<f32> {
    let mut out = vec![0.0; frames * 2];
    render.render(&mut out);
    out
}

fn left(out: &[f32]) -> Vec<f32> {
    out.iter().step_by(2).copied().collect()
}

const ONE: [f32; 4] = [0.25; 4];

#[test]
fn timeline_event_starts_at_exact_frame() {
    let timeline = vec![TimelineEvent {
        frame: 3,
        keysound: 0,
    }];
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), timeline);
    control.send(MixerCommand::StartTimeline {
        chart_zero_frame: 2,
    });
    let out = render_frames(&mut render, 8);
    assert_eq!(left(&out), vec![0.0, 0.0, 0.0, 0.0, 0.0, 0.25, 0.25, 0.25]);
    let out = render_frames(&mut render, 4);
    assert_eq!(left(&out), vec![0.25, 0.0, 0.0, 0.0]);
    assert!(control.is_finished());
}

#[test]
fn mono_goes_to_both_channels_and_stereo_keeps_sides() {
    let sounds = vec![mono(&[0.5]), stereo(&[0.125, -0.125])];
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), bank(sounds), Vec::new());
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 0,
    });
    control.send(MixerCommand::PlayAt {
        keysound: 1,
        frame: 0,
    });
    let out = render_frames(&mut render, 1);
    assert_eq!(out, vec![0.625, 0.375]);
}

#[test]
fn output_is_clamped() {
    let sounds = vec![mono(&[0.75]), mono(&[0.75])];
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), bank(sounds), Vec::new());
    for keysound in 0..2 {
        control.send(MixerCommand::PlayAt { keysound, frame: 0 });
    }
    assert_eq!(render_frames(&mut render, 1), vec![1.0, 1.0]);
}

#[test]
fn retrigger_cuts_previous_voice_at_new_start_frame() {
    let timeline = vec![
        TimelineEvent {
            frame: 0,
            keysound: 0,
        },
        TimelineEvent {
            frame: 2,
            keysound: 0,
        },
    ];
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), timeline);
    control.send(MixerCommand::StartTimeline {
        chart_zero_frame: 0,
    });
    let out = render_frames(&mut render, 8);
    // 겹쳤다면 2~3 프레임이 0.5가 된다.
    assert_eq!(
        left(&out),
        vec![0.25, 0.25, 0.25, 0.25, 0.25, 0.25, 0.0, 0.0]
    );
}

#[test]
fn different_keysounds_overlap() {
    let (mut control, _input, mut render) = create_mixer(
        MixerConfig::default(),
        bank(vec![mono(&ONE), mono(&ONE)]),
        Vec::new(),
    );
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 0,
    });
    control.send(MixerCommand::PlayAt {
        keysound: 1,
        frame: 2,
    });
    let out = render_frames(&mut render, 4);
    assert_eq!(left(&out), vec![0.25, 0.25, 0.5, 0.5]);
}

fn slice(file: u16, start_frame: u64, frame_count: Option<u64>) -> KeysoundSliceFrames {
    KeysoundSliceFrames {
        file,
        start_frame,
        frame_count,
    }
}

const RAMP: [f32; 6] = [0.0625, 0.125, 0.1875, 0.25, 0.3125, 0.375];

#[test]
fn slice_plays_its_range_of_the_file() {
    let bank = KeysoundBank::whole_files(vec![mono(&RAMP)]).with_slices(&[slice(0, 2, Some(3))]);
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), Arc::new(bank), Vec::new());
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 1,
    });
    let out = render_frames(&mut render, 6);
    assert_eq!(left(&out), vec![0.0, 0.1875, 0.25, 0.3125, 0.0, 0.0]);
}

#[test]
fn slice_is_clamped_to_the_file_end() {
    let bank = KeysoundBank::whole_files(vec![mono(&RAMP)]).with_slices(&[
        slice(0, 4, None),
        slice(0, 5, Some(10)),
        slice(0, 9, None),
    ]);
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), Arc::new(bank), Vec::new());
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 0,
    });
    control.send(MixerCommand::PlayAt {
        keysound: 2,
        frame: 1,
    });
    let out = render_frames(&mut render, 4);
    assert_eq!(left(&out), vec![0.3125, 0.375, 0.0, 0.0]);
}

#[test]
fn another_slice_of_the_same_file_cuts_the_previous_voice() {
    let bank = KeysoundBank::whole_files(vec![mono(&RAMP), mono(&ONE)]).with_slices(&[
        slice(0, 0, None),
        slice(0, 3, None),
        slice(1, 0, None),
    ]);
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), Arc::new(bank), Vec::new());
    for (keysound, frame) in [(0, 0), (2, 0), (1, 2)] {
        control.send(MixerCommand::PlayAt { keysound, frame });
    }
    let out = render_frames(&mut render, 6);
    assert_eq!(
        left(&out),
        vec![
            0.0625 + 0.25,
            0.125 + 0.25,
            0.25 + 0.25,
            0.3125 + 0.25,
            0.375,
            0.0
        ]
    );
}

#[test]
fn oldest_voice_is_stolen_when_pool_is_full() {
    let long = vec![0.0; 100];
    let mut sounds: Vec<Keysound> = (0..MIN_VOICE_COUNT).map(|_| mono(&long)).collect();
    sounds.push(mono(&[0.5; 100]));
    let (mut control, _input, mut render) = create_mixer(
        MixerConfig::new(MIN_VOICE_COUNT, DEFAULT_QUANTUM_FRAMES),
        bank(sounds),
        Vec::new(),
    );
    for keysound in 0..=MIN_VOICE_COUNT as u16 {
        control.send(MixerCommand::PlayAt { keysound, frame: 0 });
    }
    let out = render_frames(&mut render, 1);
    assert_eq!(out, vec![0.5, 0.5]);
    assert_eq!(control.counters().stolen_voices, 1);
}

#[test]
fn invalid_voice_count_falls_back_to_default() {
    assert_eq!(
        MixerConfig::new(8, DEFAULT_QUANTUM_FRAMES).voice_count(),
        DEFAULT_VOICE_COUNT
    );
    assert_eq!(
        MixerConfig::new(4096, DEFAULT_QUANTUM_FRAMES).voice_count(),
        DEFAULT_VOICE_COUNT
    );
    assert_eq!(
        MixerConfig::new(64, DEFAULT_QUANTUM_FRAMES).voice_count(),
        64
    );
}

#[test]
fn invalid_quantum_falls_back_to_default() {
    let quantum = |frames| MixerConfig::new(DEFAULT_VOICE_COUNT, frames).quantum_frames();
    assert_eq!(quantum(0), DEFAULT_QUANTUM_FRAMES);
    assert_eq!(quantum(MAX_QUANTUM_FRAMES + 1), DEFAULT_QUANTUM_FRAMES);
    assert_eq!(quantum(256), 256);
}

#[test]
fn input_keysound_delay_follows_quantum() {
    let (control, mut input, mut render) = create_mixer(
        MixerConfig::new(DEFAULT_VOICE_COUNT, 256),
        bank(vec![mono(&ONE)]),
        Vec::new(),
    );
    let input_ns = 2_000_000_000;
    render.publish_clock(0, input_ns);
    assert!(input.play_for_input(0, input_ns));
    let out = render_frames(&mut render, 1_000);
    let first_sound = left(&out).iter().position(|&sample| sample != 0.0);
    // 256프레임(한 사이클) + 48프레임(1ms 여유).
    assert_eq!(first_sound, Some(256 + 48));
    assert_eq!(control.counters().late_plays, 0);
}

#[test]
fn full_queue_drops_and_counts() {
    let (mut control, _input, _render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), Vec::new());
    let mut accepted = 0;
    for _ in 0..2000 {
        if control.send(MixerCommand::StopAllVoices) {
            accepted += 1;
        }
    }
    assert_eq!(accepted, 1024);
    assert_eq!(control.counters().dropped_commands, 2000 - 1024);
}

#[test]
fn past_schedule_play_starts_at_cycle_start_without_counting_as_late() {
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), Vec::new());
    render_frames(&mut render, 8);
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 3,
    });
    let out = render_frames(&mut render, 4);
    assert_eq!(left(&out), vec![0.25; 4]);
    assert_eq!(control.counters().past_schedule_plays, 1);
    assert_eq!(control.counters().late_plays, 0);
}

#[test]
fn only_plays_later_than_one_cycle_and_margin_count_as_late() {
    let quantum_frames = 32;
    let tolerance_frames = u64::from(quantum_frames) + LATE_PLAY_MARGIN_FRAMES;
    let (mut control, _input, mut render) = create_mixer(
        MixerConfig::new(DEFAULT_VOICE_COUNT, quantum_frames),
        bank(vec![mono(&ONE)]),
        Vec::new(),
    );
    render_frames(&mut render, 1_000);
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 1_000 - tolerance_frames,
    });
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 1_000 - tolerance_frames - 1,
    });
    render_frames(&mut render, 4);
    let counters = control.counters();
    assert_eq!(counters.past_schedule_plays, 2);
    assert_eq!(counters.late_plays, 1);
}

#[test]
fn late_frames_are_summed_and_maxed() {
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), Vec::new());
    render_frames(&mut render, 8);
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 3,
    });
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 6,
    });
    render_frames(&mut render, 4);
    let counters = control.counters();
    assert_eq!(counters.past_schedule_plays, 2);
    assert_eq!(counters.total_late_frames, 5 + 2);
    assert_eq!(counters.max_late_frames, 5);
    assert_eq!(counters.max_late_start_frame, 8);
    assert_eq!(counters.late_histogram, [2, 0, 0, 0, 0, 0]);
}

#[test]
fn late_histogram_puts_long_delays_in_the_last_bucket() {
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), Vec::new());
    render_frames(&mut render, 2000);
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 1900,
    });
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 0,
    });
    render_frames(&mut render, 4);
    let counters = control.counters();
    assert_eq!(counters.late_histogram, [0, 1, 0, 0, 0, 1]);
    assert_eq!(counters.max_late_frames, 2000);
}

#[test]
fn output_latency_summary_is_unknown_until_recorded() {
    let (control, _input, render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), Vec::new());
    assert_eq!(control.counters().output_latency, None);
    render.record_output_latency(9_000_000);
    render.record_output_latency(4_000_000);
    render.record_output_latency(5_000_000);
    assert_eq!(
        control.counters().output_latency,
        Some(NsSummary {
            min_ns: 4_000_000,
            max_ns: 9_000_000,
            average_ns: 6_000_000,
        })
    );
}

#[test]
fn future_play_waits_for_its_frame() {
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), Vec::new());
    control.send(MixerCommand::PlayAt {
        keysound: 0,
        frame: 6,
    });
    let out = render_frames(&mut render, 4);
    assert_eq!(left(&out), vec![0.0; 4]);
    assert!(!control.is_finished());
    let out = render_frames(&mut render, 4);
    assert_eq!(left(&out), vec![0.0, 0.0, 0.25, 0.25]);
    assert_eq!(control.counters().late_plays, 0);
}

#[test]
fn start_skips_events_already_past_and_seek_moves_cursor() {
    let timeline: Vec<TimelineEvent> = (0..4)
        .map(|i| TimelineEvent {
            frame: i * 10,
            keysound: 0,
        })
        .collect();
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&[0.5])]), timeline);
    render_frames(&mut render, 15);
    // 차트 0이 프레임 0이었다고 하면 0, 10은 이미 지났다.
    control.send(MixerCommand::StartTimeline {
        chart_zero_frame: 0,
    });
    let out = render_frames(&mut render, 10);
    assert_eq!(left(&out).iter().filter(|&&s| s != 0.0).count(), 1);
    assert_eq!(left(&out)[5], 0.5);

    control.send(MixerCommand::SeekTimeline { chart_frame: 31 });
    render_frames(&mut render, 100);
    assert!(control.is_finished());
}

#[test]
fn stop_timeline_halts_events() {
    let timeline = vec![TimelineEvent {
        frame: 5,
        keysound: 0,
    }];
    let (mut control, _input, mut render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), timeline);
    control.send(MixerCommand::StartTimeline {
        chart_zero_frame: 0,
    });
    control.send(MixerCommand::StopTimeline);
    let out = render_frames(&mut render, 10);
    assert!(out.iter().all(|&s| s == 0.0));
    assert!(!control.is_finished());
}

#[test]
fn chart_ns_to_frame_rounds_and_clamps() {
    assert_eq!(frame_from_chart_ns(-5), 0);
    assert_eq!(frame_from_chart_ns(1_000_000_000), 48_000);
    // 1프레임 = 20833.33ns
    assert_eq!(frame_from_chart_ns(10_416), 0);
    assert_eq!(frame_from_chart_ns(10_417), 1);
}

#[test]
fn clock_snapshot_round_trips_and_extrapolates() {
    let (control, input, render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), Vec::new());
    assert_eq!(control.clock(), None);
    assert_eq!(input.clock(), None);
    render.publish_clock(48_000, 2_000_000_000);
    let clock = control.clock().expect("게시했다");
    assert_eq!(
        clock,
        ClockSnapshot {
            frame: 48_000,
            heard_ns: 2_000_000_000
        }
    );
    assert_eq!(clock.frame_at(3_000_000_000), 96_000);
    assert_eq!(clock.frame_at(0), 0);

    assert_eq!(input.clock(), Some(clock));
}

#[test]
fn input_play_starts_schedule_delay_after_input_time() {
    let (control, mut input, mut render) =
        create_mixer(MixerConfig::default(), bank(vec![mono(&ONE)]), Vec::new());
    let input_ns = 2_000_000_000;
    render.publish_clock(0, input_ns);
    assert!(input.play_for_input(0, input_ns));
    let out = render_frames(&mut render, 1_000);
    let first_sound = left(&out).iter().position(|&sample| sample != 0.0);
    // 128프레임(한 사이클) + 48프레임(1ms 여유).
    assert_eq!(first_sound, Some(128 + 48));
    assert_eq!(control.counters().late_plays, 0);
}

#[test]
fn input_schedule_delay_is_quantum_plus_wake_margin() {
    assert_eq!(
        input_schedule_delay_ns(DEFAULT_QUANTUM_FRAMES),
        2_666_666 + 1_000_000
    );
    assert_eq!(input_schedule_delay_ns(256), 5_333_333 + 1_000_000);
}

#[test]
fn chart_ns_from_frame_is_relative_to_chart_zero() {
    assert_eq!(chart_ns_from_frame(48_000 + 100, 100), 1_000_000_000);
    assert_eq!(chart_ns_from_frame(100, 48_100), -1_000_000_000);
    assert_eq!(chart_ns_from_frame(0, 0), 0);
}
