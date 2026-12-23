#![forbid(unsafe_code)]

mod i18n;
mod skins;
mod ui_font;

use std::collections::BTreeMap;
use std::fmt;
use std::path::{Path, PathBuf};

use iced::keyboard::{self, key::Physical};
use iced::widget::Text as TextWidget;
use iced::widget::{
    button, checkbox, column, container, pick_list, row, rule, scrollable, space, text, text_input,
};
use iced::{Element, Font, Length, Size, Subscription, Task};
use prismic_config::{
    BarScrollStyle, Config, GREEN_NUMBER_RANGE, KeysConfig, Language, MAX_FPS_CHOICES,
    OFFSET_MS_RANGE, OffsetValue, PresentModeSetting, QUANTUM_FRAME_CHOICES, Resolution,
    STANDARD_RESOLUTIONS, ScreenSkin, SkinPipeline, SkinResolutionChoice, WHITE_NUMBER_RANGE,
};

use i18n::{Text, tr};
use skins::{Screen, SkinEntry};

const WINDOW_TITLE: &str = "prismic launcher";
const WINDOW_SIZE: Size = Size::new(640.0, 560.0);
const GAME_EXE_STEM: &str = "prismic";
const MIXER_SAMPLE_RATE_HZ: f64 = 48_000.0;
const SPACING: f32 = 8.0;
const PADDING: f32 = 16.0;
const LABEL_WIDTH: f32 = 160.0;
/// `[select] bar_scroll`에 고를 수 있는 값. `None`은 스킨이 정한 대로다.
const BAR_SCROLL_CHOICES: [Option<BarScrollStyle>; 3] = [
    None,
    Some(BarScrollStyle::Classic),
    Some(BarScrollStyle::Spring),
];
const PANEL_SLOT_START: usize = KeysConfig::PANEL_START_SLOT;

fn main() -> iced::Result {
    let _log_guard = prismic_log::init("prismic-launcher");
    prismic_log::log_session_start("prismic-launcher");
    iced::application(Launcher::boot, Launcher::update, Launcher::view)
        .title(WINDOW_TITLE)
        .window_size(WINDOW_SIZE)
        .subscription(Launcher::subscription)
        .default_font(Font::with_name(ui_font::family(Language::Korean)))
        .run()
}

struct Launcher {
    tab: Tab,
    config: Config,
    /// `None`이면 실행 파일 위치를 몰라 저장·실행할 수 없다.
    paths: Option<LauncherPaths>,
    skins: SkinList,
    devices: DeviceList,
    status: Option<String>,
    /// 입력 중인 녹색 숫자 글자. 범위 안 정수일 때만 `config`에 넣는다.
    green_number_text: String,
    sudden_white_text: String,
    lift_white_text: String,
    judge_offset_text: String,
    display_offset_text: String,
    /// 입력 중인 스킨 오프셋 글자. 키는 (화면, 오프셋 제목, 축)이고, 정수일 때만 `config`에 넣는다.
    offset_texts: BTreeMap<(Screen, String, usize), String>,
    /// 키 입력을 기다리는 `KeysConfig::names` 위치.
    capturing_key: Option<usize>,
    /// 선택한 언어의 글리프가 있는 폰트. 위젯마다 지정한다(기본 폰트는 실행 중에 못 바꾼다).
    font: Font,
}

#[derive(Debug, Clone)]
struct LauncherPaths {
    config: PathBuf,
    skins_dir: PathBuf,
    game_exe: PathBuf,
}

enum SkinList {
    Scanning,
    Ready(Vec<SkinEntry>),
}

enum DeviceList {
    Loading,
    Ready(Vec<DeviceChoice>),
    Failed(String),
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Tab {
    Skin,
    Bms,
    Video,
    Audio,
    Play,
    Keys,
    Etc,
}

impl Tab {
    const ALL: [Self; 7] = [
        Self::Skin,
        Self::Bms,
        Self::Video,
        Self::Audio,
        Self::Play,
        Self::Keys,
        Self::Etc,
    ];

    fn label(self, language: Language) -> &'static str {
        tr(
            language,
            match self {
                Self::Skin => Text::TabSkin,
                Self::Bms => Text::TabBms,
                Self::Video => Text::TabVideo,
                Self::Audio => Text::TabAudio,
                Self::Play => Text::TabPlay,
                Self::Keys => Text::TabKeys,
                Self::Etc => Text::TabEtc,
            },
        )
    }
}

#[derive(Debug, Clone)]
enum Message {
    TabSelected(Tab),
    SkinsScanned(Vec<SkinEntry>),
    ThemeSelected(String),
    SkinSelected(Screen, SkinChoice),
    SkinResolutionSelected(Screen, usize),
    SkinOptionSelected {
        screen: Screen,
        title: String,
        label_index: usize,
    },
    SkinFileSelected {
        screen: Screen,
        title: String,
        name: String,
    },
    SkinOffsetEdited {
        screen: Screen,
        title: String,
        axis: usize,
        text: String,
    },
    AddBmsFolders,
    BmsFoldersPicked(Vec<PathBuf>),
    RemoveBmsFolder(usize),
    ResolutionSelected(Resolution),
    FullscreenToggled(bool),
    XwaylandToggled(bool),
    PresentModeSelected(PresentModeSetting),
    MaxFpsSelected(MaxFpsChoice),
    QuantumSelected(QuantumChoice),
    DevicesListed(Result<Vec<DeviceChoice>, String>),
    DeviceSelected(DeviceChoice),
    GreenNumberEdited(String),
    SuddenPlusToggled(bool),
    SuddenWhiteEdited(String),
    LiftWhiteEdited(String),
    LanguageSelected(Language),
    JudgeOffsetEdited(String),
    DisplayOffsetEdited(String),
    AutoplayToggled(bool),
    BgaToggled(bool),
    DiscordToggled(bool),
    SkinPipelineSelected(usize),
    BarScrollSelected(usize),
    KeyCaptureStarted(usize),
    KeyEvent(keyboard::Event),
    KeysReset,
    Save,
    Launch,
}

impl Launcher {
    fn boot() -> (Self, Task<Message>) {
        let (paths, path_error) = match launcher_paths() {
            Ok(paths) => (Some(paths), None),
            Err(error) => (None, Some(error.to_string())),
        };
        let (config, config_error) = match &paths {
            Some(paths) => match prismic_config::load(&paths.config) {
                Ok(config) => (config, None),
                Err(error) => (Config::default(), Some(error.to_string())),
            },
            None => (Config::default(), None),
        };
        // 설정을 읽지 못하면 언어도 기본값이므로 오류 문구는 기본 언어(한국어)로 보인다.
        let language = config.launcher.language;
        let status = path_error
            .map(|error| i18n::path_unknown(language, &error))
            .or_else(|| config_error.map(|error| i18n::config_read_failed(language, &error)));
        let scan_skins = match &paths {
            Some(paths) => {
                let skins_dir = paths.skins_dir.clone();
                Task::perform(
                    async move { skins::scan(&skins_dir) },
                    Message::SkinsScanned,
                )
            }
            None => Task::done(Message::SkinsScanned(Vec::new())),
        };
        let launcher = Self {
            green_number_text: config.play.green_number.to_string(),
            sudden_white_text: config.play.sudden_white.to_string(),
            lift_white_text: config.play.lift_white.to_string(),
            judge_offset_text: config.play.judge_offset_ms.to_string(),
            display_offset_text: config.play.display_offset_ms.to_string(),
            offset_texts: BTreeMap::new(),
            tab: Tab::Skin,
            capturing_key: None,
            config,
            paths,
            skins: SkinList::Scanning,
            devices: DeviceList::Loading,
            font: Font::with_name(ui_font::family(language)),
            status,
        };
        let list_devices = Task::perform(async { list_devices() }, Message::DevicesListed);
        (launcher, Task::batch([scan_skins, list_devices]))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::TabSelected(tab) => self.tab = tab,
            Message::SkinsScanned(skins) => {
                self.skins = SkinList::Ready(skins);
                self.fill_empty_screens();
            }
            Message::ThemeSelected(theme) => self.select_theme(theme),
            Message::SkinSelected(screen, choice) => self.select_skin(screen, choice.index),
            Message::SkinResolutionSelected(screen, index) => {
                screen_skin_mut(&mut self.config, screen).resolution =
                    RESOLUTION_CHOICES.get(index).copied().flatten();
            }
            Message::SkinOptionSelected {
                screen,
                title,
                label_index,
            } => {
                screen_skin_mut(&mut self.config, screen)
                    .options
                    .insert(title, label_index);
            }
            Message::SkinFileSelected {
                screen,
                title,
                name,
            } => {
                screen_skin_mut(&mut self.config, screen)
                    .files
                    .insert(title, name);
            }
            Message::SkinOffsetEdited {
                screen,
                title,
                axis,
                text,
            } => {
                if let Ok(value) = text.trim().parse::<i32>() {
                    let offset = screen_skin_mut(&mut self.config, screen)
                        .offsets
                        .entry(title.clone())
                        .or_default();
                    *offset_axis_mut(offset, axis) = value;
                }
                self.offset_texts.insert((screen, title, axis), text);
            }
            Message::AddBmsFolders => {
                return Task::perform(pick_folders(self.language()), Message::BmsFoldersPicked);
            }
            Message::BmsFoldersPicked(folders) => {
                if !folders.is_empty() {
                    let added = add_new_folders(&mut self.config.bms.folders, folders);
                    self.status = Some(i18n::folders_added(
                        self.language(),
                        added.added,
                        added.skipped,
                    ));
                }
            }
            Message::RemoveBmsFolder(index) => {
                if index < self.config.bms.folders.len() {
                    self.config.bms.folders.remove(index);
                }
            }
            Message::LanguageSelected(language) => {
                self.config.launcher.language = language;
                self.font = Font::with_name(ui_font::family(language));
                self.status = None;
            }
            Message::ResolutionSelected(resolution) => self.config.video.window_size = resolution,
            Message::FullscreenToggled(fullscreen) => self.config.video.fullscreen = fullscreen,
            Message::XwaylandToggled(xwayland) => self.config.video.xwayland = xwayland,
            Message::PresentModeSelected(mode) => self.config.video.present_mode = mode,
            Message::MaxFpsSelected(choice) => self.config.video.max_fps = choice.max_fps,
            Message::QuantumSelected(choice) => {
                self.config.audio.quantum_frames = choice.frames;
            }
            Message::DevicesListed(Ok(devices)) => self.devices = DeviceList::Ready(devices),
            Message::DevicesListed(Err(error)) => self.devices = DeviceList::Failed(error),
            Message::DeviceSelected(choice) => self.config.audio.output_device = choice.node_name,
            Message::GreenNumberEdited(edited) => {
                match edited.trim().parse::<u32>() {
                    Ok(green_number) if GREEN_NUMBER_RANGE.contains(&green_number) => {
                        self.config.play.green_number = green_number;
                        self.status = None;
                    }
                    _ => {
                        self.status = Some(i18n::green_number_range(
                            self.language(),
                            *GREEN_NUMBER_RANGE.start(),
                            *GREEN_NUMBER_RANGE.end(),
                            self.config.play.green_number,
                        ));
                    }
                }
                self.green_number_text = edited;
            }
            Message::SuddenPlusToggled(on) => self.config.play.sudden_plus = on,
            Message::SuddenWhiteEdited(edited) => {
                let lift_white = self.config.play.lift_white;
                self.status = edit_white_number(
                    self.language(),
                    "SUD+",
                    &edited,
                    lift_white,
                    &mut self.config.play.sudden_white,
                );
                self.sudden_white_text = edited;
            }
            Message::LiftWhiteEdited(edited) => {
                let sudden_white = self.config.play.sudden_white;
                self.status = edit_white_number(
                    self.language(),
                    "LIFT",
                    &edited,
                    sudden_white,
                    &mut self.config.play.lift_white,
                );
                self.lift_white_text = edited;
            }
            Message::JudgeOffsetEdited(edited) => {
                self.status = edit_offset_ms(
                    self.language(),
                    i18n::offset_name(self.language(), false),
                    &edited,
                    &mut self.config.play.judge_offset_ms,
                );
                self.judge_offset_text = edited;
            }
            Message::DisplayOffsetEdited(edited) => {
                self.status = edit_offset_ms(
                    self.language(),
                    i18n::offset_name(self.language(), true),
                    &edited,
                    &mut self.config.play.display_offset_ms,
                );
                self.display_offset_text = edited;
            }
            Message::AutoplayToggled(on) => self.config.play.autoplay = on,
            Message::BgaToggled(on) => self.config.play.bga = on,
            Message::DiscordToggled(on) => self.config.discord.rich_presence = on,
            Message::SkinPipelineSelected(index) => {
                if let Some(pipeline) = SkinPipeline::ALL.get(index) {
                    self.config.experimental.skin_pipeline = *pipeline;
                }
            }
            Message::BarScrollSelected(index) => {
                if let Some(style) = BAR_SCROLL_CHOICES.get(index) {
                    self.config.select.bar_scroll = *style;
                }
            }
            Message::KeyCaptureStarted(slot) => {
                self.capturing_key = Some(slot);
                self.status = None;
            }
            Message::KeyEvent(event) => self.capture_key(&event),
            Message::KeysReset => {
                self.config.keys = KeysConfig::default();
                self.capturing_key = None;
            }
            Message::Save => {
                self.status = Some(match self.save() {
                    Ok(path) => i18n::saved(self.language(), &path),
                    Err(error) => error,
                });
            }
            Message::Launch => {
                self.status = Some(match self.save().and_then(|_| self.launch()) {
                    Ok(()) => tr(self.language(), Text::Launched).to_owned(),
                    Err(error) => error,
                });
            }
        }
        Task::none()
    }

    /// 테마를 바꾸면 화면마다 그 테마의 첫 스킨을 고른다. 그 화면의 스킨이 테마에 없으면 그대로 둔다.
    /// 같은 테마를 다시 고르면 빈 화면만 채운다.
    fn select_theme(&mut self, theme: String) {
        let SkinList::Ready(skins) = &self.skins else {
            return;
        };
        if self.config.skin.theme.as_ref() == Some(&theme) {
            // 이미 고른 테마여도 새로 생긴 화면(결정 화면 등)의 빈 칸은 그 테마로 채운다.
            self.fill_empty_screens();
            return;
        }
        // 한 화면 스킨만 든 폴더가 있으므로, 테마에 없는 화면은 다른 폴더에서 고른 스킨을 지키려고 건드리지 않는다.
        let firsts: Vec<(Screen, PathBuf)> = Screen::ALL
            .iter()
            .filter_map(|&screen| Some((screen, first_skin_of(skins, &theme, screen)?)))
            .collect();
        self.config.skin.theme = Some(theme);
        self.offset_texts.clear();
        for (screen, path) in firsts {
            let current = screen_skin_mut(&mut self.config, screen);
            if current.path.as_ref() != Some(&path) {
                *current = ScreenSkin {
                    path: Some(path),
                    ..ScreenSkin::default()
                };
            }
        }
    }

    /// 옛 설정(`play_skin`만 있음)을 옮기면 테마는 채워지지만 다른 화면의 스킨은 비어 있다.
    /// 같은 테마를 다시 고르면 `select_theme`이 아무것도 하지 않으므로, 스캔이 끝날 때 빈 화면만 채운다.
    fn fill_empty_screens(&mut self) {
        let SkinList::Ready(skins) = &self.skins else {
            return;
        };
        let Some(theme) = self.config.skin.theme.clone() else {
            return;
        };
        for screen in Screen::ALL {
            let first = first_skin_of(skins, &theme, screen);
            let current = screen_skin_mut(&mut self.config, screen);
            if current.path.is_none() {
                current.path = first;
            }
        }
    }

    /// 스킨을 바꾸면 이전 스킨의 옵션 선택은 의미가 없으므로 지운다.
    fn select_skin(&mut self, screen: Screen, index: usize) {
        let SkinList::Ready(skins) = &self.skins else {
            return;
        };
        let Some(skin) = skins.get(index) else {
            return;
        };
        let current = screen_skin_mut(&mut self.config, screen);
        if current.path.as_ref() == Some(&skin.relative_path) {
            return;
        }
        *current = ScreenSkin {
            path: Some(skin.relative_path.clone()),
            ..ScreenSkin::default()
        };
        self.offset_texts.clear();
    }

    fn language(&self) -> Language {
        self.config.launcher.language
    }

    fn txt<'a>(&self, content: impl iced::widget::text::IntoFragment<'a>) -> TextWidget<'a> {
        text(content).font(self.font)
    }

    fn subscription(&self) -> Subscription<Message> {
        if self.capturing_key.is_some() {
            keyboard::listen().map(Message::KeyEvent)
        } else {
            Subscription::none()
        }
    }

    fn capture_key(&mut self, event: &keyboard::Event) {
        let (Some(slot), keyboard::Event::KeyPressed { physical_key, .. }) =
            (self.capturing_key, event)
        else {
            return;
        };
        let Physical::Code(code) = physical_key else {
            self.status = Some(tr(self.language(), Text::UnsupportedKey).to_owned());
            return;
        };
        if *code == keyboard::key::Code::Escape {
            self.capturing_key = None;
            return;
        }
        match assign_key(
            self.language(),
            &mut self.config.keys,
            slot,
            &format!("{code:?}"),
        ) {
            Ok(()) => {
                self.capturing_key = None;
                self.status = None;
            }
            Err(error) => self.status = Some(error),
        }
    }

    fn save(&self) -> Result<PathBuf, String> {
        let paths = self.paths()?;
        prismic_config::save(&paths.config, &self.config)
            .map_err(|error| i18n::save_failed(self.language(), &error.to_string()))?;
        Ok(paths.config.clone())
    }

    fn launch(&self) -> Result<(), String> {
        let paths = self.paths()?;
        let mut child = std::process::Command::new(&paths.game_exe)
            .spawn()
            .map_err(|error| {
                i18n::launch_failed(self.language(), &paths.game_exe, &error.to_string())
            })?;
        // 게임이 끝나면 좀비 프로세스로 남지 않게 거둔다.
        std::thread::spawn(move || {
            if let Err(error) = child.wait() {
                log::warn!("failed to wait for the game process: {error}");
            }
        });
        Ok(())
    }

    fn paths(&self) -> Result<&LauncherPaths, String> {
        self.paths
            .as_ref()
            .ok_or_else(|| tr(self.language(), Text::NoExePath).to_owned())
    }

    fn view(&self) -> Element<'_, Message> {
        let language = self.language();
        let tabs = Tab::ALL.iter().fold(row![].spacing(SPACING), |tabs, &tab| {
            let style = if tab == self.tab {
                button::primary
            } else {
                button::subtle
            };
            tabs.push(
                button(self.txt(tab.label(language)))
                    .on_press(Message::TabSelected(tab))
                    .style(style),
            )
        });
        let tab_bar = row![
            tabs,
            space::horizontal(),
            pick_list(
                LANGUAGE_CHOICES,
                Some(LanguageChoice(language)),
                |choice: LanguageChoice| Message::LanguageSelected(choice.0),
            )
            .font(self.font),
        ]
        .spacing(SPACING)
        .align_y(iced::Alignment::Center);
        // BMS 폴더 목록은 자체 스크롤 영역을 가지므로 바깥 스크롤로 감싸지 않는다.
        let page: Element<'_, Message> = match self.tab {
            Tab::Skin => scrollable(self.skin_view()).height(Length::Fill).into(),
            Tab::Bms => self.bms_view(),
            Tab::Video => scrollable(self.video_view()).height(Length::Fill).into(),
            Tab::Audio => scrollable(self.audio_view()).height(Length::Fill).into(),
            Tab::Play => scrollable(self.play_view()).height(Length::Fill).into(),
            Tab::Keys => scrollable(self.keys_view()).height(Length::Fill).into(),
            Tab::Etc => scrollable(self.etc_view()).height(Length::Fill).into(),
        };
        let footer = row![
            self.txt(self.status.as_deref().unwrap_or(""))
                .width(Length::Fill),
            button(self.txt(tr(language, Text::Save)))
                .on_press(Message::Save)
                .style(button::secondary),
            button(self.txt(tr(language, Text::Launch))).on_press(Message::Launch),
        ]
        .spacing(SPACING)
        .align_y(iced::Alignment::Center);
        column![
            container(tab_bar).padding([PADDING, PADDING]),
            rule::horizontal(1),
            container(page).padding(PADDING).height(Length::Fill),
            rule::horizontal(1),
            container(footer).padding(PADDING),
        ]
        .into()
    }

    fn skin_view(&self) -> Element<'_, Message> {
        let language = self.language();
        let SkinList::Ready(skins) = &self.skins else {
            return self.txt(tr(language, Text::Scanning)).into();
        };
        let themes = skins::themes(skins);
        if themes.is_empty() {
            let skins_dir = self
                .paths
                .as_ref()
                .map(|paths| paths.skins_dir.display().to_string())
                .unwrap_or_default();
            return self.txt(i18n::no_themes(language, &skins_dir)).into();
        }
        let theme = self.config.skin.theme.clone();
        let mut content = column![labeled(
            self.font,
            tr(language, Text::Theme),
            pick_list(themes, theme, Message::ThemeSelected)
                .font(self.font)
                .placeholder(tr(language, Text::SelectTheme))
                .width(Length::Fill),
        )]
        .spacing(SPACING);
        for screen in Screen::ALL {
            content = content.push(rule::horizontal(1));
            content = content.push(self.screen_skin_view(skins, screen));
        }
        content.into()
    }

    fn screen_skin_view<'a>(&self, skins: &'a [SkinEntry], screen: Screen) -> Element<'a, Message> {
        let language = self.language();
        let choices: Vec<SkinChoice> = skins
            .iter()
            .enumerate()
            .filter(|(_, skin)| skin.screen == screen)
            .map(|(index, skin)| SkinChoice::new(index, skin))
            .collect();
        let configured = &screen_skin(&self.config, screen).path;
        let selected_index = configured.as_ref().and_then(|path| {
            skins
                .iter()
                .position(|skin| skin.screen == screen && &skin.relative_path == path)
        });
        let selected = selected_index
            .and_then(|index| choices.iter().find(|choice| choice.index == index).cloned());
        let label = i18n::skin_label(language, screen.label(language));
        if choices.is_empty() && selected.is_none() {
            return labeled(
                self.font,
                &label,
                self.txt(tr(language, Text::NoSkinForScreen)),
            );
        }
        let mut content = column![labeled(
            self.font,
            &label,
            pick_list(choices, selected, move |choice| Message::SkinSelected(
                screen, choice
            ))
            .font(self.font)
            .placeholder(tr(language, Text::SelectSkin))
            .width(Length::Fill),
        )]
        .spacing(SPACING);
        match (selected_index, configured) {
            (Some(index), _) => {
                let skin = &skins[index];
                content = content.push(self.txt(skin.relative_path.display().to_string()).size(12));
                content = content.push(self.resolution_view(screen));
                for option in &skin.custom_options {
                    content = content.push(self.custom_option_view(screen, option));
                }
                for file in &skin.custom_files {
                    content = content.push(self.custom_file_view(screen, file));
                }
                for offset in &skin.custom_offsets {
                    content = content.push(self.custom_offset_view(screen, offset));
                }
            }
            (None, Some(missing)) => {
                content = content.push(self.txt(i18n::missing_skin(language, missing)));
            }
            (None, None) => {}
        }
        content.into()
    }

    fn resolution_view<'a>(&self, screen: Screen) -> Element<'a, Message> {
        let language = self.language();
        let choices: Vec<LabelChoice> = RESOLUTION_CHOICES
            .iter()
            .enumerate()
            .map(|(index, choice)| LabelChoice {
                index,
                label: match choice {
                    None => tr(language, Text::SkinResolutionAuto).to_owned(),
                    Some(SkinResolutionChoice::Sd) => "SD 640x480".to_owned(),
                    Some(SkinResolutionChoice::Hd) => "HD 1280x720".to_owned(),
                    Some(SkinResolutionChoice::Fullhd) => "FHD 1920x1080".to_owned(),
                    Some(SkinResolutionChoice::Uhd) => "UHD 3840x2160".to_owned(),
                },
            })
            .collect();
        let current = screen_skin(&self.config, screen).resolution;
        let selected = RESOLUTION_CHOICES
            .iter()
            .position(|choice| *choice == current)
            .and_then(|index| choices.get(index).cloned());
        labeled(
            self.font,
            tr(language, Text::SkinResolution),
            pick_list(choices, selected, move |choice: LabelChoice| {
                Message::SkinResolutionSelected(screen, choice.index)
            })
            .font(self.font)
            .width(Length::Fill),
        )
    }

    fn custom_option_view<'a>(
        &self,
        screen: Screen,
        option: &'a prismic_skin::CustomOption,
    ) -> Element<'a, Message> {
        let choices: Vec<LabelChoice> = option
            .labels
            .iter()
            .enumerate()
            .map(|(index, label)| LabelChoice {
                index,
                label: label.clone(),
            })
            .collect();
        // 선택이 없거나 범위 밖이면 스킨 로더가 첫 라벨을 쓴다(`prismic_skin::SkinSettings`).
        let selected_index = screen_skin(&self.config, screen)
            .options
            .get(&option.title)
            .copied()
            .filter(|index| *index < choices.len())
            .unwrap_or(0);
        let selected = choices.get(selected_index).cloned();
        let title = option.title.clone();
        labeled(
            self.font,
            &option.title,
            pick_list(choices, selected, move |choice: LabelChoice| {
                Message::SkinOptionSelected {
                    screen,
                    title: title.clone(),
                    label_index: choice.index,
                }
            })
            .font(self.font)
            .width(Length::Fill),
        )
    }

    /// 스킨이 허용한 축만 숫자 칸으로 보인다. y는 위쪽이 양수다.
    fn custom_offset_view<'a>(
        &self,
        screen: Screen,
        offset: &'a prismic_skin::CustomOffset,
    ) -> Element<'a, Message> {
        let saved = screen_skin(&self.config, screen)
            .offsets
            .get(&offset.title)
            .copied()
            .unwrap_or_default();
        let mut fields = row![].spacing(SPACING);
        for (axis, name) in OFFSET_AXIS_NAMES.iter().enumerate() {
            if !offset.allowed[axis] {
                continue;
            }
            let key = (screen, offset.title.clone(), axis);
            let shown = self
                .offset_texts
                .get(&key)
                .cloned()
                .unwrap_or_else(|| offset_axis(&saved, axis).to_string());
            let title = offset.title.clone();
            fields = fields.push(self.txt(*name));
            fields = fields.push(
                text_input("0", &shown)
                    .font(self.font)
                    .on_input(move |text| Message::SkinOffsetEdited {
                        screen,
                        title: title.clone(),
                        axis,
                        text,
                    })
                    .width(Length::Fixed(OFFSET_INPUT_WIDTH)),
            );
        }
        labeled(self.font, &offset.title, fields)
    }

    fn custom_file_view<'a>(
        &self,
        screen: Screen,
        file: &'a skins::CustomFileEntry,
    ) -> Element<'a, Message> {
        let language = self.language();
        if file.candidates.is_empty() {
            return labeled(
                self.font,
                &file.title,
                self.txt(tr(language, Text::NoFilesToChoose)),
            );
        }
        // 선택이 없으면 스킨 로더가 기본 이름, 그다음 정렬 첫 파일을 쓴다.
        let current = screen_skin(&self.config, screen)
            .files
            .get(&file.title)
            .or(file.default_name.as_ref());
        let selected = current
            .and_then(|name| {
                file.candidates
                    .iter()
                    .find(|candidate| candidate.eq_ignore_ascii_case(name))
            })
            .or(file.candidates.first())
            .cloned();
        let title = file.title.clone();
        labeled(
            self.font,
            &file.title,
            pick_list(file.candidates.as_slice(), selected, move |name: String| {
                Message::SkinFileSelected {
                    screen,
                    title: title.clone(),
                    name,
                }
            })
            .font(self.font)
            .width(Length::Fill),
        )
    }

    fn bms_view(&self) -> Element<'_, Message> {
        let language = self.language();
        let folders = &self.config.bms.folders;
        let header = row![
            self.txt(i18n::folder_count(language, folders.len()))
                .width(Length::Fill),
            button(self.txt(tr(language, Text::AddFolder))).on_press(Message::AddBmsFolders),
        ]
        .spacing(SPACING)
        .align_y(iced::Alignment::Center);
        let list: Element<'_, Message> = if folders.is_empty() {
            container(self.txt(tr(language, Text::NoFolders)))
                .center(Length::Fill)
                .into()
        } else {
            let rows = folders.iter().enumerate().fold(
                column![].spacing(SPACING),
                |rows, (index, folder)| {
                    rows.push(
                        row![
                            self.txt(folder.display().to_string()).width(Length::Fill),
                            button(self.txt(tr(language, Text::Remove)))
                                .on_press(Message::RemoveBmsFolder(index))
                                .style(button::danger),
                        ]
                        .spacing(SPACING)
                        .align_y(iced::Alignment::Center),
                    )
                },
            );
            scrollable(container(rows).padding(SPACING))
                .height(Length::Fill)
                .into()
        };
        column![
            header,
            container(list)
                .style(container::bordered_box)
                .width(Length::Fill)
                .height(Length::Fill),
        ]
        .spacing(SPACING)
        .into()
    }

    fn video_view(&self) -> Element<'_, Message> {
        let language = self.language();
        let video = &self.config.video;
        let mut resolutions = STANDARD_RESOLUTIONS.to_vec();
        if !resolutions.contains(&video.window_size) {
            resolutions.push(video.window_size);
        }
        let mut max_fps_choices: Vec<MaxFpsChoice> = MAX_FPS_CHOICES
            .iter()
            .map(|&max_fps| MaxFpsChoice { max_fps, language })
            .collect();
        if !MAX_FPS_CHOICES.contains(&video.max_fps) {
            max_fps_choices.push(MaxFpsChoice {
                max_fps: video.max_fps,
                language,
            });
        }
        let resolution_label = if video.fullscreen {
            tr(language, Text::WindowSizeFullscreen)
        } else {
            tr(language, Text::WindowSize)
        };
        let view = column![
            labeled(
                self.font,
                resolution_label,
                pick_list(
                    resolutions,
                    Some(video.window_size),
                    Message::ResolutionSelected
                )
                .font(self.font)
                .width(Length::Fill),
            ),
            checkbox(video.fullscreen)
                .font(self.font)
                .label(tr(language, Text::Fullscreen))
                .on_toggle(Message::FullscreenToggled),
            labeled(
                self.font,
                tr(language, Text::PresentMode),
                pick_list(
                    PresentModeSetting::ALL,
                    Some(video.present_mode),
                    Message::PresentModeSelected
                )
                .font(self.font)
                .width(Length::Fill),
            ),
            labeled(
                self.font,
                tr(language, Text::MaxFps),
                pick_list(
                    max_fps_choices,
                    Some(MaxFpsChoice {
                        max_fps: video.max_fps,
                        language
                    }),
                    Message::MaxFpsSelected
                )
                .font(self.font)
                .width(Length::Fill),
            ),
        ]
        .spacing(SPACING);
        if cfg!(target_os = "linux") {
            view.push(
                checkbox(video.xwayland)
                    .font(self.font)
                    .label(tr(language, Text::Xwayland))
                    .on_toggle(Message::XwaylandToggled),
            )
            .into()
        } else {
            view.into()
        }
    }

    fn audio_view(&self) -> Element<'_, Message> {
        let language = self.language();
        let audio = &self.config.audio;
        let quantum_choices: Vec<QuantumChoice> = QUANTUM_FRAME_CHOICES
            .iter()
            .map(|&frames| QuantumChoice { frames, language })
            .collect();
        let device_row: Element<'_, Message> = match &self.devices {
            DeviceList::Loading => labeled(
                self.font,
                tr(language, Text::OutputDevice),
                self.txt(tr(language, Text::ReadingDevices)),
            ),
            DeviceList::Failed(error) => column![
                labeled(
                    self.font,
                    tr(language, Text::OutputDevice),
                    self.txt(tr(language, Text::SystemDefault)),
                ),
                self.txt(i18n::devices_failed(language, error)).size(12),
            ]
            .spacing(SPACING)
            .into(),
            DeviceList::Ready(devices) => {
                let mut choices = vec![DeviceChoice::system_default(language)];
                choices.extend(devices.iter().cloned());
                let selected = match &audio.output_device {
                    None => DeviceChoice::system_default(language),
                    Some(node_name) => choices
                        .iter()
                        .find(|choice| choice.node_name.as_ref() == Some(node_name))
                        .cloned()
                        .unwrap_or_else(|| DeviceChoice::disconnected(language, node_name)),
                };
                if !choices.contains(&selected) {
                    choices.push(selected.clone());
                }
                labeled(
                    self.font,
                    tr(language, Text::OutputDevice),
                    pick_list(choices, Some(selected), Message::DeviceSelected)
                        .font(self.font)
                        .width(Length::Fill),
                )
            }
        };
        column![
            labeled(
                self.font,
                tr(language, Text::BufferSize),
                pick_list(
                    quantum_choices,
                    Some(QuantumChoice {
                        frames: audio.quantum_frames,
                        language
                    }),
                    Message::QuantumSelected
                )
                .font(self.font)
                .width(Length::Fill),
            ),
            device_row,
        ]
        .spacing(SPACING)
        .into()
    }

    fn keys_view(&self) -> Element<'_, Message> {
        let language = self.language();
        let mut content = column![].spacing(SPACING);
        let names = self.config.keys.names();
        for (slot, name) in names.into_iter().enumerate() {
            let label = i18n::key_slot_label(language, slot);
            if slot == PANEL_SLOT_START {
                content = content.push(rule::horizontal(1));
            }
            let caption = if self.capturing_key == Some(slot) {
                tr(language, Text::KeyCapturing).to_owned()
            } else {
                name.to_owned()
            };
            content = content.push(labeled(
                self.font,
                &label,
                button(self.txt(caption))
                    .on_press(Message::KeyCaptureStarted(slot))
                    .width(Length::Fill)
                    .style(button::secondary),
            ));
        }
        content
            .push(self.txt(tr(language, Text::KeysHelp)).size(12))
            .push(
                button(self.txt(tr(language, Text::KeysReset)))
                    .on_press(Message::KeysReset)
                    .style(button::secondary),
            )
            .into()
    }

    fn etc_view(&self) -> Element<'_, Message> {
        let language = self.language();
        let choices: Vec<LabelChoice> = SkinPipeline::ALL
            .iter()
            .enumerate()
            .map(|(index, pipeline)| LabelChoice {
                index,
                label: match pipeline {
                    SkinPipeline::Legacy => tr(language, Text::SkinPipelineLegacy),
                    SkinPipeline::Native => tr(language, Text::SkinPipelineNative),
                }
                .to_owned(),
            })
            .collect();
        let current = self.config.experimental.skin_pipeline;
        let selected = SkinPipeline::ALL
            .iter()
            .position(|pipeline| *pipeline == current)
            .and_then(|index| choices.get(index).cloned());
        let scroll_choices: Vec<LabelChoice> = BAR_SCROLL_CHOICES
            .iter()
            .enumerate()
            .map(|(index, style)| LabelChoice {
                index,
                label: match style {
                    None => tr(language, Text::BarScrollSkin),
                    Some(BarScrollStyle::Classic) => tr(language, Text::BarScrollClassic),
                    Some(BarScrollStyle::Spring) => tr(language, Text::BarScrollSpring),
                }
                .to_owned(),
            })
            .collect();
        let selected_scroll = BAR_SCROLL_CHOICES
            .iter()
            .position(|style| *style == self.config.select.bar_scroll)
            .and_then(|index| scroll_choices.get(index).cloned());
        column![
            checkbox(self.config.discord.rich_presence)
                .font(self.font)
                .label(tr(language, Text::DiscordRichPresence))
                .on_toggle(Message::DiscordToggled),
            labeled(
                self.font,
                tr(language, Text::SkinPipeline),
                pick_list(choices, selected, |choice: LabelChoice| {
                    Message::SkinPipelineSelected(choice.index)
                })
                .font(self.font)
                .width(Length::Fill),
            ),
            labeled(
                self.font,
                tr(language, Text::BarScroll),
                pick_list(scroll_choices, selected_scroll, |choice: LabelChoice| {
                    Message::BarScrollSelected(choice.index)
                })
                .font(self.font)
                .width(Length::Fill),
            ),
        ]
        .spacing(SPACING)
        .into()
    }

    fn play_view(&self) -> Element<'_, Message> {
        let language = self.language();
        column![
            labeled(
                self.font,
                tr(language, Text::GreenNumber),
                text_input("300", &self.green_number_text)
                    .font(self.font)
                    .on_input(Message::GreenNumberEdited)
                    .width(Length::Fill),
            ),
            self.txt(tr(language, Text::GreenHelp)).size(12),
            checkbox(self.config.play.sudden_plus)
                .font(self.font)
                .label(tr(language, Text::SuddenPlus))
                .on_toggle(Message::SuddenPlusToggled),
            labeled(
                self.font,
                tr(language, Text::SuddenWhite),
                text_input("0", &self.sudden_white_text)
                    .font(self.font)
                    .on_input(Message::SuddenWhiteEdited)
                    .width(Length::Fill),
            ),
            labeled(
                self.font,
                tr(language, Text::LiftWhite),
                text_input("0", &self.lift_white_text)
                    .font(self.font)
                    .on_input(Message::LiftWhiteEdited)
                    .width(Length::Fill),
            ),
            self.txt(tr(language, Text::WhiteHelp)).size(12),
            labeled(
                self.font,
                tr(language, Text::JudgeOffset),
                text_input("0", &self.judge_offset_text)
                    .font(self.font)
                    .on_input(Message::JudgeOffsetEdited)
                    .width(Length::Fill),
            ),
            labeled(
                self.font,
                tr(language, Text::DisplayOffset),
                text_input("0", &self.display_offset_text)
                    .font(self.font)
                    .on_input(Message::DisplayOffsetEdited)
                    .width(Length::Fill),
            ),
            self.txt(tr(language, Text::OffsetHelp)).size(12),
            checkbox(self.config.play.autoplay)
                .font(self.font)
                .label(tr(language, Text::Autoplay))
                .on_toggle(Message::AutoplayToggled),
            checkbox(self.config.play.bga)
                .font(self.font)
                .label(tr(language, Text::Bga))
                .on_toggle(Message::BgaToggled),
        ]
        .spacing(SPACING)
        .into()
    }
}

/// `slot`(`KeysConfig::names` 위치)에 키를 지정한다. 레인 키끼리, 패널 키끼리, 레인 키와 패널 키 사이에
/// 같은 키를 쓸 수 없고 게임이 모르는 키도 받지 않는다.
fn assign_key(
    language: Language,
    keys: &mut KeysConfig,
    slot: usize,
    name: &str,
) -> Result<(), String> {
    if prismic_input::Key::from_name(name).is_none() {
        return Err(i18n::key_unassignable(language, name));
    }
    let names = keys.names();
    if let Some(other) = (0..KeysConfig::COUNT).find(|&other| other != slot && names[other] == name)
    {
        let other_label = i18n::key_slot_label(language, other);
        return Err(i18n::key_already_used(language, name, &other_label));
    }
    name.clone_into(keys.names_mut()[slot]);
    Ok(())
}

/// 흰 숫자 입력을 받아 `target`에 넣는다. 다른 덮개(`other_white`)와 합쳐 레인을 다 가리면 넣지 않는다.
/// 돌려주는 값은 상태 표시줄 문구다.
fn edit_white_number(
    language: Language,
    name: &str,
    edited: &str,
    other_white: u32,
    target: &mut u32,
) -> Option<String> {
    match edited.trim().parse::<u32>() {
        Ok(white) if WHITE_NUMBER_RANGE.contains(&(white + other_white)) => {
            *target = white;
            None
        }
        _ => Some(i18n::white_number_range(
            language,
            name,
            *WHITE_NUMBER_RANGE.start(),
            *WHITE_NUMBER_RANGE.end(),
            *target,
        )),
    }
}

/// `prismic_config::OffsetValue` 축 순서(x, y, w, h, r, a). 스킨 `#CUSTOMOFFSET` 허용 플래그 순서와 같다.
const OFFSET_AXIS_NAMES: [&str; 6] = ["x", "y", "w", "h", "r", "a"];
const OFFSET_INPUT_WIDTH: f32 = 56.0;

fn offset_axis(offset: &OffsetValue, axis: usize) -> i32 {
    [offset.x, offset.y, offset.w, offset.h, offset.r, offset.a][axis]
}

fn offset_axis_mut(offset: &mut OffsetValue, axis: usize) -> &mut i32 {
    match axis {
        0 => &mut offset.x,
        1 => &mut offset.y,
        2 => &mut offset.w,
        3 => &mut offset.h,
        4 => &mut offset.r,
        _ => &mut offset.a,
    }
}

/// 오프셋 입력을 받아 `target`에 넣는다. 범위 밖이면 넣지 않는다. 돌려주는 값은 상태 표시줄 문구다.
fn edit_offset_ms(
    language: Language,
    name: &str,
    edited: &str,
    target: &mut i32,
) -> Option<String> {
    match edited.trim().parse::<i32>() {
        Ok(offset_ms) if OFFSET_MS_RANGE.contains(&offset_ms) => {
            *target = offset_ms;
            None
        }
        _ => Some(i18n::offset_range(
            language,
            name,
            *OFFSET_MS_RANGE.start(),
            *OFFSET_MS_RANGE.end(),
            *target,
        )),
    }
}

fn screen_skin(config: &Config, screen: Screen) -> &ScreenSkin {
    match screen {
        Screen::Play => &config.skin.play,
        Screen::Select => &config.skin.select,
        Screen::Decide => &config.skin.decide,
        Screen::Result => &config.skin.result,
    }
}

fn screen_skin_mut(config: &mut Config, screen: Screen) -> &mut ScreenSkin {
    match screen {
        Screen::Play => &mut config.skin.play,
        Screen::Select => &mut config.skin.select,
        Screen::Decide => &mut config.skin.decide,
        Screen::Result => &mut config.skin.result,
    }
}

fn labeled<'a>(
    font: Font,
    label: &str,
    control: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    row![
        text(label.to_owned()).font(font).width(LABEL_WIDTH),
        control.into(),
        space::horizontal().width(0),
    ]
    .spacing(SPACING)
    .align_y(iced::Alignment::Center)
    .into()
}

struct AddedFolders {
    added: usize,
    skipped: usize,
}

/// 이미 목록에 있거나 같은 선택 안에서 겹치는 폴더는 건너뛰고 뒤에 붙인다.
fn add_new_folders(folders: &mut Vec<PathBuf>, picked: Vec<PathBuf>) -> AddedFolders {
    let mut added = 0;
    let mut skipped = 0;
    for folder in picked {
        if folders.contains(&folder) {
            skipped += 1;
        } else {
            folders.push(folder);
            added += 1;
        }
    }
    AddedFolders { added, skipped }
}

fn first_skin_of(skins: &[SkinEntry], theme: &str, screen: Screen) -> Option<PathBuf> {
    skins
        .iter()
        .find(|skin| skin.screen == screen && skin.theme.as_deref() == Some(theme))
        .map(|skin| skin.relative_path.clone())
}

fn launcher_paths() -> std::io::Result<LauncherPaths> {
    let exe_dir = prismic_config::exe_dir()?;
    Ok(LauncherPaths {
        config: exe_dir.join(prismic_config::CONFIG_FILE_NAME),
        skins_dir: exe_dir.join(prismic_config::SKINS_DIR_NAME),
        game_exe: game_exe_path(&exe_dir),
    })
}

fn game_exe_path(exe_dir: &Path) -> PathBuf {
    exe_dir.join(format!("{GAME_EXE_STEM}{}", std::env::consts::EXE_SUFFIX))
}

async fn pick_folders(language: Language) -> Vec<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title(tr(language, Text::PickFolderTitle))
        .pick_folders()
        .await
        .unwrap_or_default()
        .iter()
        .map(|handle| handle.path().to_path_buf())
        .collect()
}

#[cfg(target_os = "linux")]
fn list_devices() -> Result<Vec<DeviceChoice>, String> {
    let devices = prismic_pipewire::list_output_devices().map_err(|error| error.to_string())?;
    Ok(devices
        .into_iter()
        .map(|device| DeviceChoice {
            node_name: Some(device.node_name),
            label: device.description,
        })
        .collect())
}

#[cfg(not(target_os = "linux"))]
fn list_devices() -> Result<Vec<DeviceChoice>, String> {
    Ok(Vec::new())
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct SkinChoice {
    index: usize,
    label: String,
}

impl SkinChoice {
    fn new(index: usize, skin: &SkinEntry) -> Self {
        let mut label = match &skin.theme {
            Some(folder) => format!("{folder} / {}", skin.title),
            None => skin.title.clone(),
        };
        if !skin.maker.is_empty() {
            label.push_str(" — ");
            label.push_str(&skin.maker);
        }
        Self { index, label }
    }
}

impl fmt::Display for SkinChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// `None`은 스킨 헤더의 `#RESOLUTION`을 따른다.
const RESOLUTION_CHOICES: [Option<SkinResolutionChoice>; 5] = [
    None,
    Some(SkinResolutionChoice::Sd),
    Some(SkinResolutionChoice::Hd),
    Some(SkinResolutionChoice::Fullhd),
    Some(SkinResolutionChoice::Uhd),
];

#[derive(Debug, Clone, PartialEq, Eq)]
struct LabelChoice {
    index: usize,
    label: String,
}

impl fmt::Display for LabelChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct QuantumChoice {
    frames: u32,
    language: Language,
}

impl fmt::Display for QuantumChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let duration_ms = f64::from(self.frames) * 1000.0 / MIXER_SAMPLE_RATE_HZ;
        f.write_str(&i18n::quantum_label(
            self.language,
            self.frames,
            duration_ms,
        ))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct MaxFpsChoice {
    max_fps: u32,
    language: Language,
}

impl fmt::Display for MaxFpsChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self.max_fps {
            0 => f.write_str(tr(self.language, Text::Unlimited)),
            max_fps => write!(f, "{max_fps} fps"),
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
struct LanguageChoice(Language);

const LANGUAGE_CHOICES: [LanguageChoice; 4] = [
    LanguageChoice(Language::Korean),
    LanguageChoice(Language::English),
    LanguageChoice(Language::Japanese),
    LanguageChoice(Language::SimplifiedChinese),
];

impl fmt::Display for LanguageChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let name = i18n::LANGUAGE_NAMES
            .iter()
            .find(|(language, _)| *language == self.0)
            .map_or("", |(_, name)| name);
        f.write_str(name)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DeviceChoice {
    /// `None`이면 시스템 기본 장치다.
    node_name: Option<String>,
    label: String,
}

impl DeviceChoice {
    fn system_default(language: Language) -> Self {
        Self {
            node_name: None,
            label: tr(language, Text::SystemDefault).to_owned(),
        }
    }

    /// 설정에 있지만 지금 연결되지 않은 장치. 게임은 이 장치가 없으면 기본 장치로 출력한다.
    fn disconnected(language: Language, node_name: &str) -> Self {
        Self {
            node_name: Some(node_name.to_owned()),
            label: i18n::device_disconnected(language, node_name),
        }
    }
}

impl fmt::Display for DeviceChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn assign_key_rejects_duplicates_and_unknown_keys() {
        let mut keys = KeysConfig::default();
        assert!(assign_key(Language::Korean, &mut keys, 2, "KeyA").is_ok());
        assert_eq!(keys.key1, "KeyA");
        assert!(assign_key(Language::Korean, &mut keys, 3, "KeyA").is_err());
        assert!(assign_key(Language::Korean, &mut keys, PANEL_SLOT_START, "KeyA").is_err());
        assert!(assign_key(Language::Korean, &mut keys, 3, "Escape").is_err());
        assert_eq!(keys.key2, "KeyD");
        assert!(assign_key(Language::Korean, &mut keys, 2, "KeyA").is_ok());
    }

    fn quantum(frames: u32) -> String {
        QuantumChoice {
            frames,
            language: Language::Korean,
        }
        .to_string()
    }

    #[test]
    fn quantum_choice_shows_frames_and_milliseconds() {
        assert_eq!(quantum(128), "128 프레임 (2.7 ms)");
        assert_eq!(quantum(1024), "1024 프레임 (21.3 ms)");
    }

    #[test]
    fn adding_folders_skips_existing_and_repeated_ones() {
        let mut folders = vec![PathBuf::from("/bms/a")];
        let added = add_new_folders(
            &mut folders,
            vec![
                PathBuf::from("/bms/a/"),
                PathBuf::from("/bms/b"),
                PathBuf::from("/bms/b"),
                PathBuf::from("/bms/c"),
            ],
        );
        assert_eq!((added.added, added.skipped), (2, 2));
        assert_eq!(
            folders,
            [
                PathBuf::from("/bms/a"),
                PathBuf::from("/bms/b"),
                PathBuf::from("/bms/c")
            ]
        );
    }
}
