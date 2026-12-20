use super::*;

const NANOS_PER_SECOND: i64 = 1_000_000_000;

fn load(body: &str) -> Chart {
    let source = format!("#PLAYER 1\n#BPM 120\n#WAV01 a.wav\n#WAV02 b.wav\n{body}");
    load_chart(source.as_bytes()).expect("테스트 차트는 로드돼야 한다")
}

fn note_times_ns(chart: &Chart, lane: Lane) -> Vec<i64> {
    chart
        .notes
        .iter()
        .filter(|note| note.lane == lane)
        .map(|note| note.time_ns)
        .collect()
}

#[test]
fn first_beat_of_measure_one_at_120_bpm_is_two_seconds() {
    let chart = load("#00111:01\n");
    assert_eq!(
        note_times_ns(&chart, Lane::Key1),
        vec![2 * NANOS_PER_SECOND]
    );
}

#[test]
fn bpm_change_applies_from_its_position() {
    // 03 채널은 16진수 BPM이다. F0 = 240.
    let chart = load("#00103:F0\n#00111:0001\n");
    assert_eq!(
        note_times_ns(&chart, Lane::Key1),
        vec![2 * NANOS_PER_SECOND + NANOS_PER_SECOND / 2]
    );
}

#[test]
fn stop_delays_following_notes_but_not_notes_at_its_position() {
    // 192 = 4박, 120 BPM에서 2초.
    let chart = load("#STOP01 192\n#00109:01\n#00111:0101\n");
    assert_eq!(
        note_times_ns(&chart, Lane::Key1),
        vec![2 * NANOS_PER_SECOND, 5 * NANOS_PER_SECOND]
    );
    assert_eq!(
        chart.stops,
        vec![StopEvent {
            time_ns: 2 * NANOS_PER_SECOND,
            duration_ns: 2 * NANOS_PER_SECOND,
        }]
    );
}

#[test]
fn stop_uses_bpm_changed_at_same_position() {
    let chart = load("#STOP01 192\n#00103:F0\n#00109:01\n#00111:0001\n");
    assert_eq!(
        chart.stops[0].duration_ns, NANOS_PER_SECOND,
        "BPM 240에서 4박 STOP은 1초"
    );
    assert_eq!(
        note_times_ns(&chart, Lane::Key1),
        vec![3 * NANOS_PER_SECOND + NANOS_PER_SECOND / 2]
    );
}

#[test]
fn stop_length_ignores_measure_length() {
    let chart = load("#STOP01 192\n#00102:0.5\n#00109:01\n#00111:01\n");
    assert_eq!(chart.stops[0].duration_ns, 2 * NANOS_PER_SECOND);
}

#[test]
fn measure_length_change_shifts_later_measures() {
    let chart = load("#00102:0.5\n#00211:01\n");
    assert_eq!(
        note_times_ns(&chart, Lane::Key1),
        vec![3 * NANOS_PER_SECOND]
    );
    assert_eq!(
        &chart.bar_lines_ns[..3],
        &[0, 2 * NANOS_PER_SECOND, 3 * NANOS_PER_SECOND]
    );
}

#[test]
fn many_bpm_changes_do_not_accumulate_rounding_error() {
    const MEASURES: i128 = 400;
    let mut body = String::from("#BPM01 133.33\n#BPM02 177.77\n");
    for measure in 0..MEASURES {
        let bpm_id = if measure % 2 == 0 { "01" } else { "02" };
        body.push_str(&format!("#{measure:03}08:{bpm_id}\n"));
    }
    body.push_str(&format!("#{MEASURES:03}11:01\n"));
    let chart = load(&body);

    // 한 쌍(133.33 한 마디 + 177.77 한 마디)의 길이를 정수 유리수로 정확히 계산한다.
    // 240 / (13333/100) + 240 / (17777/100) = 24000 × (13333 + 17777) / (13333 × 17777) 초
    let numerator_ns: i128 =
        (MEASURES / 2) * 24_000 * (13_333 + 17_777) * i128::from(NANOS_PER_SECOND);
    let denominator: i128 = 13_333 * 17_777;
    let expected_ns = (numerator_ns + denominator / 2) / denominator;

    let actual_ns = i128::from(note_times_ns(&chart, Lane::Key1)[0]);
    assert!(
        (actual_ns - expected_ns).abs() <= 1,
        "expected {expected_ns}, got {actual_ns}"
    );
}

#[test]
fn lntype1_pairs_long_notes_and_drops_unpaired_one() {
    let chart = load("#LNTYPE 1\n#00151:0102\n#00152:01\n");
    let long_notes: Vec<_> = chart
        .notes
        .iter()
        .filter(|note| matches!(note.kind, NoteKind::Long { .. }))
        .collect();
    assert_eq!(long_notes.len(), 1);
    let note = long_notes[0];
    assert_eq!(note.lane, Lane::Key1);
    assert_eq!(note.time_ns, 2 * NANOS_PER_SECOND);
    assert_eq!(
        note.kind,
        NoteKind::Long {
            end_time_ns: 3 * NANOS_PER_SECOND,
            end_beat: 6.0,
            end_keysound: Some(KeysoundId(1)),
        }
    );
    assert!(note_times_ns(&chart, Lane::Key2).is_empty());
}

#[test]
fn lnobj_marks_end_of_long_note() {
    let chart = load("#WAVZZ end.wav\n#LNOBJ ZZ\n#00116:01ZZ\n");
    assert_eq!(chart.notes.len(), 1);
    assert_eq!(chart.notes[0].lane, Lane::Scratch);
    assert!(matches!(
        chart.notes[0].kind,
        NoteKind::Long {
            end_time_ns,
            ..
        } if end_time_ns == 3 * NANOS_PER_SECOND
    ));
}

#[test]
fn lntype1_keeps_end_keysound_only_when_it_differs_from_start() {
    let chart = load("#LNTYPE 1\n#00151:0102\n#00152:0101\n");
    let end_keysounds: Vec<_> = chart
        .notes
        .iter()
        .filter_map(|note| match note.kind {
            NoteKind::Long { end_keysound, .. } => Some((note.lane, end_keysound)),
            _ => None,
        })
        .collect();
    assert_eq!(
        end_keysounds,
        vec![(Lane::Key1, Some(KeysoundId(1))), (Lane::Key2, None)]
    );
}

#[test]
fn lnobj_end_has_no_keysound() {
    let chart = load("#WAVZZ end.wav\n#LNOBJ ZZ\n#00116:01ZZ\n");
    assert!(matches!(
        chart.notes[0].kind,
        NoteKind::Long {
            end_keysound: None,
            ..
        }
    ));
}

#[test]
fn mine_keeps_raw_damage_and_has_no_keysound_without_wav00() {
    let chart = load("#00111:01\n#001D2:0AZZ\n");
    let mines: Vec<_> = chart
        .notes
        .iter()
        .filter_map(|note| match note.kind {
            NoteKind::Mine { damage_raw } => Some((note.lane, note.keysound, damage_raw)),
            _ => None,
        })
        .collect();
    assert_eq!(
        mines,
        vec![(Lane::Key2, None, 10), (Lane::Key2, None, 1295)]
    );
}

#[test]
fn random_branch_selects_only_matching_if() {
    let chart =
        load("#SETRANDOM 2\n#IF 1\n#00111:01\n#ENDIF\n#IF 2\n#00112:01\n#ENDIF\n#ENDRANDOM\n");
    assert!(note_times_ns(&chart, Lane::Key1).is_empty());
    assert_eq!(
        note_times_ns(&chart, Lane::Key2),
        vec![2 * NANOS_PER_SECOND]
    );
}

#[test]
fn seven_key_lanes_follow_beat_channel_layout() {
    let chart = load("#00116:01\n#00111:01\n#00115:01\n#00118:01\n#00119:01\n");
    let lanes: Vec<_> = chart.notes.iter().map(|note| note.lane).collect();
    assert_eq!(
        lanes,
        vec![
            Lane::Scratch,
            Lane::Key1,
            Lane::Key5,
            Lane::Key6,
            Lane::Key7
        ]
    );
}

#[test]
fn out_of_scope_lanes_are_skipped() {
    let chart = load("#00111:01\n#00121:01\n#00117:01\n");
    assert_eq!(chart.notes.len(), 1);
}

#[test]
fn bgm_and_keysound_ids_are_dense() {
    let chart = load("#00101:0201\n#00111:02\n");
    assert_eq!(chart.keysound_paths.len(), 2);
    assert_eq!(
        chart.bgm_events,
        vec![
            BgmEvent {
                time_ns: 2 * NANOS_PER_SECOND,
                keysound: KeysoundId(1),
            },
            BgmEvent {
                time_ns: 3 * NANOS_PER_SECOND,
                keysound: KeysoundId(0),
            },
        ]
    );
    assert_eq!(chart.notes[0].keysound, Some(KeysoundId(1)));
}

#[test]
fn chart_without_bpm_uses_130() {
    let chart = load_chart(b"#PLAYER 1\n#WAV01 a.wav\n#00111:01\n").expect("로드돼야 한다");
    assert_eq!(chart.meta.initial_bpm, 130.0);
    // 4박 × 60 / 130 = 1.846153846...초
    assert_eq!(chart.notes[0].time_ns, 1_846_153_846);
}

#[test]
fn lnobj_converts_every_pair_regardless_of_header_position() {
    // #LNOBJ 헤더가 노트보다 앞에 있어도 모든 끝 노트에 적용돼야 한다.
    let chart =
        load("#WAVZZ end.wav\n#LNOBJ ZZ\n#00111:01ZZ0102\n#00211:ZZ\n#00212:ZZ\n#00213:01\n");
    let key1: Vec<_> = chart
        .notes
        .iter()
        .filter(|note| note.lane == Lane::Key1)
        .map(|note| (note.time_ns, matches!(note.kind, NoteKind::Long { .. })))
        .collect();
    assert_eq!(
        key1,
        vec![
            (2 * NANOS_PER_SECOND, true),
            (3 * NANOS_PER_SECOND, false),
            (3 * NANOS_PER_SECOND + NANOS_PER_SECOND / 2, true),
        ]
    );
    assert!(
        note_times_ns(&chart, Lane::Key2).is_empty(),
        "시작 없는 끝 노트는 버린다"
    );
    assert_eq!(
        note_times_ns(&chart, Lane::Key3),
        vec![4 * NANOS_PER_SECOND]
    );
}

#[test]
fn integer_bpm_channel_rest_is_not_bpm_zero() {
    // 03 채널의 `00`은 쉼표다. BPM 0으로 읽으면 0으로 나누게 된다.
    // 1마디 앞 절반은 120 BPM으로 1초, 뒤 절반은 240 BPM으로 0.5초.
    let chart = load("#00103:00F0\n#00211:01\n");
    assert_eq!(
        note_times_ns(&chart, Lane::Key1),
        vec![3 * NANOS_PER_SECOND + NANOS_PER_SECOND / 2]
    );
}

#[test]
fn mine_plays_wav00() {
    let chart = load("#WAV00 explode.wav\n#001D1:01\n");
    assert_eq!(
        chart.keysound_paths[0],
        std::path::PathBuf::from("explode.wav")
    );
    assert_eq!(chart.notes[0].keysound, Some(KeysoundId(0)));
}

#[test]
fn bga_layers_at_same_time_are_all_kept() {
    let chart = load("#BMP01 a.bmp\n#BMP02 b.bmp\n#00104:01\n#00107:02\n#00111:01\n");
    let layers: Vec<_> = chart.bga_events.iter().map(|event| event.layer).collect();
    assert_eq!(layers, vec![BgaLayer::Base, BgaLayer::Overlay]);
}

#[test]
fn same_seed_reproduces_same_chart() {
    let source = b"#PLAYER 1\n#BPM 120\n#WAV01 a.wav\n#RANDOM 4\n#IF 1\n#00111:01\n#ENDIF\n#IF 2\n#00112:01\n#ENDIF\n#IF 3\n#00113:01\n#ENDIF\n#IF 4\n#00114:01\n#ENDIF\n#ENDRANDOM\n";
    let mut lanes_seen = Vec::new();
    for seed in 0..32 {
        let first = load_chart_with_seed(source, seed).expect("로드돼야 한다");
        let second = load_chart_with_seed(source, seed).expect("로드돼야 한다");
        assert_eq!(first, second);
        assert_eq!(first.random_seed, seed);
        lanes_seen.push(first.notes[0].lane);
    }
    lanes_seen.sort();
    lanes_seen.dedup();
    assert_eq!(lanes_seen.len(), 4, "시드가 다르면 다른 분기가 뽑혀야 한다");
}

#[test]
fn random_branches_are_fixed_for_a_given_seed() {
    // 리플레이 호환성 고정용. SplitMix64나 #RANDOM 처리 순서를 바꾸면 이 값이 바뀐다.
    let source = b"#PLAYER 1\n#BPM 120\n#WAV01 a.wav\n#RANDOM 4\n#IF 1\n#00111:01\n#ENDIF\n#IF 2\n#00112:01\n#ENDIF\n#IF 3\n#00113:01\n#ENDIF\n#IF 4\n#00114:01\n#ENDIF\n#ENDRANDOM\n";
    let lanes: Vec<_> = (0..4)
        .map(|seed| {
            load_chart_with_seed(source, seed)
                .expect("로드돼야 한다")
                .notes[0]
                .lane
        })
        .collect();
    assert_eq!(lanes, vec![Lane::Key4, Lane::Key2, Lane::Key3, Lane::Key2]);
}

#[test]
fn header_reads_metadata_without_notes() {
    let source = "#PLAYER 1\n#TITLE Song\n#ARTIST someone\n#PLAYLEVEL 10\n#DIFFICULTY 3\n\
                  #BPM 150\n#STAGEFILE s.png\n#WAV01 a.wav\n#00118:01\n";
    let meta = header_of(source.as_bytes(), 0).unwrap();
    assert_eq!(meta.title.as_deref(), Some("Song"));
    assert_eq!(meta.artist.as_deref(), Some("someone"));
    assert_eq!(meta.play_level, Some(10));
    assert_eq!(meta.difficulty, Some(3));
    assert_eq!(meta.initial_bpm, 150.0);
    assert_eq!(meta.stage_file, Some(std::path::PathBuf::from("s.png")));
}

#[test]
fn header_reads_preview() {
    let source = "#PREVIEW preview.ogg\n#00118:01\n";
    let meta = header_of(source.as_bytes(), 0).unwrap();
    assert_eq!(meta.preview, Some(std::path::PathBuf::from("preview.ogg")));
}

#[test]
fn empty_stagefile_and_banner_are_none() {
    let source = "#STAGEFILE \n#BANNER\n#00118:01\n";
    let meta = header_of(source.as_bytes(), 0).unwrap();
    assert_eq!(meta.stage_file, None);
    assert_eq!(meta.banner, None);
}

#[test]
fn header_applies_random_blocks() {
    let source = "#RANDOM 1\n#IF 1\n#TITLE inside\n#ENDIF\n#ENDRANDOM\n#00119:01\n";
    let meta = header_of(source.as_bytes(), 0).unwrap();
    assert_eq!(meta.title.as_deref(), Some("inside"));
    assert_eq!(meta.initial_bpm, 130.0);
}

#[test]
fn header_accepts_only_single_play_charts() {
    let header = |body: &str| header_of(format!("#TITLE t\n{body}").as_bytes(), 0);
    assert!(header("#00158:0101\n").is_ok());
    assert!(header("#001D9:01\n").is_ok());
    assert!(matches!(
        header("#00101:01\n#00117:01\n"),
        Err(LoadError::NoPlayableNotes)
    ));
    assert!(matches!(
        header("#00118:01\n#00121:01\n"),
        Err(LoadError::NotSinglePlay)
    ));
    assert!(matches!(
        header("#00118:01\n#001E2:01\n"),
        Err(LoadError::NotSinglePlay)
    ));
}

#[test]
fn library_rejects_five_key_charts() {
    let header = |body: &str| header_of(format!("#TITLE t\n{body}").as_bytes(), 0);
    let is_five_key = |body: &str| matches!(header(body), Err(LoadError::NotSevenKey));
    assert!(is_five_key("#00111:01\n#00115:01\n#00116:01\n"));
    assert!(is_five_key("#00111:01\n#00118:0000\n"));
    assert!(header("#00111:01\n#00119:0001\n").is_ok());
    assert!(header("#00111:01\n#00139:01\n").is_ok());
    assert!(header("#00158:0101\n").is_ok());
    assert!(header("#00111:01\n#001D8:01\n").is_ok());
}

#[test]
fn library_and_full_load_share_the_file_sha256() {
    let source = b"#TITLE t\n#00118:01\n";
    let header = header_of(source, 0).unwrap();
    let chart = load_chart_with_seed(source, 0).unwrap();
    assert_eq!(header.sha256, chart.meta.sha256);
    // `printf '#TITLE t\n#00118:01\n' | sha256sum`
    assert_eq!(header.sha256[..4], [0x15, 0x7e, 0x95, 0x0c]);
}

fn header_of(bytes: &[u8], seed: u64) -> Result<ChartMeta, LoadError> {
    library_chart(bytes, seed).map(|library| library.chart.meta)
}

#[test]
fn library_chart_takes_title_and_notes_from_the_same_random_branch() {
    let source = "#RANDOM 2\n#00218:01\n#IF 1\n#TITLE one\n#00111:01\n#ENDIF\n\
                  #IF 2\n#TITLE two\n#00112:01\n#ENDIF\n#ENDRANDOM\n";
    for seed in 0..8 {
        let library = library_chart(source.as_bytes(), seed).unwrap();
        assert!(library.has_random);
        let expected_lane = match library.chart.meta.title.as_deref() {
            Some("one") => Lane::Key1,
            Some("two") => Lane::Key2,
            other => panic!("unexpected title {other:?}"),
        };
        assert_eq!(library.chart.notes[0].lane, expected_lane);
    }
    assert!(!library_chart(b"#00118:01\n", 0).unwrap().has_random);
}

fn bmson(info_extra: &str, body: &str) -> String {
    format!(
        r#"{{"version":"1.0.0","info":{{"title":"T","init_bpm":120,"resolution":240{info_extra}}},{body}}}"#
    )
}

fn load_bmson_text(text: &str) -> Chart {
    load_bmson(text.as_bytes()).expect("테스트 bmson은 로드돼야 한다")
}

const ONE_NOTE: &str =
    r#""sound_channels":[{"name":"a.wav","notes":[{"x":1,"y":0,"l":0,"c":false}]}]"#;

#[test]
fn bmson_pulses_follow_bpm_and_stop_events() {
    // 120 BPM에서 240 pulse = 1박 = 0.5초. 같은 pulse에서는 BPM을 먼저 바꾸고 그 BPM으로 STOP 길이를 정한다.
    let chart = load_bmson_text(&bmson(
        "",
        r#""bpm_events":[{"y":480,"bpm":240}],"stop_events":[{"y":480,"duration":240}],
        "sound_channels":[{"name":"a.wav","notes":[
            {"x":1,"y":240,"l":0,"c":false},{"x":2,"y":480,"l":0,"c":false},{"x":8,"y":720,"l":0,"c":false}]}]"#,
    ));
    let times: Vec<(Lane, i64)> = chart.notes.iter().map(|n| (n.lane, n.time_ns)).collect();
    assert_eq!(
        times,
        vec![
            (Lane::Key1, NANOS_PER_SECOND / 2),
            (Lane::Key2, NANOS_PER_SECOND),
            (Lane::Scratch, NANOS_PER_SECOND + NANOS_PER_SECOND / 4 * 2),
        ]
    );
    assert_eq!(chart.notes[2].beat, 3.0);
    assert_eq!(
        chart.stops,
        vec![StopEvent {
            time_ns: NANOS_PER_SECOND,
            duration_ns: NANOS_PER_SECOND / 4,
        }]
    );
}

#[test]
fn bmson_continuation_notes_slice_one_file() {
    // 0과 480(c=true)은 이어 재생, 960(c=false)은 처음부터, 1200(c=true)이 마지막이라 끝까지 재생한다.
    // 같은 pulse의 BGM(480)은 다음 노트를 찾을 때 건너뛰고, 같은 위치에서 같은 구간을 재생한다.
    let chart = load_bmson_text(&bmson(
        "",
        r#""sound_channels":[{"name":"stem.wav","notes":[
            {"x":1,"y":0,"l":0,"c":false},{"x":2,"y":480,"l":0,"c":true},{"x":0,"y":480,"l":0,"c":true},
            {"x":3,"y":960,"l":0,"c":false},{"x":4,"y":1200,"l":0,"c":true}]}]"#,
    ));
    let slice_of = |lane: Lane| {
        let note = chart.notes.iter().find(|note| note.lane == lane).unwrap();
        chart.keysounds[usize::from(note.keysound.unwrap().0)]
    };
    let second = NANOS_PER_SECOND;
    let slice = |start_ns, length_ns| KeysoundSlice {
        file: 0,
        start_ns,
        length_ns,
    };
    assert_eq!(
        chart.keysound_paths,
        vec![std::path::PathBuf::from("stem.wav")]
    );
    assert_eq!(slice_of(Lane::Key1), slice(0, Some(second)));
    assert_eq!(slice_of(Lane::Key2), slice(second, None));
    assert_eq!(slice_of(Lane::Key3), slice(0, Some(second / 2)));
    assert_eq!(slice_of(Lane::Key4), slice(second / 2, None));
    let bgm = chart.keysounds[usize::from(chart.bgm_events[0].keysound.0)];
    assert_eq!(bgm, slice(second, None));
}

#[test]
fn bmson_long_notes_and_overlaps() {
    let chart = load_bmson_text(&bmson(
        "",
        r#""sound_channels":[{"name":"a.wav","notes":[
            {"x":1,"y":0,"l":480,"c":false},{"x":1,"y":240,"l":0,"c":false},{"x":1,"y":960,"l":0,"c":false}]}]"#,
    ));
    assert_eq!(chart.notes.len(), 2);
    assert_eq!(
        chart.notes[0].kind,
        NoteKind::Long {
            end_time_ns: NANOS_PER_SECOND,
            end_beat: 2.0,
            end_keysound: None,
        }
    );
    assert_eq!(chart.notes[1].time_ns, 2 * NANOS_PER_SECOND);
    assert_eq!(chart.bgm_events.len(), 1);
    assert_eq!(chart.bgm_events[0].time_ns, NANOS_PER_SECOND / 2);
}

#[test]
fn bmson_bar_lines_come_from_lines_or_default_to_four_beats() {
    let given = load_bmson_text(&bmson(
        "",
        &format!(r#""lines":[{{"y":0}},{{"y":720}}],{ONE_NOTE}"#),
    ));
    assert_eq!(given.bar_lines_ns, vec![0, 3 * NANOS_PER_SECOND / 2]);
    let generated = load_bmson_text(&bmson(
        "",
        r#""sound_channels":[{"name":"a.wav","notes":[{"x":1,"y":1000,"l":0,"c":false}]}]"#,
    ));
    assert_eq!(
        generated.bar_lines_ns,
        vec![0, 2 * NANOS_PER_SECOND, 4 * NANOS_PER_SECOND]
    );
}

#[test]
fn bmson_generated_bar_lines_are_capped() {
    // BPM이 아주 커야 마디 수는 상한을 넘으면서 시각은 `LoadError::ChartTooLong` 상한 안에 든다.
    for (resolution, y) in [("1e-300", 1000u64), ("240", 1_000_000_000_000_000_000)] {
        let text = format!(
            r#"{{"version":"1.0.0","info":{{"title":"T","init_bpm":1e308,"resolution":{resolution}}},"sound_channels":[{{"name":"a.wav","notes":[{{"x":1,"y":{y},"l":0,"c":false}}]}}]}}"#
        );
        let chart = load_bmson_text(&text);
        assert!(chart.bar_lines_ns.len() <= 1001);
    }
}

#[test]
fn chart_times_beyond_the_cap_are_rejected() {
    let cases = [
        "#BPM 1e-300\n#00111:01\n",
        "#BPM01 5e-324\n#00108:01\n#00111:01\n",
        "#STOP01 1e300\n#00109:01\n#00111:01\n#00211:01\n",
        // 무한대 마디 길이: 마디 처음의 노트는 inf × 0 = NaN beat가 된다.
        "#00102:1e308\n#00111:01\n",
        "#00102:1e300\n#00111:01\n",
        // 2⁻⁹ BPM에서 첫 마디 4박은 34시간이다.
        "#BPM 0.001953125\n#00011:01\n",
    ];
    for body in cases {
        let source = format!("#PLAYER 1\n#BPM 120\n#WAV01 a.wav\n{body}");
        assert!(
            matches!(load_chart(source.as_bytes()), Err(LoadError::ChartTooLong)),
            "{body:?}"
        );
    }
    let library = library_chart(b"#PLAYER 1\n#BPM 1e-300\n#00118:01\n", 0);
    assert!(matches!(library, Err(LoadError::ChartTooLong)));
}

#[test]
fn extreme_but_bounded_timing_still_loads() {
    // 2⁻⁸ BPM에서 첫 마디 4박은 61440초(17시간)로 상한 안이다.
    let slow = load("#BPM 0.00390625\n#00011:01\n");
    assert_eq!(slow.bar_lines_ns.last(), Some(&(61_440 * NANOS_PER_SECOND)));

    let warp = load("#BPM 150\n#BPM01 1000000000\n#BPM02 150\n#00108:0102\n#00111:01\n#00211:01\n");
    assert_eq!(
        note_times_ns(&warp, Lane::Key1),
        vec![1_600_000_000, 2_400_000_120],
        "1e9 BPM 2박은 120ns"
    );

    let stop_at_huge_bpm = load("#BPM 1e300\n#STOP01 1e300\n#00109:01\n#00111:01\n");
    assert_eq!(
        stop_at_huge_bpm.stops,
        vec![StopEvent {
            time_ns: 0,
            duration_ns: 1_250_000_000
        }]
    );
}

#[test]
fn bmson_times_beyond_the_cap_are_rejected() {
    let note = |y: u64, l: u64| {
        format!(
            r#""sound_channels":[{{"name":"a.wav","notes":[{{"x":1,"y":{y},"l":{l},"c":false}}]}}]"#
        )
    };
    let cases = [
        bmson("", &note(1_000_000_000_000_000_000, 0)),
        bmson("", &note(240, u64::MAX)),
        format!(
            r#"{{"version":"1.0.0","info":{{"title":"T","init_bpm":120,"resolution":1e-300}},{}}}"#,
            note(1000, 0)
        ),
        // 마지막 pulse의 STOP은 그 위치 오브젝트보다 뒤에 끝나므로 STOP이 끝나는 시각까지 봐야 걸린다.
        bmson(
            "",
            &format!(
                r#""lines":[{{"y":0}}],"stop_events":[{{"y":240,"duration":{}}}],{}"#,
                i64::MAX,
                note(240, 0)
            ),
        ),
        bmson(
            "",
            &format!(r#""lines":[{{"y":9000000000000000}}],{}"#, note(240, 0)),
        ),
        bmson(
            "",
            &format!(
                r#""bga":{{"bga_header":[{{"id":1,"name":"a.png"}}],"bga_events":[{{"y":9000000000000000,"id":1}}]}},{}"#,
                note(240, 0)
            ),
        ),
        // 기본 마디선은 마지막 노트 다음 마디까지 만들므로 그 마디선 시각도 본다.
        bmson(
            "",
            &format!(
                r#""bpm_events":[{{"y":240,"bpm":1e-300}}],{}"#,
                note(240, 0)
            ),
        ),
    ];
    for text in cases {
        assert!(
            matches!(load_bmson(text.as_bytes()), Err(LoadError::ChartTooLong)),
            "{text}"
        );
    }

    let with_lines = bmson(
        "",
        &format!(
            r#""lines":[{{"y":0}}],"bpm_events":[{{"y":240,"bpm":1e-300}}],{}"#,
            note(240, 0)
        ),
    );
    assert_eq!(load_bmson_text(&with_lines).notes[0].time_ns, 500_000_000);
}

#[test]
fn bmson_long_note_end_saturates_instead_of_overflowing() {
    let text = format!(
        r#"{{"version":"1.0.0","info":{{"title":"T","init_bpm":1e308,"resolution":240}},"sound_channels":[{{"name":"a.wav","notes":[{{"x":1,"y":{},"l":1000,"c":false}}]}}]}}"#,
        u64::MAX - 500
    );
    let note = load_bmson_text(&text).notes[0];
    let NoteKind::Long { end_time_ns, .. } = note.kind else {
        panic!("l이 있으면 롱노트다: {note:?}");
    };
    assert!(end_time_ns >= note.time_ns);
}

#[test]
fn bmson_meta_and_defaults() {
    let chart = load_bmson_text(&bmson(
        r#","chart_name":"SP HYPER","level":9,"subartists":["obj: a","BGA: b"],
        "eyecatch_image":"s.png","banner_image":"","preview_music":"p.wav","mode_hint":"beat-7k""#,
        ONE_NOTE,
    ));
    assert_eq!(chart.meta.subtitle.as_deref(), Some("[SP HYPER]"));
    assert_eq!(chart.meta.play_level, Some(9));
    assert_eq!(chart.meta.sub_artist.as_deref(), Some("obj: a / BGA: b"));
    assert_eq!(chart.meta.stage_file, Some("s.png".into()));
    assert_eq!(chart.meta.banner, None);
    assert_eq!(chart.meta.total, Some(ChartTotal::PercentOfDefault(100.0)));
    assert_eq!(chart.meta.initial_bpm, 120.0);
}

#[test]
fn bmson_rejects_other_modes_and_invalid_json() {
    let mode =
        |hint: &str| load_bmson(bmson(&format!(r#","mode_hint":"{hint}""#), ONE_NOTE).as_bytes());
    assert!(matches!(mode("beat-5k"), Err(LoadError::NotSevenKey)));
    assert!(matches!(mode("beat-14k"), Err(LoadError::NotSinglePlay)));
    assert!(matches!(
        mode("popn-9k"),
        Err(LoadError::UnsupportedMode(_))
    ));
    assert!(matches!(load_bmson(b"{"), Err(LoadError::InvalidBmson(_))));
}

#[test]
fn bmson_ignores_extension_fields_and_reads_bom() {
    let text = bmson(
        r#","ln_type":2"#,
        r#""mine_channels":[],"sound_channels":[{"name":"a.wav","notes":[{"x":1,"y":0,"l":0,"c":false,"t":3}]}]"#,
    );
    let bytes = [b"\xEF\xBB\xBF".as_slice(), text.as_bytes()].concat();
    assert_eq!(load_bmson(&bytes).unwrap().notes.len(), 1);
}

#[test]
fn bmson_bga_layers_use_header_ids() {
    let chart = load_bmson_text(&bmson(
        "",
        &format!(
            r#""bga":{{"bga_header":[{{"id":5,"name":"bga.mp4"}},{{"id":7,"name":"l.png"}}],
            "bga_events":[{{"y":0,"id":5}}],"layer_events":[{{"y":240,"id":7}}],"poor_events":[{{"y":0,"id":7}}]}},{ONE_NOTE}"#
        ),
    ));
    assert_eq!(
        chart.bga_paths,
        vec![std::path::PathBuf::from("bga.mp4"), "l.png".into()]
    );
    assert_eq!(
        chart.bga_events,
        vec![
            BgaEvent {
                time_ns: 0,
                layer: BgaLayer::Base,
                image: BgaImageId(0)
            },
            BgaEvent {
                time_ns: NANOS_PER_SECOND / 2,
                layer: BgaLayer::Overlay,
                image: BgaImageId(1)
            },
        ]
    );
}
