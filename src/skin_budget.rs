use prismic_pskin::CompiledSkin;
use prismic_pskin::model::Part;
use prismic_render::{
    bpm_chart_sprite_budget, note_chart_sprite_budget, timing_chart_sprite_budget,
};
use prismic_skin::{PlaySkin, SkinObject};

/// 곡마다 달라지는 그래프 크기.
#[derive(Debug, Clone, Copy, Default)]
pub(crate) struct ChartSizes {
    /// 노트 분포 그래프 열 수(1초 한 열).
    pub(crate) note_columns: usize,
    /// BPM 그래프 속도 변화 수.
    pub(crate) speed_changes: usize,
}

/// `#SRC_GROOVEGAUGE`에 칸 수가 없을 때 쓰는 칸 수(beatoraja `LR2SkinCSVLoader`).
const DEFAULT_GAUGE_PARTS: usize = 50;
/// 깜빡임 게이지는 칸마다 위에 하나를 더 그릴 수 있다.
const SPRITES_PER_GAUGE_PART: usize = 2;
/// BGA 영역 하나: 베이스(또는 검은 칸)와 레이어.
const SPRITES_PER_BGA_AREA: usize = 2;
/// 글자 오브젝트 하나가 그릴 수 있는 글자 수. 곡 제목·아티스트는 이보다 짧다고 본다(넘치면 뒷글자가 빠진다).
const SPRITES_PER_TEXT: usize = 128;

/// 한 프레임에 필요한 스프라이트 수: 노트 몫 + 스킨 오브젝트가 한 프레임에 그릴 수 있는 최대 수.
/// 플레이 중에 다시 할당하지 않도록 창을 띄우기 전에 정한다.
pub(crate) fn sprite_capacity(
    skin: Option<&PlaySkin>,
    note_capacity: usize,
    charts: ChartSizes,
) -> usize {
    let Some(skin) = skin else {
        return note_capacity;
    };
    let skin_sprites: usize = skin
        .objects
        .iter()
        .map(|object| match object {
            SkinObject::Image(_)
            | SkinObject::JudgeLine(_)
            | SkinObject::BarGraph(_)
            | SkinObject::Slider(_)
            | SkinObject::Hidden(_) => 1,
            SkinObject::Text(_) => SPRITES_PER_TEXT,
            SkinObject::Number(number) => number.digits as usize,
            SkinObject::Notes => 0,
            SkinObject::Bga(_) => SPRITES_PER_BGA_AREA,
            SkinObject::GrooveGauge(gauge) => {
                let parts = usize::try_from(gauge.parts)
                    .ok()
                    .filter(|&parts| parts > 0)
                    .unwrap_or(DEFAULT_GAUGE_PARTS);
                parts * SPRITES_PER_GAUGE_PART
            }
            SkinObject::ImageIndex(_) => 1,
            SkinObject::NoteChart(_) => note_chart_sprite_budget(charts.note_columns),
            SkinObject::BpmChart(_) => bpm_chart_sprite_budget(charts.speed_changes),
            SkinObject::TimingChart(chart) => timing_chart_sprite_budget(chart.judge_width_ms),
            SkinObject::NowJudge(now_judge) => {
                let combo_digits = now_judge
                    .combos
                    .iter()
                    .flatten()
                    .map(|combo| combo.digits as usize)
                    .max()
                    .unwrap_or(0);
                1 + combo_digits
            }
        })
        .sum();
    note_capacity + skin_sprites
}

/// `sprite_capacity`의 자체 형식 스킨판.
pub(crate) fn native_sprite_capacity(
    skin: &CompiledSkin,
    note_capacity: usize,
    charts: ChartSizes,
) -> usize {
    let skin_sprites: usize = skin
        .walk_parts()
        .map(|part| match part {
            Part::Group(_) => 0,
            Part::Rect(_)
            | Part::Sprite { .. }
            | Part::Bar { .. }
            | Part::Slider { .. }
            | Part::ImageIndex { .. }
            | Part::ImageSet { .. }
            | Part::JudgeLine(_)
            | Part::HiddenCover(_) => 1,
            Part::Text(_) => SPRITES_PER_TEXT,
            Part::Number(number) => usize::from(number.digits.digits),
            Part::Notes(_) => 0,
            Part::Bga(_) => SPRITES_PER_BGA_AREA,
            Part::Gauge(gauge) => usize::from(gauge.cells) * SPRITES_PER_GAUGE_PART,
            Part::NowJudge(now_judge) => {
                let combo_digits = now_judge
                    .combos
                    .iter()
                    .flatten()
                    .map(|combo| usize::from(combo.digits.digits))
                    .max()
                    .unwrap_or(0);
                1 + combo_digits
            }
            Part::TimingChart(chart) => timing_chart_sprite_budget(chart.judge_width_ms),
            Part::NoteChart(_) => note_chart_sprite_budget(charts.note_columns),
            Part::BpmChart(_) => bpm_chart_sprite_budget(charts.speed_changes),
            // 플레이 화면은 게이지 기록과 곡 목록을 주지 않아 그려지지 않는다.
            Part::GaugeChart(_) | Part::BarList(_) => 0,
        })
        .sum();
    note_capacity + skin_sprites
}
