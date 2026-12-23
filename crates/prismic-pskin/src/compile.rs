//! 펼친 스킨 문서를 컴파일된 스킨으로 바꾼다(docs/skin-format.md 2~10절).

use std::collections::{BTreeMap, HashMap};
use std::path::{Component, Path, PathBuf};

use crate::ease::Ease;
use crate::expr::{self, Op, Scope, Slot};
use crate::model::*;
use crate::names::{self, PropId, TimerId, Ty};
use crate::spring::Spring;
use crate::tree::{Diagnostic, Loc, Node, Prop, SourceFiles, Value};
use crate::tween::Tween;

mod screen;
mod shape;

/// 사용자 설정(`config.toml` `[skin.<화면>]`).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Settings {
    /// 옵션 제목 → 라벨 인덱스(`config.toml` `[skin.<화면>] options`와 같다).
    pub options: BTreeMap<String, usize>,
    /// 파일 선택 제목 → 확장자를 뺀 파일 이름.
    pub files: BTreeMap<String, String>,
}

/// 컴파일 결과와 경고(설정 값이 스킨에 없는 경우 등).
#[derive(Debug, Clone)]
pub struct Compiled {
    pub skin: CompiledSkin,
    pub warnings: Vec<Diagnostic>,
    /// 경고의 `Loc::file`이 가리키는 파일. `load`가 채운다.
    pub files: SourceFiles,
}

/// 스킨 문서를 컴파일한다. `nodes`는 `expand::expand`를 거친 노드다. 경로는 `skin_dir` 기준이고 그 밖으로 나갈 수 없다.
///
/// # Errors
///
/// 모르는 노드·속성, 형 오류, 없는 자원 이름, 스킨 폴더 밖 경로 등. 찾은 오류를 모두 돌려준다.
pub fn compile(
    nodes: &[Node],
    skin_dir: &Path,
    settings: &Settings,
) -> Result<Compiled, Vec<Diagnostic>> {
    let mut compiler = Compiler::new(skin_dir, settings);
    compiler.run(nodes);
    if compiler.errors.is_empty() {
        Ok(Compiled {
            skin: compiler.skin,
            warnings: compiler.warnings,
            files: SourceFiles::default(),
        })
    } else {
        Err(compiler.errors)
    }
}

#[derive(Debug, Clone, Copy)]
struct PoolMark {
    code: usize,
    keys: usize,
    tracks: usize,
    track_keys: usize,
    physics: usize,
    impulses: usize,
    sources: usize,
    cells: usize,
    offset_refs: usize,
    physics_count: u16,
    singletons: usize,
    clip_count: usize,
    rect_count: usize,
}

#[derive(Debug, Clone, Copy)]
struct Atlas {
    image: u16,
    rect: Option<[f32; 4]>,
    cols: u16,
    rows: u16,
}

struct Compiler<'a> {
    skin_dir: &'a Path,
    settings: &'a Settings,
    skin: CompiledSkin,
    errors: Vec<Diagnostic>,
    warnings: Vec<Diagnostic>,
    images: HashMap<String, u16>,
    atlases: HashMap<String, Atlas>,
    fonts: HashMap<String, u16>,
    videos: HashMap<String, u16>,
    custom_timers: HashMap<String, TimerId>,
    chosen_labels: HashMap<String, String>,
    /// `skin.file_options`와 같은 순서의 패턴.
    file_option_patterns: Vec<String>,
    saw_header: bool,
    /// 스킨에 하나뿐인 부품(`notes`, `now-judge`, `bar-list`) 중 이미 나온 것.
    singletons: Vec<&'static str>,
    group_depth: usize,
    clip_depth: usize,
    clip_count: usize,
    rect_count: usize,
}

/// 노드 속성을 읽으며 쓴 속성을 표시한다. `finish`가 쓰지 않은 속성을 오류로 낸다(오타를 조용히 넘기지 않으려는 것).
struct Props<'n> {
    node: &'n Node,
    used: Vec<bool>,
}

impl<'n> Props<'n> {
    fn new(node: &'n Node) -> Self {
        Self {
            node,
            used: vec![false; node.props.len()],
        }
    }

    fn take(&mut self, name: &str) -> Option<&'n Prop> {
        let index = self.node.props.iter().rposition(|prop| prop.name == name)?;
        for (i, prop) in self.node.props.iter().enumerate() {
            if prop.name == name {
                self.used[i] = true;
            }
        }
        Some(&self.node.props[index])
    }

    fn finish(self, errors: &mut Vec<Diagnostic>) {
        for (prop, used) in self.node.props.iter().zip(&self.used) {
            if !used {
                errors.push(Diagnostic::new(
                    prop.loc,
                    format!("unknown property '{}' on {}", prop.name, self.node.name),
                ));
            }
        }
    }
}

fn arg_str(node: &Node, index: usize) -> Option<&str> {
    match node.args.get(index) {
        Some(Value::Str(text)) => Some(text),
        _ => None,
    }
}

fn parse_color(text: &str) -> Option<[f32; 4]> {
    let hex = text.strip_prefix('#')?;
    if !hex.is_ascii() || !(hex.len() == 6 || hex.len() == 8) {
        return None;
    }
    let byte = |i: usize| u8::from_str_radix(&hex[i..i + 2], 16).ok();
    let alpha = if hex.len() == 8 { byte(6)? } else { 255 };
    Some([
        f32::from(byte(0)?) / 255.0,
        f32::from(byte(2)?) / 255.0,
        f32::from(byte(4)?) / 255.0,
        f32::from(alpha) / 255.0,
    ])
}

fn pivot_ratio(name: &str) -> Option<[f32; 2]> {
    Some(match name {
        "center" => [0.5, 0.5],
        "top-left" => [0.0, 0.0],
        "top" => [0.5, 0.0],
        "top-right" => [1.0, 0.0],
        "left" => [0.0, 0.5],
        "right" => [1.0, 0.5],
        "bottom-left" => [0.0, 1.0],
        "bottom" => [0.5, 1.0],
        "bottom-right" => [1.0, 1.0],
        _ => return None,
    })
}

fn fit_by_name(name: &str) -> Option<Fit> {
    Some(match name {
        "stretch" => Fit::Stretch,
        "inner" => Fit::Inner,
        "outer" => Fit::Outer,
        "outer-trim" => Fit::OuterTrim,
        "width" => Fit::Width,
        "width-trim" => Fit::WidthTrim,
        "height" => Fit::Height,
        "height-trim" => Fit::HeightTrim,
        "no-expand" => Fit::NoExpand,
        "no-resize" => Fit::NoResize,
        "no-resize-trim" => Fit::NoResizeTrim,
        _ => return None,
    })
}

fn channel_by_name(name: &str) -> Option<Channel> {
    Some(match name {
        "x" => Channel::X,
        "y" => Channel::Y,
        "w" => Channel::W,
        "h" => Channel::H,
        "alpha" => Channel::Alpha,
        "angle" => Channel::Angle,
        "color" => Channel::Color,
        "scale" => Channel::Scale,
        "scale-x" => Channel::ScaleX,
        "scale-y" => Channel::ScaleY,
        "move-x" => Channel::MoveX,
        "move-y" => Channel::MoveY,
        "rotate" => Channel::Rotate,
        "shear-x" => Channel::ShearX,
        "shear-y" => Channel::ShearY,
        _ => return None,
    })
}

/// 부품의 움직임을 정하는 자식 노드.
fn is_motion_child(node: &Node) -> bool {
    matches!(
        node.name.as_str(),
        "key" | "track" | "spring" | "follow" | "tween"
    )
}

fn span(start: usize, end: usize) -> Span {
    Span {
        start: u32::try_from(start).unwrap_or(u32::MAX),
        len: u32::try_from(end - start).unwrap_or(0),
    }
}

/// 식이 원하는 형.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Want {
    Bool,
    Number,
    /// 정수·소수·열거형(`image-index` 값).
    Index,
}

impl Scope for Compiler<'_> {
    fn prop(&self, name: &str) -> Option<(PropId, Ty)> {
        names::prop_by_name(name)
    }

    fn timer(&self, name: &str) -> Option<TimerId> {
        self.timer_by_name(name)
    }

    fn option(&self, title: &str) -> Option<String> {
        self.chosen_labels.get(title).cloned()
    }
}

impl<'a> Compiler<'a> {
    fn new(skin_dir: &'a Path, settings: &'a Settings) -> Self {
        Self {
            skin_dir,
            settings,
            skin: CompiledSkin {
                screen: Screen::Play,
                width: 0,
                height: 0,
                title: String::new(),
                maker: String::new(),
                scene: SceneTimes::default(),
                images: Vec::new(),
                videos: Vec::new(),
                fonts: Vec::new(),
                options: Vec::new(),
                file_options: Vec::new(),
                offsets: Vec::new(),
                custom_timers: Vec::new(),
                parts: Vec::new(),
                code: Vec::new(),
                keys: Vec::new(),
                tracks: Vec::new(),
                track_keys: Vec::new(),
                physics: Vec::new(),
                impulses: Vec::new(),
                sources: Vec::new(),
                cells: Vec::new(),
                offset_refs: Vec::new(),
                physics_count: 0,
            },
            errors: Vec::new(),
            warnings: Vec::new(),
            images: HashMap::new(),
            atlases: HashMap::new(),
            fonts: HashMap::new(),
            videos: HashMap::new(),
            custom_timers: HashMap::new(),
            chosen_labels: HashMap::new(),
            file_option_patterns: Vec::new(),
            saw_header: false,
            singletons: Vec::new(),
            group_depth: 0,
            clip_depth: 0,
            clip_count: 0,
            rect_count: 0,
        }
    }

    fn error(&mut self, loc: Loc, message: impl Into<String>) {
        self.errors.push(Diagnostic::new(loc, message));
    }

    fn timer_by_name(&self, name: &str) -> Option<TimerId> {
        names::game_timer_by_name(name).or_else(|| self.custom_timers.get(name).copied())
    }

    fn run(&mut self, nodes: &[Node]) {
        match nodes.first() {
            Some(first) if first.name == "pskin" => {}
            Some(first) => self.error(first.loc, "the first node must be pskin"),
            None => self.error(Loc::default(), "empty skin document"),
        }
        // 선언을 먼저 읽는다. 식은 옵션과 사용자 타이머를, 이미지는 파일 선택을 이름으로 찾는다.
        for node in nodes {
            match node.name.as_str() {
                "option" => self.option_def(node),
                "file-option" => self.file_option(node),
                _ => {}
            }
        }
        for node in nodes {
            match node.name.as_str() {
                "pskin" => self.header(node),
                "meta" => self.meta(node),
                "image" => self.image(node),
                "atlas" | "option" | "file-option" => {}
                "font" => self.font(node),
                "video" => self.video(node),
                "offset" => self.offset_def(node),
                "scene" => self.scene(node),
                "timer" => self.declare_timer(node),
                "draw" => {}
                other => self.error(node.loc, format!("unknown node '{other}'")),
            }
        }
        // 아틀라스는 이미지 이름을 찾으므로 이미지 다음에 읽는다.
        for node in nodes.iter().filter(|node| node.name == "atlas") {
            self.atlas(node);
        }
        for node in nodes.iter().filter(|node| node.name == "timer") {
            self.timer_trigger(node);
        }
        for node in nodes.iter().filter(|node| node.name == "draw") {
            let props = Props::new(node);
            props.finish(&mut self.errors);
            for child in &node.children {
                self.part(child);
            }
        }
    }

    fn num(&mut self, prop: &Prop) -> Option<f32> {
        match prop.value.as_f64() {
            Some(number) if number.is_finite() => Some(number as f32),
            _ => {
                self.error(prop.loc, format!("'{}' must be a number", prop.name));
                None
            }
        }
    }

    fn int(&mut self, prop: &Prop) -> Option<i64> {
        match prop.value {
            Value::Int(number) => Some(number),
            _ => {
                self.error(prop.loc, format!("'{}' must be an integer", prop.name));
                None
            }
        }
    }

    fn int_in<T: TryFrom<i64>>(&mut self, prop: &Prop, min: i64, max: i64) -> Option<T> {
        let number = self.int(prop)?;
        if !(min..=max).contains(&number) {
            self.error(
                prop.loc,
                format!("'{}' must be within {min}..={max}", prop.name),
            );
            return None;
        }
        T::try_from(number).ok()
    }

    fn text<'p>(&mut self, prop: &'p Prop) -> Option<&'p str> {
        match &prop.value {
            Value::Str(text) => Some(text),
            _ => {
                self.error(prop.loc, format!("'{}' must be a string", prop.name));
                None
            }
        }
    }

    fn flag(&mut self, prop: &Prop) -> Option<bool> {
        match prop.value {
            Value::Bool(flag) => Some(flag),
            _ => {
                self.error(prop.loc, format!("'{}' must be #true or #false", prop.name));
                None
            }
        }
    }

    fn header(&mut self, node: &Node) {
        if self.saw_header {
            self.error(node.loc, "only one pskin node is allowed");
            return;
        }
        self.saw_header = true;
        let mut props = Props::new(node);
        match props.take("version").map(|prop| (prop, prop.value.clone())) {
            Some((_, Value::Int(1))) => {}
            Some((prop, _)) => self.error(prop.loc, "only version=1 is supported"),
            None => self.error(node.loc, "pskin needs version"),
        }
        match props.take("screen") {
            Some(prop) => match self.text(prop) {
                Some("play") => self.skin.screen = Screen::Play,
                Some("select") => self.skin.screen = Screen::Select,
                Some("decide") => self.skin.screen = Screen::Decide,
                Some("result") => self.skin.screen = Screen::Result,
                Some(other) => {
                    let message = format!("unknown screen '{other}'");
                    self.error(prop.loc, message);
                }
                None => {}
            },
            None => self.error(node.loc, "pskin needs screen"),
        }
        for (name, slot) in [("width", 0), ("height", 1)] {
            match props.take(name) {
                Some(prop) => {
                    if let Some(size) = self.int_in::<u32>(prop, 1, 16384) {
                        if slot == 0 {
                            self.skin.width = size;
                        } else {
                            self.skin.height = size;
                        }
                    }
                }
                None => self.error(node.loc, format!("pskin needs {name}")),
            }
        }
        props.finish(&mut self.errors);
    }

    fn meta(&mut self, node: &Node) {
        let mut props = Props::new(node);
        if let Some(prop) = props.take("title") {
            self.skin.title = self.text(prop).unwrap_or_default().to_owned();
        }
        if let Some(prop) = props.take("maker") {
            self.skin.maker = self.text(prop).unwrap_or_default().to_owned();
        }
        props.finish(&mut self.errors);
    }

    /// 스킨 폴더 안의 경로로 바꾼다. 절대 경로, `..`, 스킨 폴더 밖을 가리키는 심볼릭 링크는 거절한다.
    fn resolve_path(&mut self, loc: Loc, relative: &str) -> Option<PathBuf> {
        let path = Path::new(relative);
        let safe = path
            .components()
            .all(|component| matches!(component, Component::Normal(_) | Component::CurDir));
        if !safe || relative.is_empty() {
            self.error(
                loc,
                format!("path '{relative}' must stay inside the skin folder"),
            );
            return None;
        }
        let joined = self.skin_dir.join(path);
        if let (Ok(real), Ok(root)) = (joined.canonicalize(), self.skin_dir.canonicalize())
            && !real.starts_with(&root)
        {
            self.error(loc, format!("path '{relative}' leaves the skin folder"));
            return None;
        }
        Some(joined)
    }

    fn register(map: &mut HashMap<String, u16>, name: &str, index: usize) -> bool {
        let Ok(index) = u16::try_from(index) else {
            return false;
        };
        map.insert(name.to_owned(), index).is_none()
    }

    fn image(&mut self, node: &Node) {
        let Some(name) = arg_str(node, 0).map(str::to_owned) else {
            self.error(node.loc, "image needs a name");
            return;
        };
        let mut props = Props::new(node);
        let path = props.take("path");
        let file_option = props.take("file-option");
        let system = props.take("system");
        props.finish(&mut self.errors);
        let def = match (path, file_option, system) {
            (Some(prop), None, None) => {
                let Some(text) = self.text(prop) else { return };
                let Some(path) = self.resolve_path(prop.loc, text) else {
                    return;
                };
                ImageDef::File(path)
            }
            (None, Some(prop), None) => {
                let Some(title) = self.text(prop) else { return };
                let Some(path) = self.file_option_path(prop.loc, title) else {
                    return;
                };
                ImageDef::File(path)
            }
            (None, None, Some(prop)) => match self.text(prop) {
                Some("stagefile") => ImageDef::System(SystemImage::StageFile),
                Some("backbmp") => ImageDef::System(SystemImage::BackBmp),
                Some("banner") => ImageDef::System(SystemImage::Banner),
                _ => {
                    self.error(prop.loc, "system must be stagefile, backbmp or banner");
                    return;
                }
            },
            _ => {
                self.error(
                    node.loc,
                    "image needs exactly one of path, file-option, system",
                );
                return;
            }
        };
        if !Self::register(&mut self.images, &name, self.skin.images.len()) {
            self.error(node.loc, format!("image '{name}' is defined twice"));
            return;
        }
        self.skin.images.push(def);
    }

    fn atlas(&mut self, node: &Node) {
        let Some(name) = arg_str(node, 0).map(str::to_owned) else {
            self.error(node.loc, "atlas needs a name");
            return;
        };
        let mut props = Props::new(node);
        let image = props.take("image").and_then(|prop| self.image_ref(prop));
        let rect = self.rect_props(&mut props, node.loc);
        let cols = props
            .take("cols")
            .map_or(Some(1), |prop| self.int_in(prop, 1, 4096));
        let rows = props
            .take("rows")
            .map_or(Some(1), |prop| self.int_in(prop, 1, 4096));
        props.finish(&mut self.errors);
        let (Some(image), Some(rect), Some(cols), Some(rows)) = (image, rect, cols, rows) else {
            if !node.props.iter().any(|prop| prop.name == "image") {
                self.error(node.loc, "atlas needs image");
            }
            return;
        };
        let atlas = Atlas {
            image,
            rect,
            cols,
            rows,
        };
        if self.atlases.insert(name.clone(), atlas).is_some() {
            self.error(node.loc, format!("atlas '{name}' is defined twice"));
        }
    }

    /// `x y w h`가 모두 있으면 그 사각형, 모두 없으면 `None`(이미지 전체).
    fn rect_props(&mut self, props: &mut Props<'_>, loc: Loc) -> Option<Option<[f32; 4]>> {
        let values: Vec<Option<&Prop>> = ["x", "y", "w", "h"]
            .iter()
            .map(|name| props.take(name))
            .collect();
        if values.iter().all(Option::is_none) {
            return Some(None);
        }
        if values.iter().any(Option::is_none) {
            self.error(loc, "give all of x, y, w, h or none of them");
            return None;
        }
        let mut rect = [0.0; 4];
        for (slot, prop) in rect.iter_mut().zip(values.into_iter().flatten()) {
            *slot = self.num(prop)?;
        }
        Some(Some(rect))
    }

    fn image_ref(&mut self, prop: &Prop) -> Option<u16> {
        let name = self.text(prop)?;
        let found = self.images.get(name).copied();
        if found.is_none() {
            self.error(prop.loc, format!("unknown image '{name}'"));
        }
        found
    }

    fn font(&mut self, node: &Node) {
        let Some(name) = arg_str(node, 0).map(str::to_owned) else {
            self.error(node.loc, "font needs a name");
            return;
        };
        let mut props = Props::new(node);
        let path = props.take("path");
        let system = props.take("system");
        let size = props.take("size").and_then(|prop| self.num(prop));
        props.finish(&mut self.errors);
        let def = match (path, system) {
            (Some(prop), None) => {
                let Some(text) = self.text(prop) else { return };
                let Some(resolved) = self.resolve_path(prop.loc, text) else {
                    return;
                };
                let extension = resolved
                    .extension()
                    .and_then(|ext| ext.to_str())
                    .map(str::to_ascii_lowercase);
                match extension.as_deref() {
                    Some("fnt" | "lr2font") => FontDef::Bitmap(resolved),
                    Some("ttf" | "otf") => match size {
                        Some(size) if size > 0.0 => FontDef::Vector {
                            path: resolved,
                            size,
                        },
                        _ => {
                            self.error(node.loc, "a TTF/OTF font needs size");
                            return;
                        }
                    },
                    _ => {
                        self.error(prop.loc, "font path must be .fnt, .lr2font, .ttf or .otf");
                        return;
                    }
                }
            }
            (None, Some(prop)) => {
                if self.flag(prop) != Some(true) {
                    self.error(prop.loc, "system must be #true");
                    return;
                }
                FontDef::System {
                    size: size.unwrap_or(24.0),
                }
            }
            _ => {
                self.error(node.loc, "font needs exactly one of path, system");
                return;
            }
        };
        if !Self::register(&mut self.fonts, &name, self.skin.fonts.len()) {
            self.error(node.loc, format!("font '{name}' is defined twice"));
            return;
        }
        self.skin.fonts.push(def);
    }

    fn video(&mut self, node: &Node) {
        let Some(name) = arg_str(node, 0).map(str::to_owned) else {
            self.error(node.loc, "video needs a name");
            return;
        };
        let mut props = Props::new(node);
        let path = props.take("path");
        props.finish(&mut self.errors);
        let Some(prop) = path else {
            self.error(node.loc, "video needs path");
            return;
        };
        let Some(text) = self.text(prop) else { return };
        let Some(resolved) = self.resolve_path(prop.loc, text) else {
            return;
        };
        if !Self::register(&mut self.videos, &name, self.skin.videos.len()) {
            self.error(node.loc, format!("video '{name}' is defined twice"));
            return;
        }
        self.skin.videos.push(resolved);
    }

    fn option_def(&mut self, node: &Node) {
        let Some(title) = arg_str(node, 0).map(str::to_owned) else {
            self.error(node.loc, "option needs a title");
            return;
        };
        let mut labels = Vec::new();
        for child in &node.children {
            match (child.name.as_str(), arg_str(child, 0)) {
                ("choice", Some(label)) if child.props.is_empty() => labels.push(label.to_owned()),
                _ => self.error(child.loc, "option children must be choice \"label\""),
            }
        }
        if labels.is_empty() {
            self.error(node.loc, "option needs at least one choice");
            return;
        }
        let mut props = Props::new(node);
        let default = props.take("default");
        props.finish(&mut self.errors);
        let default_index = match default {
            Some(prop) => {
                let label = self.text(prop).unwrap_or_default();
                let found = labels.iter().position(|candidate| candidate == label);
                if found.is_none() {
                    self.error(prop.loc, format!("default '{label}' is not a choice"));
                }
                found.unwrap_or(0)
            }
            None => 0,
        };
        let chosen = match self.settings.options.get(&title) {
            Some(&index) if index < labels.len() => index,
            Some(index) => {
                self.warnings.push(Diagnostic::new(
                    node.loc,
                    format!(
                        "setting {index} for option '{title}' is out of range; using the default"
                    ),
                ));
                default_index
            }
            None => default_index,
        };
        if self.chosen_labels.contains_key(&title) {
            self.error(node.loc, format!("option '{title}' is defined twice"));
            return;
        }
        self.chosen_labels
            .insert(title.clone(), labels[chosen].clone());
        self.skin.options.push(OptionDef {
            title,
            labels,
            chosen,
        });
    }

    fn file_option(&mut self, node: &Node) {
        let Some(title) = arg_str(node, 0).map(str::to_owned) else {
            self.error(node.loc, "file-option needs a title");
            return;
        };
        let mut props = Props::new(node);
        let pattern = props.take("pattern");
        let default = props.take("default");
        props.finish(&mut self.errors);
        let Some(pattern_prop) = pattern else {
            self.error(node.loc, "file-option needs pattern");
            return;
        };
        let Some(pattern) = self.text(pattern_prop).map(str::to_owned) else {
            return;
        };
        let default = default.and_then(|prop| self.text(prop)).map(str::to_owned);
        let candidates = self.pattern_candidates(pattern_prop.loc, &pattern);
        let chosen = self
            .settings
            .files
            .get(&title)
            .filter(|name| candidates.contains(name))
            .or(default.as_ref().filter(|name| candidates.contains(name)))
            .or(candidates.first())
            .cloned();
        self.skin.file_options.push(FileOptionDef {
            title,
            candidates,
            chosen,
        });
        self.file_option_patterns.push(pattern);
    }

    /// `dir/prefix*suffix` 패턴에 맞는 파일 이름(확장자 뺀 것, 정렬).
    fn pattern_candidates(&mut self, loc: Loc, pattern: &str) -> Vec<String> {
        let Some(resolved) = self.resolve_path(loc, pattern) else {
            return Vec::new();
        };
        let (Some(dir), Some(file_pattern)) = (
            resolved.parent(),
            resolved.file_name().and_then(|name| name.to_str()),
        ) else {
            return Vec::new();
        };
        let Some((prefix, suffix)) = file_pattern.split_once('*') else {
            self.error(loc, "pattern needs one '*' in the file name");
            return Vec::new();
        };
        let mut names: Vec<String> = std::fs::read_dir(dir)
            .into_iter()
            .flatten()
            .flatten()
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| {
                name.len() >= prefix.len() + suffix.len()
                    && name.starts_with(prefix)
                    && name.ends_with(suffix)
            })
            .filter_map(|name| {
                Path::new(&name)
                    .file_stem()
                    .and_then(|stem| stem.to_str())
                    .map(str::to_owned)
            })
            .collect();
        names.sort();
        names.dedup();
        names
    }

    fn file_option_path(&mut self, loc: Loc, title: &str) -> Option<PathBuf> {
        let Some(index) = self
            .skin
            .file_options
            .iter()
            .position(|option| option.title == title)
        else {
            self.error(loc, format!("unknown file-option '{title}'"));
            return None;
        };
        let Some(chosen) = self.skin.file_options[index].chosen.clone() else {
            self.error(loc, format!("no file matches file-option '{title}'"));
            return None;
        };
        let pattern = self.file_option_patterns[index].clone();
        let dir = Path::new(&pattern).parent().unwrap_or(Path::new(""));
        let extension = Path::new(&pattern)
            .extension()
            .and_then(|ext| ext.to_str())
            .unwrap_or_default();
        let mut relative = dir.join(&chosen);
        if !extension.is_empty() && !extension.contains('*') {
            relative.set_extension(extension);
        } else {
            // 확장자까지 `*`이면 실제 파일을 찾는다.
            let parent = self.skin_dir.join(dir);
            if let Some(found) = std::fs::read_dir(&parent)
                .into_iter()
                .flatten()
                .flatten()
                .map(|entry| entry.path())
                .find(|path| path.file_stem().and_then(|stem| stem.to_str()) == Some(&chosen))
                && let Some(name) = found.file_name()
            {
                relative = dir.join(name);
            }
        }
        self.resolve_path(loc, &relative.to_string_lossy())
    }

    fn offset_def(&mut self, node: &Node) {
        let Some(title) = arg_str(node, 0).map(str::to_owned) else {
            self.error(node.loc, "offset needs a title");
            return;
        };
        let mut props = Props::new(node);
        let axes_prop = props.take("axes");
        props.finish(&mut self.errors);
        let mut axes = OffsetAxes::default();
        if let Some(prop) = axes_prop {
            for axis in self.text(prop).unwrap_or_default().split_whitespace() {
                match axis {
                    "x" => axes.x = true,
                    "y" => axes.y = true,
                    "w" => axes.w = true,
                    "h" => axes.h = true,
                    "alpha" => axes.alpha = true,
                    "angle" => axes.angle = true,
                    other => {
                        let message = format!("unknown offset axis '{other}'");
                        self.error(prop.loc, message);
                    }
                }
            }
        }
        if self.skin.offsets.iter().any(|offset| offset.title == title) {
            self.error(node.loc, format!("offset '{title}' is defined twice"));
            return;
        }
        self.skin.offsets.push(OffsetDef { title, axes });
    }

    fn scene(&mut self, node: &Node) {
        let mut props = Props::new(node);
        let mut set = |name: &str, compiler: &mut Self, slot: &mut i32| {
            if let Some(prop) = props.take(name)
                && let Some(value) = compiler.int_in::<i32>(prop, 0, 3_600_000)
            {
                *slot = value;
            }
        };
        let mut scene = self.skin.scene;
        set("input-start-ms", self, &mut scene.input_start_ms);
        set("load-start-ms", self, &mut scene.load_start_ms);
        set("load-end-ms", self, &mut scene.load_end_ms);
        set("play-start-ms", self, &mut scene.play_start_ms);
        set("fade-out-ms", self, &mut scene.fade_out_ms);
        set("close-ms", self, &mut scene.close_ms);
        set("finish-margin-ms", self, &mut scene.finish_margin_ms);
        set("scene-ms", self, &mut scene.scene_ms);
        self.skin.scene = scene;
        props.finish(&mut self.errors);
    }

    fn declare_timer(&mut self, node: &Node) {
        let Some(name) = arg_str(node, 0).map(str::to_owned) else {
            self.error(node.loc, "timer needs a name");
            return;
        };
        if !name.starts_with(names::CUSTOM_TIMER_PREFIX) {
            self.error(node.loc, "custom timer names start with 'my.'");
            return;
        }
        let index = usize::from(names::GAME_TIMER_COUNT) + self.custom_timers.len();
        let Ok(index) = u16::try_from(index) else {
            self.error(node.loc, "too many timers");
            return;
        };
        if self
            .custom_timers
            .insert(name.clone(), TimerId(index))
            .is_some()
        {
            self.error(node.loc, format!("timer '{name}' is defined twice"));
        }
    }

    fn timer_trigger(&mut self, node: &Node) {
        let Some(id) = arg_str(node, 0).and_then(|name| self.custom_timers.get(name).copied())
        else {
            return;
        };
        let mut props = Props::new(node);
        let on = props.take("on");
        let on_change = props.take("on-change");
        let on_event = props.take("on-event");
        let when = props.take("when");
        let off_when_false = props.take("off-when-false");
        props.finish(&mut self.errors);
        if let Some(when) = when
            && on_event.is_none()
        {
            self.error(when.loc, "when only goes with on-event");
        }
        let trigger = match (on, on_change, on_event) {
            (Some(prop), None, None) => {
                let off_when_false = off_when_false
                    .and_then(|prop| self.flag(prop))
                    .unwrap_or(false);
                let Some(condition) = self.expr(prop, Want::Bool) else {
                    return;
                };
                CustomTrigger::Rising {
                    condition,
                    off_when_false,
                }
            }
            (None, Some(prop), None) => {
                if let Some(prop) = off_when_false {
                    self.error(prop.loc, "off-when-false does not go with on-change");
                }
                let Some(value) = self.expr(prop, Want::Number) else {
                    return;
                };
                CustomTrigger::Change { value }
            }
            (None, None, Some(prop)) => {
                let Some(trigger) = self.event_trigger(id, prop, when, off_when_false) else {
                    return;
                };
                trigger
            }
            _ => {
                self.error(
                    node.loc,
                    "timer needs exactly one of on, on-change, on-event",
                );
                return;
            }
        };
        self.skin.custom_timers.push(CustomTimer { id, trigger });
        self.skin.custom_timers.sort_by_key(|timer| timer.id);
    }

    fn event_trigger(
        &mut self,
        id: TimerId,
        event: &Prop,
        when: Option<&Prop>,
        off_when_false: Option<&Prop>,
    ) -> Option<CustomTrigger> {
        if let (None, Some(prop)) = (when, off_when_false) {
            self.error(prop.loc, "off-when-false needs when");
        }
        let off_when_false = off_when_false
            .and_then(|prop| self.flag(prop))
            .unwrap_or(false);
        let condition = match when {
            Some(prop) => Some(self.expr(prop, Want::Bool)?),
            None => None,
        };
        let timer = self.timer_prop(Some(event));
        // 렌더러는 사용자 타이머를 선언 순서대로 한 번씩 갱신한다. 뒤에 선언한 타이머의 사건은 볼 수 없다.
        if timer >= id {
            self.error(
                event.loc,
                "on-event needs a game timer or a custom timer declared earlier",
            );
            return None;
        }
        Some(CustomTrigger::Event {
            timer,
            condition,
            off_when_false,
        })
    }

    /// 식을 컴파일해 `code`에 넣는다. 숫자·bool 값도 상수 식으로 받는다.
    fn expr(&mut self, prop: &Prop, want: Want) -> Option<ExprRef> {
        let compiled = match &prop.value {
            Value::Str(source) => match expr::compile(source, &*self) {
                Ok(compiled) => compiled,
                Err(message) => {
                    self.error(prop.loc, format!("{}: {message}", prop.name));
                    return None;
                }
            },
            Value::Int(number) => match i32::try_from(*number) {
                Ok(number) => expr::Compiled {
                    ops: vec![Op::Const(Slot::Int(number))],
                    ty: Ty::Int,
                },
                Err(_) => {
                    self.error(prop.loc, "integer out of range");
                    return None;
                }
            },
            Value::Float(number) => expr::Compiled {
                ops: vec![Op::Const(Slot::Float(*number as f32))],
                ty: Ty::Float,
            },
            Value::Bool(flag) => expr::Compiled {
                ops: vec![Op::Const(Slot::Bool(*flag))],
                ty: Ty::Bool,
            },
        };
        let type_ok = match want {
            Want::Bool => compiled.ty == Ty::Bool,
            Want::Number => matches!(compiled.ty, Ty::Int | Ty::Float),
            Want::Index => matches!(compiled.ty, Ty::Int | Ty::Float | Ty::Enum(_)),
        };
        if !type_ok {
            let expected = match want {
                Want::Bool => "a bool",
                Want::Number => "a number",
                Want::Index => "a number or enum",
            };
            self.error(prop.loc, format!("'{}' must be {expected}", prop.name));
            return None;
        }
        let start = self.skin.code.len();
        self.skin.code.extend(compiled.ops);
        Some(ExprRef(span(start, self.skin.code.len())))
    }

    fn ease_prop(&mut self, prop: Option<&Prop>, fallback: Ease) -> Ease {
        let Some(prop) = prop else {
            return fallback;
        };
        let Some(text) = self.text(prop) else {
            return fallback;
        };
        match Ease::parse(text) {
            Ok(ease) => ease,
            Err(message) => {
                self.error(prop.loc, message);
                fallback
            }
        }
    }

    fn after_end(&mut self, props: &mut Props<'_>) -> AfterEnd {
        let loop_from = props.take("loop-from-ms");
        let mode = props.take("after-end");
        let from_ms = loop_from
            .and_then(|prop| self.int_in::<i32>(prop, 0, i64::from(i32::MAX)))
            .unwrap_or(0);
        match mode.map(|prop| (prop, self.text(prop))) {
            None | Some((_, Some("hold"))) => {
                if let Some(prop) = loop_from {
                    self.error(prop.loc, "loop-from-ms needs after-end=\"loop\"");
                }
                AfterEnd::Hold
            }
            Some((_, Some("hide"))) => AfterEnd::Hide,
            Some((_, Some("loop"))) => AfterEnd::Loop { from_ms },
            Some((prop, _)) => {
                self.error(prop.loc, "after-end must be hold, hide or loop");
                AfterEnd::Hold
            }
        }
    }

    fn timer_prop(&mut self, prop: Option<&Prop>) -> TimerId {
        let Some(prop) = prop else {
            return names::timer::SCENE;
        };
        let Some(name) = self.text(prop) else {
            return names::timer::SCENE;
        };
        match self.timer_by_name(name) {
            Some(id) => id,
            None => {
                self.error(prop.loc, format!("unknown timer '{name}'"));
                names::timer::SCENE
            }
        }
    }

    fn source(&mut self, node: &Node) -> Option<Source> {
        let mut props = Props::new(node);
        let image = props.take("image");
        let atlas = props.take("atlas");
        let video = props.take("video");
        let rect = self.rect_props(&mut props, node.loc);
        let cols = props
            .take("cols")
            .map(|prop| self.int_in::<u16>(prop, 1, 4096));
        let rows = props
            .take("rows")
            .map(|prop| self.int_in::<u16>(prop, 1, 4096));
        let cells = props.take("cells");
        let cycle_ms = props
            .take("cycle-ms")
            .and_then(|prop| self.int_in::<i32>(prop, 0, i64::from(i32::MAX)))
            .unwrap_or(0);
        let cycle_timer = self.timer_prop(props.take("cycle-timer"));
        props.finish(&mut self.errors);
        let rect = rect?;
        let (media, rect, cols, rows) = match (image, atlas, video) {
            (Some(prop), None, None) => (
                Media::Image(self.image_ref(prop)?),
                rect,
                cols.flatten().unwrap_or(1),
                rows.flatten().unwrap_or(1),
            ),
            (None, Some(prop), None) => {
                let name = self.text(prop)?;
                let Some(atlas) = self.atlases.get(name).copied() else {
                    self.error(prop.loc, format!("unknown atlas '{name}'"));
                    return None;
                };
                if rect.is_some() || cols.is_some() || rows.is_some() {
                    self.error(node.loc, "an atlas source takes no x, y, w, h, cols, rows");
                }
                (
                    Media::Image(atlas.image),
                    atlas.rect,
                    atlas.cols,
                    atlas.rows,
                )
            }
            (None, None, Some(prop)) => {
                let name = self.text(prop)?;
                let Some(index) = self.videos.get(name).copied() else {
                    self.error(prop.loc, format!("unknown video '{name}'"));
                    return None;
                };
                (Media::Video(index), rect, 1, 1)
            }
            _ => {
                self.error(node.loc, "src needs exactly one of image, atlas, video");
                return None;
            }
        };
        let total = u32::from(cols) * u32::from(rows);
        let start = self.skin.cells.len();
        if let Some(prop) = cells {
            let list = self.cell_list(prop, total)?;
            self.skin.cells.extend(list);
        }
        Some(Source {
            media,
            rect,
            cols,
            rows,
            cells: span(start, self.skin.cells.len()),
            cycle_ms,
            cycle_timer,
        })
    }

    /// `"3"`, `"0..3"`(끝 포함), `"0 2 4"`.
    fn cell_list(&mut self, prop: &Prop, total: u32) -> Option<Vec<u16>> {
        let text = match &prop.value {
            Value::Int(number) => number.to_string(),
            Value::Str(text) => text.clone(),
            _ => {
                self.error(prop.loc, "cells must be like \"3\", \"0..3\" or \"0 2 4\"");
                return None;
            }
        };
        let mut out = Vec::new();
        let parse = |part: &str| part.trim().parse::<u32>().ok();
        for part in text.split_whitespace() {
            let (first, last) = match part.split_once("..") {
                Some((first, last)) => (parse(first), parse(last)),
                None => (parse(part), parse(part)),
            };
            let (Some(first), Some(last)) = (first, last) else {
                self.error(prop.loc, format!("bad cell '{part}'"));
                return None;
            };
            if first > last || last >= total {
                self.error(prop.loc, format!("cell '{part}' is outside 0..{total}"));
                return None;
            }
            out.extend((first..=last).filter_map(|cell| u16::try_from(cell).ok()));
        }
        if out.is_empty() {
            self.error(prop.loc, "cells is empty");
            return None;
        }
        Some(out)
    }

    /// 7절 공통 속성과 자식(`key`, `track`, `spring`, `follow`, `tween`)을 읽는다. `None`이면 그리지 않는 부품이다
    /// (`show-when`이 상수 거짓이거나 오류).
    fn motion(&mut self, node: &Node, props: &mut Props<'_>) -> Option<Motion> {
        let timer = self.timer_prop(props.take("timer"));
        let default_ease = self.ease_prop(props.take("ease"), Ease::Linear);
        let after_end = self.after_end(props);
        let pivot = match props.take("pivot") {
            Some(prop) => match self.text(prop).and_then(pivot_ratio) {
                Some(pivot) => pivot,
                None => {
                    self.error(prop.loc, "unknown pivot");
                    [0.5, 0.5]
                }
            },
            None => [0.5, 0.5],
        };
        let blend = match props.take("blend").map(|prop| (prop, self.text(prop))) {
            None | Some((_, Some("alpha"))) => Blend::Alpha,
            Some((_, Some("add"))) => Blend::Add,
            Some((prop, _)) => {
                self.error(prop.loc, "blend must be alpha or add");
                Blend::Alpha
            }
        };
        let fit = match props.take("fit") {
            Some(prop) => self.text(prop).and_then(fit_by_name).unwrap_or_else(|| {
                self.error(prop.loc, "unknown fit");
                Fit::Stretch
            }),
            None => Fit::Stretch,
        };
        let mut show_when = None;
        let mut never_drawn = false;
        if let Some(prop) = props.take("show-when")
            && let Some(expr) = self.expr(prop, Want::Bool)
        {
            match self.constant(expr) {
                Some(Slot::Bool(false)) => never_drawn = true,
                Some(_) => self.drop_code(expr),
                None => show_when = Some(expr),
            }
        }
        let offsets = self.offset_list(props.take("offset"));
        let mut transform = Transform::default();
        for (name, slot) in [
            ("scale", &mut transform.scale),
            ("scale-x", &mut transform.scale_x),
            ("scale-y", &mut transform.scale_y),
            ("move-x", &mut transform.move_x),
            ("move-y", &mut transform.move_y),
            ("rotate", &mut transform.rotate_deg),
            ("shear-x", &mut transform.shear_x),
            ("shear-y", &mut transform.shear_y),
        ] {
            if let Some(prop) = props.take(name)
                && let Some(value) = self.num(prop)
            {
                *slot = value;
            }
        }
        let keys = self.keys(node, props, default_ease);
        let (tracks, physics) = self.animations(node);
        // 속성을 모두 읽은 뒤에 버린다. 그래야 버리는 부품의 오타도 보고한다.
        if never_drawn {
            return None;
        }
        Some(Motion {
            timer,
            keys: keys?,
            after_end,
            pivot,
            blend,
            show_when,
            offsets,
            fit,
            transform,
            tracks,
            physics,
        })
    }

    fn constant(&self, expr: ExprRef) -> Option<Slot> {
        match self.skin.expr(expr) {
            [Op::Const(value)] => Some(*value),
            _ => None,
        }
    }

    /// 방금 넣은 식을 지운다(상수 참 조건처럼 쓸모없는 식).
    fn drop_code(&mut self, expr: ExprRef) {
        if expr.0.start as usize + expr.0.len as usize == self.skin.code.len() {
            self.skin.code.truncate(expr.0.start as usize);
        }
    }

    /// 쉼표로 나눈 오프셋 이름. 제목에 공백이 들어갈 수 있어서 공백으로 나누지 않는다.
    fn offset_list(&mut self, prop: Option<&Prop>) -> Span {
        let start = self.skin.offset_refs.len();
        let Some(prop) = prop else {
            return span(start, start);
        };
        let Some(text) = self.text(prop) else {
            return span(start, start);
        };
        for name in text
            .split(',')
            .map(str::trim)
            .filter(|name| !name.is_empty())
        {
            let system = names::SYSTEM_OFFSETS
                .iter()
                .position(|offset| *offset == name);
            let user = self
                .skin
                .offsets
                .iter()
                .position(|offset| offset.title == name)
                .map(|index| index + names::SYSTEM_OFFSETS.len());
            match system.or(user).and_then(|index| u16::try_from(index).ok()) {
                Some(index) => self.skin.offset_refs.push(OffsetId(index)),
                None => {
                    let message = format!("unknown offset '{name}'");
                    self.error(prop.loc, message);
                }
            }
        }
        span(start, self.skin.offset_refs.len())
    }

    /// `key` 자식, 또는 `key`가 없으면 부품의 `x y w h` 속성으로 키프레임을 만든다.
    fn keys(&mut self, node: &Node, props: &mut Props<'_>, default_ease: Ease) -> Option<Span> {
        let static_rect = self.rect_props(props, node.loc)?;
        let static_color = self.color_props(props);
        let static_angle = props.take("angle").and_then(|prop| self.num(prop));
        let key_nodes: Vec<&Node> = node
            .children
            .iter()
            .filter(|child| child.name == "key")
            .collect();
        let start = self.skin.keys.len();
        if key_nodes.is_empty() {
            let Some(rect) = static_rect else {
                self.error(
                    node.loc,
                    format!("{} needs x, y, w, h or key children", node.name),
                );
                return None;
            };
            self.skin.keys.push(Keyframe {
                at_ms: 0,
                rect: normalized(rect),
                color: static_color.unwrap_or([1.0; 4]),
                angle_deg: static_angle.unwrap_or(0.0),
                ease: default_ease,
            });
            return Some(span(start, self.skin.keys.len()));
        }
        if static_rect.is_some() || static_color.is_some() || static_angle.is_some() {
            self.error(
                node.loc,
                "use either x/y/w/h/color/alpha/angle on the part or key children, not both",
            );
            return None;
        }
        let mut previous: Option<(Keyframe, [f32; 4])> = None;
        for key in key_nodes {
            let mut key_props = Props::new(key);
            let at_ms = match key_props.take("at-ms") {
                Some(prop) => self.int_in::<i32>(prop, i64::from(i32::MIN), i64::from(i32::MAX)),
                None => {
                    self.error(key.loc, "key needs at-ms");
                    None
                }
            };
            let mut raw_rect = previous.map(|(_, raw)| raw);
            for (index, name) in ["x", "y", "w", "h"].iter().enumerate() {
                match key_props.take(name) {
                    Some(prop) => {
                        if let Some(value) = self.num(prop) {
                            raw_rect.get_or_insert([0.0; 4])[index] = value;
                        }
                    }
                    None if previous.is_none() => {
                        self.error(key.loc, "the first key needs x, y, w, h");
                    }
                    None => {}
                }
            }
            let color = self.color_props(&mut key_props);
            let angle = key_props.take("angle").and_then(|prop| self.num(prop));
            let ease = self.ease_prop(key_props.take("ease"), default_ease);
            key_props.finish(&mut self.errors);
            if !key.children.is_empty() || !key.args.is_empty() {
                self.error(key.loc, "key takes only properties");
            }
            let (Some(at_ms), Some(raw_rect)) = (at_ms, raw_rect) else {
                return None;
            };
            if let Some((previous_key, _)) = previous
                && at_ms < previous_key.at_ms
            {
                self.error(key.loc, "keys must be in at-ms order");
                return None;
            }
            let keyframe = Keyframe {
                at_ms,
                rect: normalized(raw_rect),
                color: color
                    .or(previous.map(|(key, _)| key.color))
                    .unwrap_or([1.0; 4]),
                angle_deg: angle
                    .or(previous.map(|(key, _)| key.angle_deg))
                    .unwrap_or(0.0),
                ease,
            };
            self.skin.keys.push(keyframe);
            previous = Some((keyframe, raw_rect));
        }
        Some(span(start, self.skin.keys.len()))
    }

    /// `color`와 `alpha`를 곱한 RGBA. 둘 다 없으면 `None`.
    fn color_props(&mut self, props: &mut Props<'_>) -> Option<[f32; 4]> {
        let color = props.take("color");
        let alpha = props.take("alpha");
        if color.is_none() && alpha.is_none() {
            return None;
        }
        let mut rgba = [1.0; 4];
        if let Some(prop) = color {
            match self.text(prop).and_then(parse_color) {
                Some(parsed) => rgba = parsed,
                None => self.error(prop.loc, "color must be \"#rrggbb\" or \"#rrggbbaa\""),
            }
        }
        if let Some(prop) = alpha
            && let Some(value) = self.num(prop)
        {
            rgba[3] *= value.clamp(0.0, 1.0);
        }
        Some(rgba)
    }

    fn animations(&mut self, node: &Node) -> (Span, Span) {
        let track_start = self.skin.tracks.len();
        let physics_start = self.skin.physics.len();
        let mut used = Vec::new();
        for child in &node.children {
            let kind = child.name.as_str();
            if !matches!(kind, "track" | "spring" | "follow" | "tween") {
                continue;
            }
            let Some(channel) = arg_str(child, 0).and_then(channel_by_name) else {
                self.error(
                    child.loc,
                    format!("{kind} needs a property name like \"scale\""),
                );
                continue;
            };
            if used.contains(&channel) {
                self.error(child.loc, "a property can have only one track or physics");
                continue;
            }
            used.push(channel);
            match kind {
                "track" => self.track(child, channel),
                _ => self.physics(child, channel),
            }
        }
        (
            span(track_start, self.skin.tracks.len()),
            span(physics_start, self.skin.physics.len()),
        )
    }

    fn track(&mut self, node: &Node, channel: Channel) {
        let mut props = Props::new(node);
        let timer = props.take("timer");
        let input = props.take("input");
        let default_ease = self.ease_prop(props.take("ease"), Ease::Linear);
        let after_end = self.after_end(&mut props);
        props.finish(&mut self.errors);
        let (axis, at_name) = match (timer, input) {
            (Some(_), Some(_)) => {
                self.error(node.loc, "track takes timer or input, not both");
                return;
            }
            (None, Some(prop)) => {
                let Some(expr) = self.expr(prop, Want::Number) else {
                    return;
                };
                (TrackAxis::Input(expr), "at")
            }
            (timer, None) => (TrackAxis::Timer(self.timer_prop(timer)), "at-ms"),
        };
        let start = self.skin.track_keys.len();
        let mut last_at = f32::NEG_INFINITY;
        for key in &node.children {
            if key.name != "key" {
                self.error(key.loc, "track children must be key");
                continue;
            }
            let mut key_props = Props::new(key);
            let at = key_props.take(at_name).and_then(|prop| self.num(prop));
            let value = key_props.take("value");
            let ease = self.ease_prop(key_props.take("ease"), default_ease);
            key_props.finish(&mut self.errors);
            let (Some(at), Some(value)) = (at, value) else {
                self.error(key.loc, format!("track key needs {at_name} and value"));
                continue;
            };
            if at < last_at {
                self.error(key.loc, format!("track keys must be in {at_name} order"));
                continue;
            }
            last_at = at;
            let value = if channel == Channel::Color {
                match self.text(value).and_then(parse_color) {
                    Some(rgba) => rgba,
                    None => {
                        self.error(value.loc, "a color track value must be \"#rrggbb\"");
                        continue;
                    }
                }
            } else {
                let Some(number) = self.num(value) else {
                    continue;
                };
                [number, 0.0, 0.0, 0.0]
            };
            self.skin.track_keys.push(TrackKey { at, value, ease });
        }
        let keys = span(start, self.skin.track_keys.len());
        if keys.len == 0 {
            self.error(node.loc, "track needs at least one key");
            return;
        }
        self.skin.tracks.push(Track {
            channel,
            axis,
            keys,
            after_end,
        });
    }

    fn physics(&mut self, node: &Node, channel: Channel) {
        if channel == Channel::Color {
            self.error(node.loc, "color cannot use physics");
            return;
        }
        let mut props = Props::new(node);
        let target = props.take("target");
        let initial = props.take("initial").and_then(|prop| self.num(prop));
        let kind = match node.name.as_str() {
            "spring" => Some(self.spring_kind(node, &mut props)),
            "follow" => self.follow_kind(node, &mut props),
            _ => self.tween_kind(node, &mut props),
        };
        let Some(kind) = kind else {
            return;
        };
        props.finish(&mut self.errors);
        let Some(target_prop) = target else {
            self.error(node.loc, format!("{} needs target", node.name));
            return;
        };
        let Some(target) = self.expr(target_prop, Want::Number) else {
            return;
        };
        let slot = self.skin.physics_count;
        let Some(next) = slot.checked_add(1) else {
            self.error(node.loc, "too many physics animations");
            return;
        };
        self.skin.physics_count = next;
        self.skin.physics.push(Physics {
            channel,
            kind,
            target,
            initial,
            slot,
        });
    }

    fn spring_kind(&mut self, node: &Node, props: &mut Props<'_>) -> PhysicsKind {
        let duration_ms = props.take("duration-ms").and_then(|prop| self.num(prop));
        let bounce = props.take("bounce").and_then(|prop| self.num(prop));
        if let Some(bounce) = bounce
            && !(0.0..1.0).contains(&bounce)
        {
            self.error(node.loc, "bounce must be within 0..1 (exclusive)");
        }
        let duration_sec = duration_ms.unwrap_or(500.0) / 1000.0;
        if duration_sec <= 0.0 {
            self.error(node.loc, "duration-ms must be positive");
        }
        let start = self.skin.impulses.len();
        for child in &node.children {
            let mut child_props = Props::new(child);
            let timer = child_props.take("on");
            let velocity = child_props.take("velocity").and_then(|prop| self.num(prop));
            child_props.finish(&mut self.errors);
            let Some(timer_prop) = timer else {
                self.error(child.loc, format!("{} needs on", child.name));
                continue;
            };
            let timer = self.timer_prop(Some(timer_prop));
            match (child.name.as_str(), velocity) {
                ("kick", Some(velocity)) => {
                    self.skin.impulses.push(Impulse::Kick { timer, velocity });
                }
                ("snap", None) => self.skin.impulses.push(Impulse::Snap { timer }),
                ("kick", None) => self.error(child.loc, "kick needs velocity"),
                _ => self.error(child.loc, "spring children must be kick or snap"),
            }
        }
        PhysicsKind::Spring {
            spring: Spring::new(duration_sec, bounce.unwrap_or(0.0)),
            impulses: span(start, self.skin.impulses.len()),
        }
    }

    fn follow_kind(&mut self, node: &Node, props: &mut Props<'_>) -> Option<PhysicsKind> {
        self.reject_children(node);
        let half_life_sec = self.positive_sec(node, props, "half-life-ms")?;
        Some(PhysicsKind::Follow { half_life_sec })
    }

    fn tween_kind(&mut self, node: &Node, props: &mut Props<'_>) -> Option<PhysicsKind> {
        self.reject_children(node);
        let ease = self.ease_prop(props.take("ease"), Ease::Linear);
        let duration_sec = self.positive_sec(node, props, "duration-ms")?;
        Some(PhysicsKind::Tween(Tween { duration_sec, ease }))
    }

    fn reject_children(&mut self, node: &Node) {
        if !node.children.is_empty() {
            self.error(node.loc, format!("{} takes no children", node.name));
        }
    }

    fn positive_sec(&mut self, node: &Node, props: &mut Props<'_>, name: &str) -> Option<f32> {
        let ms = props.take(name).and_then(|prop| self.num(prop));
        if ms.is_none_or(|ms| ms <= 0.0) {
            self.error(node.loc, format!("{} needs a positive {name}", node.name));
            return None;
        }
        ms.map(|ms| ms / 1000.0)
    }

    fn single_source(&mut self, node: &Node) -> Option<Source> {
        let mut sources = node.children.iter().filter(|child| child.name == "src");
        let Some(first) = sources.next() else {
            self.error(node.loc, format!("{} needs a src child", node.name));
            return None;
        };
        if sources.next().is_some() {
            self.error(node.loc, format!("{} takes one src", node.name));
        }
        self.source(first)
    }

    fn check_children(&mut self, node: &Node, allowed: &[&str]) {
        for child in &node.children {
            if !is_motion_child(child) && !allowed.contains(&child.name.as_str()) {
                self.error(
                    child.loc,
                    format!("unknown child '{}' in {}", child.name, node.name),
                );
            }
        }
    }

    fn required_expr(&mut self, node: &Node, props: &mut Props<'_>, want: Want) -> Option<ExprRef> {
        match props.take("value") {
            Some(prop) => self.expr(prop, want),
            None => {
                self.error(node.loc, format!("{} needs value", node.name));
                None
            }
        }
    }

    /// `number`·콤보·바 레벨의 숫자 속성과 `src`.
    fn digits(&mut self, node: &Node, props: &mut Props<'_>) -> Option<Digits> {
        let digits = match props.take("digits") {
            Some(prop) => self.int_in::<u16>(prop, 1, 32),
            None => {
                self.error(node.loc, format!("{} needs digits", node.name));
                None
            }
        };
        let align = self.align(props.take("align"));
        let pad = match props.take("pad").map(|prop| (prop, self.text(prop))) {
            None | Some((_, Some("blank"))) => Pad::Blank,
            Some((_, Some("zero"))) => Pad::Zero,
            Some((_, Some("filler"))) => Pad::Filler,
            Some((prop, _)) => {
                self.error(prop.loc, "pad must be blank, zero or filler");
                Pad::Blank
            }
        };
        let spacing = props
            .take("spacing")
            .and_then(|prop| self.num(prop))
            .unwrap_or(0.0);
        let source = self.single_source(node)?;
        let cell_count = if source.cells.len > 0 {
            source.cells.len
        } else {
            u32::from(source.cols) * u32::from(source.rows)
        };
        let Some(cells_per_frame) = [24u16, 11, 10]
            .into_iter()
            .find(|per| cell_count % u32::from(*per) == 0)
        else {
            self.error(
                node.loc,
                format!("a {} src needs a multiple of 10, 11 or 24 cells", node.name),
            );
            return None;
        };
        Some(Digits {
            source,
            digits: digits?,
            align,
            pad,
            spacing,
            cells_per_frame,
        })
    }

    fn align(&mut self, prop: Option<&Prop>) -> Align {
        match prop.map(|prop| (prop, self.text(prop))) {
            None | Some((_, Some("left"))) => Align::Left,
            Some((_, Some("right"))) => Align::Right,
            Some((_, Some("center"))) => Align::Center,
            Some((prop, _)) => {
                self.error(prop.loc, "align must be left, right or center");
                Align::Left
            }
        }
    }

    fn direction(&mut self, prop: Option<&Prop>, fallback: Direction) -> Direction {
        match prop.map(|prop| (prop, self.text(prop))) {
            None => fallback,
            Some((_, Some("right"))) => Direction::Right,
            Some((_, Some("left"))) => Direction::Left,
            Some((_, Some("up"))) => Direction::Up,
            Some((_, Some("down"))) => Direction::Down,
            Some((prop, _)) => {
                self.error(prop.loc, "direction must be right, left, up or down");
                fallback
            }
        }
    }

    fn part(&mut self, node: &Node) {
        let mark = self.pool_mark();
        let mut props = Props::new(node);
        let part = match node.name.as_str() {
            "sprite" => {
                self.check_children(node, &["src"]);
                let motion = self.motion(node, &mut props);
                let source = self.single_source(node);
                motion
                    .zip(source)
                    .map(|(motion, source)| Part::Sprite { motion, source })
            }
            "number" => {
                self.check_children(node, &["src"]);
                let value = self.required_expr(node, &mut props, Want::Number);
                let digits = self.digits(node, &mut props);
                let motion = self.motion(node, &mut props);
                match (motion, value, digits) {
                    (Some(motion), Some(value), Some(digits)) => Some(Part::Number(NumberPart {
                        motion,
                        value,
                        digits,
                    })),
                    _ => None,
                }
            }
            "text" => {
                self.check_children(node, &[]);
                let value = props.take("value");
                let literal = props.take("literal");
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
                let text_value = match (value, literal) {
                    (Some(prop), None) => {
                        let name = self.text(prop).unwrap_or_default();
                        match names::prop_by_name(name) {
                            Some((id, Ty::Str)) => Some(TextValue::Prop(id)),
                            _ => {
                                let message = format!("'{name}' is not a text value");
                                self.error(prop.loc, message);
                                None
                            }
                        }
                    }
                    (None, Some(prop)) => self
                        .text(prop)
                        .map(|text| TextValue::Literal(text.to_owned())),
                    _ => {
                        self.error(node.loc, "text needs exactly one of value, literal");
                        None
                    }
                };
                let motion = self.motion(node, &mut props);
                motion.zip(text_value).map(|(motion, value)| {
                    Part::Text(TextPart {
                        motion,
                        font,
                        value,
                        align,
                    })
                })
            }
            "bar" | "slider" => {
                self.check_children(node, &["src"]);
                let value = self.required_expr(node, &mut props, Want::Number);
                let is_bar = node.name == "bar";
                let direction = self.direction(
                    props.take("direction"),
                    if is_bar {
                        Direction::Right
                    } else {
                        Direction::Up
                    },
                );
                let range = if is_bar {
                    0.0
                } else {
                    match props.take("range").and_then(|prop| self.num(prop)) {
                        Some(range) => range,
                        None => {
                            self.error(node.loc, "slider needs range");
                            0.0
                        }
                    }
                };
                let motion = self.motion(node, &mut props);
                let source = self.single_source(node);
                match (motion, source, value) {
                    (Some(motion), Some(source), Some(value)) if is_bar => Some(Part::Bar {
                        motion,
                        source,
                        value,
                        direction,
                    }),
                    (Some(motion), Some(source), Some(value)) => Some(Part::Slider {
                        motion,
                        source,
                        value,
                        direction,
                        range,
                    }),
                    _ => None,
                }
            }
            "image-index" => {
                self.check_children(node, &["src"]);
                let value = self.required_expr(node, &mut props, Want::Index);
                let cells_per_value = props
                    .take("cells-per-value")
                    .map_or(Some(1), |prop| self.int_in::<u16>(prop, 1, 1024));
                let motion = self.motion(node, &mut props);
                let source = self.single_source(node);
                match (motion, source, value, cells_per_value) {
                    (Some(motion), Some(source), Some(value), Some(cells_per_value)) => {
                        Some(Part::ImageIndex {
                            motion,
                            source,
                            value,
                            cells_per_value,
                        })
                    }
                    _ => None,
                }
            }
            "image-set" => {
                self.check_children(node, &["src"]);
                let value = self.required_expr(node, &mut props, Want::Index);
                let motion = self.motion(node, &mut props);
                let mut collected = Vec::new();
                for child in node.children.iter().filter(|child| child.name == "src") {
                    if let Some(source) = self.source(child) {
                        collected.push(source);
                    }
                }
                if collected.is_empty() {
                    self.error(node.loc, "image-set needs src children");
                }
                let start = self.skin.sources.len();
                self.skin.sources.extend(collected);
                let sources = span(start, self.skin.sources.len());
                match (motion, value) {
                    (Some(motion), Some(value)) if sources.len > 0 => Some(Part::ImageSet {
                        motion,
                        sources,
                        value,
                    }),
                    _ => None,
                }
            }
            "rect" => self.rect(node, &mut props).map(Part::Rect),
            "group" => self.group(node, &mut props).map(Part::Group),
            other if screen::is_screen_part(other) => self.screen_part(node, &mut props),
            other => {
                self.error(node.loc, format!("unknown part '{other}'"));
                return;
            }
        };
        props.finish(&mut self.errors);
        match part {
            Some(part) => self.skin.parts.push(part),
            None => self.rollback(mark),
        }
    }

    fn pool_mark(&self) -> PoolMark {
        PoolMark {
            code: self.skin.code.len(),
            keys: self.skin.keys.len(),
            tracks: self.skin.tracks.len(),
            track_keys: self.skin.track_keys.len(),
            physics: self.skin.physics.len(),
            impulses: self.skin.impulses.len(),
            sources: self.skin.sources.len(),
            cells: self.skin.cells.len(),
            offset_refs: self.skin.offset_refs.len(),
            physics_count: self.skin.physics_count,
            singletons: self.singletons.len(),
            clip_count: self.clip_count,
            rect_count: self.rect_count,
        }
    }

    /// 그리지 않는 부품이 배열에 남긴 것을 지운다.
    fn rollback(&mut self, mark: PoolMark) {
        self.skin.code.truncate(mark.code);
        self.skin.keys.truncate(mark.keys);
        self.skin.tracks.truncate(mark.tracks);
        self.skin.track_keys.truncate(mark.track_keys);
        self.skin.physics.truncate(mark.physics);
        self.skin.impulses.truncate(mark.impulses);
        self.skin.sources.truncate(mark.sources);
        self.skin.cells.truncate(mark.cells);
        self.skin.offset_refs.truncate(mark.offset_refs);
        self.skin.physics_count = mark.physics_count;
        self.singletons.truncate(mark.singletons);
        self.clip_count = mark.clip_count;
        self.rect_count = mark.rect_count;
    }
}

/// 음수 폭·높이를 반대쪽 모서리 기준으로 바꾼다(beatoraja `LR2SkinCSVLoader` DST_IMAGE와 같다).
fn normalized([mut x, mut y, mut w, mut h]: [f32; 4]) -> [f32; 4] {
    if w < 0.0 {
        x += w;
        w = -w;
    }
    if h < 0.0 {
        y += h;
        h = -h;
    }
    [x, y, w, h]
}
