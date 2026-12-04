#![forbid(unsafe_code)]

mod skins;
mod ui_font;

use std::fmt;
use std::path::{Path, PathBuf};

use iced::widget::{
    button, checkbox, column, container, pick_list, row, rule, scrollable, space, text,
};
use iced::{Element, Font, Length, Size, Task};
use prismic_config::{
    Config, PresentModeSetting, QUANTUM_FRAME_CHOICES, Resolution, STANDARD_RESOLUTIONS,
};

use skins::SkinEntry;

const WINDOW_TITLE: &str = "prismic launcher";
const WINDOW_SIZE: Size = Size::new(640.0, 560.0);
const GAME_EXE_STEM: &str = "prismic";
const MIXER_SAMPLE_RATE_HZ: f64 = 48_000.0;
const SPACING: f32 = 8.0;
const PADDING: f32 = 16.0;
const LABEL_WIDTH: f32 = 160.0;

fn main() -> iced::Result {
    env_logger::Builder::from_env(env_logger::Env::default().default_filter_or("warn")).init();
    iced::application(Launcher::boot, Launcher::update, Launcher::view)
        .title(WINDOW_TITLE)
        .window_size(WINDOW_SIZE)
        .default_font(Font::with_name(ui_font::family()))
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
}

impl Tab {
    const ALL: [Self; 4] = [Self::Skin, Self::Bms, Self::Video, Self::Audio];

    fn label(self) -> &'static str {
        match self {
            Self::Skin => "스킨",
            Self::Bms => "BMS 폴더",
            Self::Video => "화면",
            Self::Audio => "오디오",
        }
    }
}

#[derive(Debug, Clone)]
enum Message {
    TabSelected(Tab),
    SkinsScanned(Vec<SkinEntry>),
    SkinSelected(SkinChoice),
    SkinOptionSelected { title: String, label_index: usize },
    SkinFileSelected { title: String, name: String },
    AddBmsFolders,
    BmsFoldersPicked(Vec<PathBuf>),
    RemoveBmsFolder(usize),
    ResolutionSelected(Resolution),
    FullscreenToggled(bool),
    PresentModeSelected(PresentModeSetting),
    QuantumSelected(QuantumChoice),
    DevicesListed(Result<Vec<DeviceChoice>, String>),
    DeviceSelected(DeviceChoice),
    Save,
    Launch,
}

impl Launcher {
    fn boot() -> (Self, Task<Message>) {
        let (paths, path_error) = match launcher_paths() {
            Ok(paths) => (Some(paths), None),
            Err(error) => (None, Some(format!("실행 파일 위치를 알 수 없음: {error}"))),
        };
        let (config, config_error) = match &paths {
            Some(paths) => match prismic_config::load(&paths.config) {
                Ok(config) => (config, None),
                Err(error) => (
                    Config::default(),
                    Some(format!(
                        "설정 파일을 읽지 못해 기본값을 씀(저장하면 덮어씀): {error}"
                    )),
                ),
            },
            None => (Config::default(), None),
        };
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
            tab: Tab::Skin,
            config,
            paths,
            skins: SkinList::Scanning,
            devices: DeviceList::Loading,
            status: path_error.or(config_error),
        };
        let list_devices = Task::perform(async { list_devices() }, Message::DevicesListed);
        (launcher, Task::batch([scan_skins, list_devices]))
    }

    fn update(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::TabSelected(tab) => self.tab = tab,
            Message::SkinsScanned(skins) => self.skins = SkinList::Ready(skins),
            Message::SkinSelected(choice) => self.select_skin(choice),
            Message::SkinOptionSelected { title, label_index } => {
                self.config.skin.option_choices.insert(title, label_index);
            }
            Message::SkinFileSelected { title, name } => {
                self.config.skin.file_choices.insert(title, name);
            }
            Message::AddBmsFolders => {
                return Task::perform(pick_folders(), Message::BmsFoldersPicked);
            }
            Message::BmsFoldersPicked(folders) => {
                if !folders.is_empty() {
                    let added = add_new_folders(&mut self.config.bms.folders, folders);
                    self.status = Some(match added.skipped {
                        0 => format!("폴더 {}개 추가함", added.added),
                        skipped => format!(
                            "폴더 {}개 추가함, 이미 있는 {skipped}개는 건너뜀",
                            added.added
                        ),
                    });
                }
            }
            Message::RemoveBmsFolder(index) => {
                if index < self.config.bms.folders.len() {
                    self.config.bms.folders.remove(index);
                }
            }
            Message::ResolutionSelected(resolution) => self.config.video.window_size = resolution,
            Message::FullscreenToggled(fullscreen) => self.config.video.fullscreen = fullscreen,
            Message::PresentModeSelected(mode) => self.config.video.present_mode = mode,
            Message::QuantumSelected(QuantumChoice(frames)) => {
                self.config.audio.quantum_frames = frames;
            }
            Message::DevicesListed(Ok(devices)) => self.devices = DeviceList::Ready(devices),
            Message::DevicesListed(Err(error)) => self.devices = DeviceList::Failed(error),
            Message::DeviceSelected(choice) => self.config.audio.output_device = choice.node_name,
            Message::Save => {
                self.status = Some(match self.save() {
                    Ok(path) => format!("저장함: {}", path.display()),
                    Err(error) => error,
                });
            }
            Message::Launch => {
                self.status = Some(match self.save().and_then(|_| self.launch()) {
                    Ok(()) => "게임을 실행함".to_owned(),
                    Err(error) => error,
                });
            }
        }
        Task::none()
    }

    /// 스킨을 바꾸면 이전 스킨의 옵션 선택은 의미가 없으므로 지운다.
    fn select_skin(&mut self, choice: SkinChoice) {
        let SkinList::Ready(skins) = &self.skins else {
            return;
        };
        let Some(skin) = skins.get(choice.index) else {
            return;
        };
        if self.config.skin.play_skin.as_ref() == Some(&skin.relative_path) {
            return;
        }
        self.config.skin.play_skin = Some(skin.relative_path.clone());
        self.config.skin.option_choices.clear();
        self.config.skin.file_choices.clear();
    }

    fn save(&self) -> Result<PathBuf, String> {
        let paths = self.paths()?;
        prismic_config::save(&paths.config, &self.config)
            .map_err(|error| format!("저장하지 못함: {error}"))?;
        Ok(paths.config.clone())
    }

    fn launch(&self) -> Result<(), String> {
        let paths = self.paths()?;
        let mut child = std::process::Command::new(&paths.game_exe)
            .spawn()
            .map_err(|error| format!("{}를 실행하지 못함: {error}", paths.game_exe.display()))?;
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
            .ok_or_else(|| "실행 파일 위치를 알 수 없어 저장할 수 없음".to_owned())
    }

    fn view(&self) -> Element<'_, Message> {
        let tabs = Tab::ALL.iter().fold(row![].spacing(SPACING), |tabs, &tab| {
            let style = if tab == self.tab {
                button::primary
            } else {
                button::subtle
            };
            tabs.push(
                button(text(tab.label()))
                    .on_press(Message::TabSelected(tab))
                    .style(style),
            )
        });
        // BMS 폴더 목록은 자체 스크롤 영역을 가지므로 바깥 스크롤로 감싸지 않는다.
        let page: Element<'_, Message> = match self.tab {
            Tab::Skin => scrollable(self.skin_view()).height(Length::Fill).into(),
            Tab::Bms => self.bms_view(),
            Tab::Video => scrollable(self.video_view()).height(Length::Fill).into(),
            Tab::Audio => scrollable(self.audio_view()).height(Length::Fill).into(),
        };
        let footer = row![
            text(self.status.as_deref().unwrap_or("")).width(Length::Fill),
            button("저장")
                .on_press(Message::Save)
                .style(button::secondary),
            button("실행").on_press(Message::Launch),
        ]
        .spacing(SPACING)
        .align_y(iced::Alignment::Center);
        column![
            container(tabs).padding([PADDING, PADDING]),
            rule::horizontal(1),
            container(page).padding(PADDING).height(Length::Fill),
            rule::horizontal(1),
            container(footer).padding(PADDING),
        ]
        .into()
    }

    fn skin_view(&self) -> Element<'_, Message> {
        let SkinList::Ready(skins) = &self.skins else {
            return text("스킨 폴더를 읽는 중...").into();
        };
        if skins.is_empty() {
            let skins_dir = self
                .paths
                .as_ref()
                .map(|paths| paths.skins_dir.display().to_string())
                .unwrap_or_default();
            return text(format!("{skins_dir}에서 7K 플레이 스킨을 찾지 못함")).into();
        }
        let choices: Vec<SkinChoice> = skins
            .iter()
            .enumerate()
            .map(|(index, skin)| SkinChoice::new(index, skin))
            .collect();
        let selected_index = self
            .config
            .skin
            .play_skin
            .as_ref()
            .and_then(|path| skins.iter().position(|skin| &skin.relative_path == path));
        let selected = selected_index.map(|index| choices[index].clone());
        let mut content = column![labeled(
            "플레이 스킨",
            pick_list(choices, selected, Message::SkinSelected)
                .placeholder("스킨 선택")
                .width(Length::Fill),
        )]
        .spacing(SPACING);

        match (selected_index, &self.config.skin.play_skin) {
            (Some(index), _) => {
                let skin = &skins[index];
                content = content.push(text(skin.relative_path.display().to_string()).size(12));
                for option in &skin.custom_options {
                    content = content.push(self.custom_option_view(option));
                }
                for file in &skin.custom_files {
                    content = content.push(self.custom_file_view(file));
                }
            }
            (None, Some(missing)) => {
                content = content.push(text(format!(
                    "설정된 스킨을 찾지 못함: {}",
                    missing.display()
                )));
            }
            (None, None) => {}
        }
        content.into()
    }

    fn custom_option_view<'a>(
        &self,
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
        let selected_index = self
            .config
            .skin
            .option_choices
            .get(&option.title)
            .copied()
            .filter(|index| *index < choices.len())
            .unwrap_or(0);
        let selected = choices.get(selected_index).cloned();
        let title = option.title.clone();
        labeled(
            &option.title,
            pick_list(choices, selected, move |choice: LabelChoice| {
                Message::SkinOptionSelected {
                    title: title.clone(),
                    label_index: choice.index,
                }
            })
            .width(Length::Fill),
        )
    }

    fn custom_file_view<'a>(&self, file: &'a skins::CustomFileEntry) -> Element<'a, Message> {
        if file.candidates.is_empty() {
            return labeled(&file.title, text("고를 파일 없음"));
        }
        // 선택이 없으면 스킨 로더가 기본 이름, 그다음 정렬 첫 파일을 쓴다.
        let current = self
            .config
            .skin
            .file_choices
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
            &file.title,
            pick_list(file.candidates.as_slice(), selected, move |name: String| {
                Message::SkinFileSelected {
                    title: title.clone(),
                    name,
                }
            })
            .width(Length::Fill),
        )
    }

    fn bms_view(&self) -> Element<'_, Message> {
        let folders = &self.config.bms.folders;
        let header = row![
            text(format!("폴더 {}개", folders.len())).width(Length::Fill),
            button("폴더 추가").on_press(Message::AddBmsFolders),
        ]
        .spacing(SPACING)
        .align_y(iced::Alignment::Center);
        let list: Element<'_, Message> = if folders.is_empty() {
            container(text(
                "추가한 폴더 없음. 폴더 추가에서 여러 폴더를 한 번에 고를 수 있음",
            ))
            .center(Length::Fill)
            .into()
        } else {
            let rows = folders.iter().enumerate().fold(
                column![].spacing(SPACING),
                |rows, (index, folder)| {
                    rows.push(
                        row![
                            text(folder.display().to_string()).width(Length::Fill),
                            button("제거")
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
        let video = &self.config.video;
        let mut resolutions = STANDARD_RESOLUTIONS.to_vec();
        if !resolutions.contains(&video.window_size) {
            resolutions.push(video.window_size);
        }
        let resolution_label = if video.fullscreen {
            "창 크기 (전체화면에서는 모니터 해상도)"
        } else {
            "창 크기"
        };
        column![
            labeled(
                resolution_label,
                pick_list(
                    resolutions,
                    Some(video.window_size),
                    Message::ResolutionSelected
                )
                .width(Length::Fill),
            ),
            checkbox(video.fullscreen)
                .label("전체화면 (보더리스)")
                .on_toggle(Message::FullscreenToggled),
            labeled(
                "화면 동기화",
                pick_list(
                    PresentModeSetting::ALL,
                    Some(video.present_mode),
                    Message::PresentModeSelected
                )
                .width(Length::Fill),
            ),
        ]
        .spacing(SPACING)
        .into()
    }

    fn audio_view(&self) -> Element<'_, Message> {
        let audio = &self.config.audio;
        let quantum_choices: Vec<QuantumChoice> = QUANTUM_FRAME_CHOICES
            .iter()
            .copied()
            .map(QuantumChoice)
            .collect();
        let device_row: Element<'_, Message> = match &self.devices {
            DeviceList::Loading => labeled("출력 장치", text("장치 목록을 읽는 중...")),
            DeviceList::Failed(error) => column![
                labeled("출력 장치", text("시스템 기본")),
                text(format!("장치 목록을 읽지 못함: {error}")).size(12),
            ]
            .spacing(SPACING)
            .into(),
            DeviceList::Ready(devices) => {
                let mut choices = vec![DeviceChoice::system_default()];
                choices.extend(devices.iter().cloned());
                let selected = match &audio.output_device {
                    None => DeviceChoice::system_default(),
                    Some(node_name) => choices
                        .iter()
                        .find(|choice| choice.node_name.as_ref() == Some(node_name))
                        .cloned()
                        .unwrap_or_else(|| DeviceChoice::disconnected(node_name)),
                };
                if !choices.contains(&selected) {
                    choices.push(selected.clone());
                }
                labeled(
                    "출력 장치",
                    pick_list(choices, Some(selected), Message::DeviceSelected).width(Length::Fill),
                )
            }
        };
        column![
            labeled(
                "버퍼 크기",
                pick_list(
                    quantum_choices,
                    Some(QuantumChoice(audio.quantum_frames)),
                    Message::QuantumSelected
                )
                .width(Length::Fill),
            ),
            device_row,
        ]
        .spacing(SPACING)
        .into()
    }
}

fn labeled<'a>(label: &str, control: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    row![
        text(label.to_owned()).width(LABEL_WIDTH),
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

async fn pick_folders() -> Vec<PathBuf> {
    rfd::AsyncFileDialog::new()
        .set_title("BMS 폴더 선택")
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
        let label = if skin.maker.is_empty() {
            skin.title.clone()
        } else {
            format!("{} — {}", skin.title, skin.maker)
        };
        Self { index, label }
    }
}

impl fmt::Display for SkinChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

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
struct QuantumChoice(u32);

impl fmt::Display for QuantumChoice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let duration_ms = f64::from(self.0) * 1000.0 / MIXER_SAMPLE_RATE_HZ;
        write!(f, "{} 프레임 ({duration_ms:.1} ms)", self.0)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
struct DeviceChoice {
    /// `None`이면 시스템 기본 장치다.
    node_name: Option<String>,
    label: String,
}

impl DeviceChoice {
    fn system_default() -> Self {
        Self {
            node_name: None,
            label: "시스템 기본".to_owned(),
        }
    }

    /// 설정에 있지만 지금 연결되지 않은 장치. 게임은 이 장치가 없으면 기본 장치로 출력한다.
    fn disconnected(node_name: &str) -> Self {
        Self {
            node_name: Some(node_name.to_owned()),
            label: format!("{node_name} (연결 안 됨)"),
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
    fn quantum_choice_shows_frames_and_milliseconds() {
        assert_eq!(QuantumChoice(128).to_string(), "128 프레임 (2.7 ms)");
        assert_eq!(QuantumChoice(1024).to_string(), "1024 프레임 (21.3 ms)");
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

    #[test]
    fn game_exe_is_next_to_launcher() {
        let path = game_exe_path(Path::new("/opt/prismic"));
        assert_eq!(
            path,
            PathBuf::from(format!(
                "/opt/prismic/prismic{}",
                std::env::consts::EXE_SUFFIX
            ))
        );
    }
}
