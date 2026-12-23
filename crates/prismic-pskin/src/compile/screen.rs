//! 화면 전용 부품(docs/skin-format.md 10.2~10.3절).

use super::{Compiler, Props, arg_str, parse_color};
use crate::model::*;
use crate::names::{EnumKind, LANES};
use crate::spring::Spring;
use crate::tree::{Node, Prop, Value};

const PLAY_PARTS: [&str; 7] = [
    "notes",
    "judge-line",
    "now-judge",
    "gauge",
    "bga",
    "hidden-cover",
    "timing-chart",
];
const SELECT_PARTS: [&str; 1] = ["bar-list"];
const ANY_SCREEN_PARTS: [&str; 3] = ["gauge-chart", "note-chart", "bpm-chart"];
const LANE_SPRITES: [&str; 6] = [
    "note",
    "ln-start",
    "ln-end",
    "ln-body",
    "ln-body-active",
    "mine",
];
const SINGLETONS: [&str; 3] = ["notes", "now-judge", "bar-list"];
const DEFAULT_GAUGE_CELLS: u16 = 50;
const DEFAULT_GAUGE_ANIM_RANGE: u16 = 3;
const DEFAULT_GAUGE_ANIM_CYCLE_MS: i32 = 33;
const MAX_CHART_LINE_WIDTH: f32 = 4.0;

pub(super) fn is_screen_part(name: &str) -> bool {
    PLAY_PARTS
        .iter()
        .chain(&SELECT_PARTS)
        .chain(&ANY_SCREEN_PARTS)
        .any(|part| *part == name)
}

impl Compiler<'_> {
    pub(super) fn screen_part(&mut self, node: &Node, props: &mut Props<'_>) -> Option<Part> {
        let name = node.name.as_str();
        let screen_ok = if PLAY_PARTS.contains(&name) {
            self.skin.screen == Screen::Play
        } else if SELECT_PARTS.contains(&name) {
            self.skin.screen == Screen::Select
        } else {
            true
        };
        if !screen_ok {
            self.error(
                node.loc,
                format!("{name} cannot be used on this screen (docs/skin-format.md 10)"),
            );
        }
        if let Some(key) = SINGLETONS.into_iter().find(|key| *key == name) {
            if self.singletons.contains(&key) {
                self.error(node.loc, format!("only one {name} is allowed"));
                return None;
            }
            self.singletons.push(key);
        }
        match name {
            "notes" => self
                .notes(node, props)
                .map(|notes| Part::Notes(Box::new(notes))),
            "judge-line" => self.sprite_with(node, props).map(Part::JudgeLine),
            "now-judge" => self
                .now_judge(node, props)
                .map(|now| Part::NowJudge(Box::new(now))),
            "gauge" => self.gauge(node, props).map(Part::Gauge),
            "bga" => {
                self.check_children(node, &[]);
                self.motion(node, props).map(Part::Bga)
            }
            "hidden-cover" => self.hidden_cover(node, props).map(Part::HiddenCover),
            "timing-chart" => self.timing_chart(node, props).map(Part::TimingChart),
            "gauge-chart" => {
                self.check_children(node, &[]);
                let delay_ms = self.delay_ms(props);
                let line_width = self.line_width(props);
                let background = props
                    .take("background")
                    .and_then(|prop| self.flag(prop))
                    .unwrap_or(true);
                let motion = self.motion(node, props)?;
                Some(Part::GaugeChart(GaugeChartPart {
                    motion,
                    delay_ms,
                    line_width,
                    background,
                }))
            }
            "note-chart" => self.note_chart(node, props).map(Part::NoteChart),
            "bpm-chart" => {
                self.check_children(node, &[]);
                let delay_ms = self.delay_ms(props);
                let line_width = self.line_width(props);
                let colors = self.colors::<BPM_CHART_COLOR_COUNT>(node, props.take("colors"));
                let motion = self.motion(node, props)?;
                Some(Part::BpmChart(BpmChartPart {
                    motion,
                    delay_ms,
                    line_width,
                    colors: colors?,
                }))
            }
            "bar-list" => self
                .bar_list(node, props)
                .map(|bars| Part::BarList(Box::new(bars))),
            _ => None,
        }
    }

    /// `sprite`처럼 읽는다. 속성 검사(`Props::finish`)는 부르는 쪽이 한다.
    pub(super) fn sprite_with(&mut self, node: &Node, props: &mut Props<'_>) -> Option<SpritePart> {
        self.check_children(node, &["src"]);
        let motion = self.motion(node, props);
        let source = self.single_source(node);
        Some(SpritePart {
            motion: motion?,
            source: source?,
        })
    }

    /// 부모 부품 안의 하위 부품. `show-when`이 상수 거짓이면 `None`이다.
    fn sub_sprite(&mut self, node: &Node) -> Option<SpritePart> {
        let mut props = Props::new(node);
        let sprite = self.sprite_with(node, &mut props);
        props.finish(&mut self.errors);
        sprite
    }

    /// 첫 인자(종류 이름)의 `kinds` 안 위치.
    fn kind_arg(&mut self, node: &Node, kinds: &[&str]) -> Option<usize> {
        let Some(name) = arg_str(node, 0) else {
            self.error(node.loc, format!("{} needs a kind name", node.name));
            return None;
        };
        let found = kinds.iter().position(|kind| *kind == name);
        if found.is_none() {
            let message = format!(
                "unknown {} kind '{name}' (expected one of: {})",
                node.name,
                kinds.join(", ")
            );
            self.error(node.loc, message);
        }
        found
    }

    fn fill<T>(&mut self, node: &Node, slot: &mut Option<T>, value: Option<T>) {
        if slot.is_some() {
            self.error(node.loc, format!("duplicate {}", node.name));
            return;
        }
        *slot = value;
    }

    fn notes(&mut self, node: &Node, props: &mut Props<'_>) -> Option<NotesPart> {
        let offsets = self.offset_list(props.take("offset"));
        let mut notes = NotesPart {
            lanes: [None; LANE_COUNT],
            offsets,
            bar_line: None,
            bpm_line: None,
            stop_line: None,
        };
        for child in &node.children {
            match child.name.as_str() {
                "lane" => {
                    let Some(index) = self.kind_arg(child, &LANES) else {
                        continue;
                    };
                    let lane = self.lane(child);
                    self.fill(child, &mut notes.lanes[index], lane);
                }
                "bar-line" | "bpm-line" | "stop-line" => {
                    let line = self.sub_sprite(child);
                    let slot = match child.name.as_str() {
                        "bar-line" => &mut notes.bar_line,
                        "bpm-line" => &mut notes.bpm_line,
                        _ => &mut notes.stop_line,
                    };
                    self.fill(child, slot, line);
                }
                other => {
                    let message = format!("unknown child '{other}' in notes");
                    self.error(child.loc, message);
                }
            }
        }
        if notes.lanes.iter().all(Option::is_none) {
            self.error(node.loc, "notes needs lane children");
            return None;
        }
        Some(notes)
    }

    fn lane(&mut self, node: &Node) -> Option<Lane> {
        let mut props = Props::new(node);
        let mut geometry = [0.0f32; 4];
        let mut complete = true;
        for (name, slot) in ["x", "w", "judge-y", "note-h"].iter().zip(&mut geometry) {
            match props.take(name).and_then(|prop| self.num(prop)) {
                Some(value) => *slot = value,
                None => {
                    if !node.props.iter().any(|prop| prop.name == *name) {
                        self.error(node.loc, format!("lane needs {name}"));
                    }
                    complete = false;
                }
            }
        }
        let length = props.take("length").and_then(|prop| self.num(prop));
        props.finish(&mut self.errors);
        let [x, w, judge_y, note_h] = geometry;
        let mut lane = Lane {
            x,
            w,
            judge_y,
            note_h,
            length,
            note: None,
            ln_start: None,
            ln_end: None,
            ln_body: None,
            ln_body_active: None,
            mine: None,
        };
        for child in &node.children {
            let Some(index) = LANE_SPRITES.iter().position(|name| *name == child.name) else {
                let message = format!("unknown child '{}' in lane", child.name);
                self.error(child.loc, message);
                continue;
            };
            let child_props = Props::new(child);
            child_props.finish(&mut self.errors);
            let source = self.single_source(child);
            let slot = match index {
                0 => &mut lane.note,
                1 => &mut lane.ln_start,
                2 => &mut lane.ln_end,
                3 => &mut lane.ln_body,
                4 => &mut lane.ln_body_active,
                _ => &mut lane.mine,
            };
            self.fill(child, slot, source);
        }
        complete.then_some(lane)
    }

    fn now_judge(&mut self, node: &Node, props: &mut Props<'_>) -> Option<NowJudgePart> {
        let shift_by_combo = props
            .take("shift-by-combo")
            .and_then(|prop| self.flag(prop))
            .unwrap_or(false);
        let offsets = self.offset_list(props.take("offset"));
        let mut now = NowJudgePart {
            judges: [None; JUDGMENT_COUNT],
            combos: [None; JUDGMENT_COUNT],
            shift_by_combo,
            offsets,
        };
        let judgments = EnumKind::Judgment.variants();
        for child in &node.children {
            match child.name.as_str() {
                "judge" => {
                    let Some(index) = self.kind_arg(child, judgments) else {
                        continue;
                    };
                    let sprite = self.sub_sprite(child);
                    self.fill(child, &mut now.judges[index], sprite);
                }
                "combo" => {
                    let Some(index) = self.kind_arg(child, judgments) else {
                        continue;
                    };
                    let mut child_props = Props::new(child);
                    self.check_children(child, &["src"]);
                    let digits = self.digits(child, &mut child_props);
                    let motion = self.motion(child, &mut child_props);
                    child_props.finish(&mut self.errors);
                    let combo = motion
                        .zip(digits)
                        .map(|(motion, digits)| ComboPart { motion, digits });
                    self.fill(child, &mut now.combos[index], combo);
                }
                other => {
                    let message = format!("unknown child '{other}' in now-judge");
                    self.error(child.loc, message);
                }
            }
        }
        if now.judges.iter().all(Option::is_none) {
            self.error(node.loc, "now-judge needs judge children");
            return None;
        }
        Some(now)
    }

    fn gauge(&mut self, node: &Node, props: &mut Props<'_>) -> Option<GaugePart> {
        let cells = props
            .take("cells")
            .map_or(Some(DEFAULT_GAUGE_CELLS), |prop| {
                self.int_in::<u16>(prop, 1, 1000)
            });
        let mut step = [0.0f32; 2];
        for (name, slot) in ["step-x", "step-y"].iter().zip(&mut step) {
            if let Some(value) = props.take(name).and_then(|prop| self.num(prop)) {
                *slot = value;
            }
        }
        let ex = props
            .take("ex")
            .and_then(|prop| self.flag(prop))
            .unwrap_or(false);
        let animation = match props.take("animation").map(|prop| (prop, self.text(prop))) {
            None | Some((_, Some("random"))) => GaugeAnimation::Random,
            Some((_, Some("increase"))) => GaugeAnimation::Increase,
            Some((_, Some("decrease"))) => GaugeAnimation::Decrease,
            Some((_, Some("flicker"))) => GaugeAnimation::Flicker,
            Some((prop, _)) => {
                self.error(
                    prop.loc,
                    "animation must be random, increase, decrease or flicker",
                );
                GaugeAnimation::Random
            }
        };
        let anim_range = props
            .take("anim-range")
            .map_or(Some(DEFAULT_GAUGE_ANIM_RANGE), |prop| {
                self.int_in::<u16>(prop, 0, 1000)
            });
        let anim_cycle_ms = props
            .take("anim-cycle-ms")
            .map_or(Some(DEFAULT_GAUGE_ANIM_CYCLE_MS), |prop| {
                self.int_in::<i32>(prop, 0, i64::from(i32::MAX))
            });
        let sprite = self.sprite_with(node, props)?;
        Some(GaugePart {
            motion: sprite.motion,
            source: sprite.source,
            cells: cells?,
            step,
            ex,
            animation,
            anim_range: anim_range?,
            anim_cycle_ms: anim_cycle_ms?,
        })
    }

    fn hidden_cover(&mut self, node: &Node, props: &mut Props<'_>) -> Option<HiddenCoverPart> {
        let disappear_line_y = props
            .take("disappear-line-y")
            .and_then(|prop| self.num(prop));
        let mut flags = [false; 2];
        for (name, slot) in ["line-follows-lift", "follows-hidden-cover"]
            .iter()
            .zip(&mut flags)
        {
            if let Some(flag) = props.take(name).and_then(|prop| self.flag(prop)) {
                *slot = flag;
            }
        }
        let sprite = self.sprite_with(node, props)?;
        Some(HiddenCoverPart {
            motion: sprite.motion,
            source: sprite.source,
            disappear_line_y,
            line_follows_lift: flags[0],
            follows_hidden_cover: flags[1],
        })
    }

    fn timing_chart(&mut self, node: &Node, props: &mut Props<'_>) -> Option<TimingChartPart> {
        self.check_children(node, &[]);
        let judge_width_ms = match props.take("judge-width-ms") {
            Some(prop) => self.int_in::<i32>(prop, 1, 10_000),
            None => {
                self.error(node.loc, "timing-chart needs judge-width-ms");
                None
            }
        };
        let line_width = self.line_width(props);
        let colors = self.colors::<TIMING_COLOR_COUNT>(node, props.take("colors"));
        let decay = props
            .take("decay")
            .and_then(|prop| self.flag(prop))
            .unwrap_or(false);
        let motion = self.motion(node, props)?;
        Some(TimingChartPart {
            motion,
            judge_width_ms: judge_width_ms?,
            line_width,
            colors: colors?,
            decay,
        })
    }

    fn note_chart(&mut self, node: &Node, props: &mut Props<'_>) -> Option<NoteChartPart> {
        self.check_children(node, &[]);
        let kind = match props.take("kind").map(|prop| (prop, self.text(prop))) {
            None | Some((_, Some("notes"))) => NoteChartKind::Notes,
            Some((_, Some("judge"))) => NoteChartKind::Judge,
            Some((_, Some("early-late"))) => NoteChartKind::EarlyLate,
            Some((prop, _)) => {
                self.error(prop.loc, "kind must be notes, judge or early-late");
                NoteChartKind::Notes
            }
        };
        let delay_ms = self.delay_ms(props);
        let mut flags = [true, false, false, false];
        for (name, slot) in ["background", "order-reverse", "no-gap", "no-gap-x"]
            .iter()
            .zip(&mut flags)
        {
            if let Some(flag) = props.take(name).and_then(|prop| self.flag(prop)) {
                *slot = flag;
            }
        }
        let motion = self.motion(node, props)?;
        let [background, order_reverse, no_gap, no_gap_x] = flags;
        Some(NoteChartPart {
            motion,
            kind,
            delay_ms,
            background,
            order_reverse,
            no_gap,
            no_gap_x,
        })
    }

    fn delay_ms(&mut self, props: &mut Props<'_>) -> i32 {
        props
            .take("delay-ms")
            .and_then(|prop| self.int_in::<i32>(prop, 0, i64::from(i32::MAX)))
            .unwrap_or(0)
    }

    fn line_width(&mut self, props: &mut Props<'_>) -> f32 {
        let Some(prop) = props.take("line-width") else {
            return 1.0;
        };
        match self.num(prop) {
            Some(width) if (1.0..=MAX_CHART_LINE_WIDTH).contains(&width) => width,
            Some(_) => {
                self.error(prop.loc, "line-width must be within 1..=4");
                1.0
            }
            None => 1.0,
        }
    }

    /// `"#rrggbb #rrggbbaa …"`(쉼표도 된다). 정확히 `N`개여야 한다.
    fn colors<const N: usize>(
        &mut self,
        node: &Node,
        prop: Option<&Prop>,
    ) -> Option<[[f32; 4]; N]> {
        let Some(prop) = prop else {
            self.error(node.loc, format!("{} needs colors", node.name));
            return None;
        };
        let text = self.text(prop)?;
        let mut colors = [[0.0; 4]; N];
        let mut count = 0;
        for word in text
            .split(|c: char| c.is_whitespace() || c == ',')
            .filter(|word| !word.is_empty())
        {
            let Some(color) = parse_color(word) else {
                self.error(prop.loc, format!("'{word}' is not a #rrggbb color"));
                return None;
            };
            if let Some(slot) = colors.get_mut(count) {
                *slot = color;
            }
            count += 1;
        }
        if count != N {
            self.error(prop.loc, format!("colors needs exactly {N} colors"));
            return None;
        }
        Some(colors)
    }

    fn bar_list(&mut self, node: &Node, props: &mut Props<'_>) -> Option<BarListPart> {
        let center = match props.take("center") {
            Some(prop) => self.int_in::<u16>(prop, 0, BAR_SLOT_COUNT as i64 - 1),
            None => {
                self.error(node.loc, "bar-list needs center");
                None
            }
        };
        let scroll = props.take("scroll");
        let duration_ms = props
            .take("scroll-duration-ms")
            .and_then(|prop| self.num(prop));
        let bounce = props.take("scroll-bounce").and_then(|prop| self.num(prop));
        let scroll = match scroll.map(|prop| (prop, self.text(prop))) {
            None | Some((_, Some("classic"))) => {
                if duration_ms.is_some() || bounce.is_some() {
                    self.error(
                        node.loc,
                        "scroll-duration-ms and scroll-bounce need scroll=\"spring\"",
                    );
                }
                BarScroll::Classic
            }
            Some((_, Some("spring"))) => {
                let duration_ms = duration_ms.unwrap_or(BarScroll::DEFAULT_SPRING_DURATION_MS);
                let bounce = bounce.unwrap_or(BarScroll::DEFAULT_SPRING_BOUNCE);
                if duration_ms <= 0.0 || !(0.0..1.0).contains(&bounce) {
                    self.error(
                        node.loc,
                        "scroll-duration-ms must be positive and scroll-bounce within 0..1 (exclusive)",
                    );
                }
                BarScroll::Spring(Spring::new(duration_ms / 1000.0, bounce))
            }
            Some((prop, _)) => {
                self.error(prop.loc, "scroll must be classic or spring");
                BarScroll::Classic
            }
        };
        let mut bars = BarListPart {
            center: center.unwrap_or(0),
            scroll,
            bodies: [None; BAR_BODY_KINDS.len()],
            slots: [BarSlot::default(); BAR_SLOT_COUNT],
            titles: [None; BAR_TITLE_KINDS.len()],
            levels: [None; BAR_LEVEL_KIND_COUNT],
            lamps: [None; BAR_LAMP_KIND_COUNT],
            player_lamps: [None; BAR_LAMP_KIND_COUNT],
            labels: [None; BAR_LABEL_KINDS.len()],
            graph: None,
        };
        for child in &node.children {
            match child.name.as_str() {
                "body" => {
                    let Some(index) = self.kind_arg(child, &BAR_BODY_KINDS) else {
                        continue;
                    };
                    let child_props = Props::new(child);
                    child_props.finish(&mut self.errors);
                    self.check_children(child, &["src"]);
                    let source = self.single_source(child);
                    self.fill(child, &mut bars.bodies[index], source);
                }
                "slot" => self.bar_slot(child, &mut bars.slots),
                "title" => {
                    let Some(index) = self.kind_arg(child, &BAR_TITLE_KINDS) else {
                        continue;
                    };
                    let title = self.bar_title(child);
                    self.fill(child, &mut bars.titles[index], title);
                }
                "level" => {
                    let Some(index) = self.kind_arg(child, EnumKind::Difficulty.variants()) else {
                        continue;
                    };
                    let mut child_props = Props::new(child);
                    self.check_children(child, &["src"]);
                    let digits = self.digits(child, &mut child_props);
                    let motion = self.motion(child, &mut child_props);
                    child_props.finish(&mut self.errors);
                    let level = motion
                        .zip(digits)
                        .map(|(motion, digits)| BarLevelPart { motion, digits });
                    self.fill(child, &mut bars.levels[index], level);
                }
                "lamp" | "player-lamp" | "label" => {
                    let kinds = if child.name == "label" {
                        &BAR_LABEL_KINDS[..]
                    } else {
                        EnumKind::BarLamp.variants()
                    };
                    let Some(index) = self.kind_arg(child, kinds) else {
                        continue;
                    };
                    let sprite = self.sub_sprite(child);
                    let list = match child.name.as_str() {
                        "lamp" => &mut bars.lamps[..],
                        "player-lamp" => &mut bars.player_lamps[..],
                        _ => &mut bars.labels[..],
                    };
                    self.fill(child, &mut list[index], sprite);
                }
                "graph" => {
                    let graph = self.bar_graph(child);
                    self.fill(child, &mut bars.graph, graph);
                }
                other => {
                    let message = format!("unknown child '{other}' in bar-list");
                    self.error(child.loc, message);
                }
            }
        }
        if bars.bodies.iter().all(Option::is_none) {
            self.error(node.loc, "bar-list needs body children");
        }
        let center_slot = &bars.slots[usize::from(bars.center)];
        if center_slot.on.is_none() && center_slot.off.is_none() {
            self.error(node.loc, "bar-list needs a slot for its center");
        }
        center?;
        Some(bars)
    }

    fn bar_slot(&mut self, node: &Node, slots: &mut [BarSlot; BAR_SLOT_COUNT]) {
        let props = Props::new(node);
        props.finish(&mut self.errors);
        let index = match node.args.first() {
            Some(Value::Int(index)) => usize::try_from(*index)
                .ok()
                .filter(|index| *index < BAR_SLOT_COUNT),
            _ => None,
        };
        let Some(index) = index else {
            self.error(
                node.loc,
                format!("slot needs a number within 0..={}", BAR_SLOT_COUNT - 1),
            );
            return;
        };
        for child in &node.children {
            let mut child_props = Props::new(child);
            match child.name.as_str() {
                "on" | "off" => {
                    self.check_children(child, &[]);
                    let motion = self.motion(child, &mut child_props);
                    let slot = if child.name == "on" {
                        &mut slots[index].on
                    } else {
                        &mut slots[index].off
                    };
                    self.fill(child, slot, motion);
                }
                other => {
                    let message = format!("unknown child '{other}' in slot");
                    self.error(child.loc, message);
                }
            }
            child_props.finish(&mut self.errors);
        }
    }

    fn bar_title(&mut self, node: &Node) -> Option<BarTitlePart> {
        let mut props = Props::new(node);
        self.check_children(node, &[]);
        let font = match props.take("font") {
            Some(prop) => {
                let name = self.text(prop).unwrap_or_default();
                let found = self.fonts.get(name).copied();
                if found.is_none() {
                    let message = format!("unknown font '{name}'");
                    self.error(prop.loc, message);
                }
                found
            }
            None => None,
        };
        let align = self.align(props.take("align"));
        let motion = self.motion(node, &mut props);
        props.finish(&mut self.errors);
        Some(BarTitlePart {
            motion: motion?,
            font,
            align,
        })
    }

    fn bar_graph(&mut self, node: &Node) -> Option<BarGraphPart> {
        let mut props = Props::new(node);
        let kind = match props.take("kind").map(|prop| (prop, self.text(prop))) {
            None | Some((_, Some("lamp"))) => BarGraphKind::Lamp,
            Some((_, Some("rank"))) => BarGraphKind::Rank,
            Some((prop, _)) => {
                self.error(prop.loc, "kind must be lamp or rank");
                BarGraphKind::Lamp
            }
        };
        let sprite = self.sprite_with(node, &mut props);
        props.finish(&mut self.errors);
        let sprite = sprite?;
        let (kind_name, per_frame) = match kind {
            BarGraphKind::Lamp => ("lamp", BAR_LAMP_KIND_COUNT),
            BarGraphKind::Rank => ("rank", BAR_RANK_KIND_COUNT),
        };
        let cell_count = if sprite.source.cells.len > 0 {
            sprite.source.cells.len as usize
        } else {
            usize::from(sprite.source.cols) * usize::from(sprite.source.rows)
        };
        if cell_count % per_frame != 0 {
            self.error(
                node.loc,
                format!("a {kind_name} graph src needs a multiple of {per_frame} cells"),
            );
            return None;
        }
        Some(BarGraphPart {
            motion: sprite.motion,
            source: sprite.source,
            kind,
        })
    }
}
