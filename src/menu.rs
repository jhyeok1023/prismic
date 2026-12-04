//! 인자 없이 실행했을 때의 부팅(곡 스캔) 화면과 곡 선택 화면.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::sync::mpsc;
use std::thread::JoinHandle;

use prismic_config::Config;
use prismic_gpu::{ImageRgba8, TextureUploader};
use prismic_library::{Difficulty, ScanResult, Song};
use prismic_render::{SpriteBlend, SpriteInstance, SpriteList};
use prismic_text::{ATLAS_SIZE_PX, TextRenderer};
use sdl3::keyboard::Keycode;

use crate::window::{Scene, SceneAssets, WindowSettings};

const SCREEN_SIZE_PX: [u32; 2] = [1280, 720];
const WHITE_PIXEL: [u8; 4] = [u8::MAX; 4];
/// `SceneAssets::images` 순서. 아틀라스는 스트리밍 슬롯 0이라 이미지 뒤에 온다.
const WHITE_IMAGE: usize = 0;
const ATLAS_SLOT: usize = 0;
const ATLAS_IMAGE: usize = 1;
/// 글자 하나가 스프라이트 하나다. 한 화면에 그리는 글자 수보다 넉넉하게 둔다.
const SPRITE_CAPACITY: usize = 8192;

const MARGIN_X_PX: f32 = 60.0;
const BOOT_TEXT_PX: u16 = 22;
const HEADER_TEXT_PX: u16 = 28;
const LIST_TEXT_PX: u16 = 26;
const ARTIST_TEXT_PX: u16 = 18;
const DIFFICULTY_TEXT_PX: u16 = 24;
const DETAIL_TEXT_PX: u16 = 20;
const LIST_CENTER_Y_PX: f32 = 300.0;
const LIST_ROW_HEIGHT_PX: f32 = 40.0;
/// 선택한 곡 위아래로 보여주는 곡 수.
const LIST_ROWS_AROUND: usize = 6;
const LIST_TITLE_WIDTH_PX: f32 = 760.0;
const LIST_ARTIST_X_PX: f32 = 860.0;
const DIFFICULTY_Y_PX: f32 = 590.0;
const DIFFICULTY_GAP_PX: f32 = 36.0;
const DETAIL_Y_PX: f32 = 640.0;

const TEXT_WHITE: [f32; 4] = [1.0, 1.0, 1.0, 1.0];
const TEXT_GRAY: [f32; 4] = [0.6, 0.6, 0.6, 1.0];
const TEXT_DIM: [f32; 4] = [0.4, 0.4, 0.4, 1.0];
const SELECTION_BAR: [f32; 4] = [1.0, 1.0, 1.0, 0.15];
/// 고르지 않은 난이도는 이 비율로 어둡게 그린다.
const UNSELECTED_DIFFICULTY_ALPHA: f32 = 0.35;

/// 폰트를 찾고 스캔 스레드를 띄운 뒤 창을 연다.
pub(crate) fn run(config: &Config, window_settings: WindowSettings) -> ExitCode {
    let Some(font) = prismic_text::find_cjk_font() else {
        log::error!("no system font with Japanese and Korean glyphs was found");
        return ExitCode::FAILURE;
    };
    let text = match TextRenderer::load(&font) {
        Ok(text) => text,
        Err(error) => {
            log::error!("{}: {error}", font.path.display());
            return ExitCode::FAILURE;
        }
    };
    log::info!("font: {} #{}", font.path.display(), font.collection_index);

    let mut scene = MenuScene {
        text,
        state: State::Boot(Boot::start(config.bms.folders.clone())),
        line: String::new(),
        quit: false,
    };
    let assets = SceneAssets {
        images: vec![Some(ImageRgba8 {
            width: 1,
            height: 1,
            rgba: &WHITE_PIXEL,
        })],
        streaming_sizes_px: vec![[ATLAS_SIZE_PX, ATLAS_SIZE_PX]],
        coordinate_size_px: SCREEN_SIZE_PX,
    };
    if let Err(error) = crate::window::run(&assets, window_settings, SPRITE_CAPACITY, &mut scene) {
        log::error!("window: {error}");
        return ExitCode::FAILURE;
    }
    ExitCode::SUCCESS
}

struct MenuScene {
    text: TextRenderer,
    state: State,
    /// 매 프레임 글을 만들 때 재사용하는 버퍼.
    line: String,
    quit: bool,
}

enum State {
    Boot(Boot),
    Select(Select),
}

/// 스캔 스레드가 다음에 읽을 차트.
struct BootProgress {
    index: usize,
    total: usize,
    /// `곡 폴더/파일 이름`. 곡 폴더 이름이 보통 곡 이름이다.
    label: String,
}

struct Boot {
    progress: mpsc::Receiver<BootProgress>,
    scan: Option<JoinHandle<ScanResult>>,
    latest: Option<BootProgress>,
}

impl Boot {
    /// 창이 뜨는 동안에도 스캔이 진행되도록 바로 스레드를 띄운다.
    fn start(folders: Vec<PathBuf>) -> Self {
        let (sender, progress) = mpsc::channel();
        let scan = std::thread::spawn(move || {
            let paths = prismic_library::collect_chart_paths(&folders);
            prismic_library::scan(&paths, |progress| {
                // 창이 먼저 닫혀 수신자가 없어도 스캔은 곧 프로세스와 함께 끝난다.
                let _ = sender.send(BootProgress {
                    index: progress.index,
                    total: progress.total,
                    label: progress_label(progress.path),
                });
            })
        });
        Self {
            progress,
            scan: Some(scan),
            latest: None,
        }
    }

    /// 스캔이 끝났으면 결과를 돌려준다.
    fn poll(&mut self) -> Option<ScanResult> {
        while let Ok(progress) = self.progress.try_recv() {
            self.latest = Some(progress);
        }
        if !self.scan.as_ref()?.is_finished() {
            return None;
        }
        match self.scan.take()?.join() {
            Ok(result) => Some(result),
            Err(_) => {
                log::error!("song scan thread panicked");
                Some(ScanResult::default())
            }
        }
    }
}

fn progress_label(path: &Path) -> String {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    match path.parent().and_then(Path::file_name) {
        Some(folder) => format!("{}/{file}", folder.to_string_lossy()),
        None => file.into_owned(),
    }
}

struct Select {
    songs: Vec<Song>,
    song: usize,
    /// `songs[song].charts`의 인덱스.
    chart: usize,
    /// 곡을 옮겨도 같은 난이도를 고르게 기억해 둔다(IIDX 선곡 화면처럼).
    preferred: Difficulty,
}

impl Select {
    fn new(songs: Vec<Song>) -> Self {
        let mut select = Self {
            songs,
            song: 0,
            chart: 0,
            preferred: Difficulty::Hyper,
        };
        select.pick_preferred_chart();
        select
    }

    fn move_song(&mut self, forward: bool) {
        let count = self.songs.len();
        if count == 0 {
            return;
        }
        self.song = if forward {
            (self.song + 1) % count
        } else {
            (self.song + count - 1) % count
        };
        self.pick_preferred_chart();
    }

    fn move_chart(&mut self, forward: bool) {
        let Some(song) = self.songs.get(self.song) else {
            return;
        };
        let next = if forward {
            (self.chart + 1).min(song.charts.len() - 1)
        } else {
            self.chart.saturating_sub(1)
        };
        self.chart = next;
        self.preferred = song.charts[next].difficulty;
    }

    /// 기억한 난이도와 가장 가까운 차트를 고른다. 같으면 낮은 쪽이다.
    fn pick_preferred_chart(&mut self) {
        let Some(song) = self.songs.get(self.song) else {
            return;
        };
        let preferred = self.preferred as i32;
        self.chart = song
            .charts
            .iter()
            .enumerate()
            .min_by_key(|(_, chart)| (chart.difficulty as i32 - preferred).abs())
            .map_or(0, |(index, _)| index);
    }
}

impl Scene for MenuScene {
    fn is_running(&mut self) -> bool {
        if let State::Boot(boot) = &mut self.state
            && let Some(result) = boot.poll()
        {
            let chart_count = result.charts.len();
            let songs = prismic_library::group_into_songs(result.charts);
            println!(
                "library: {} songs, {chart_count} charts, {} skipped",
                songs.len(),
                result.skipped
            );
            self.state = State::Select(Select::new(songs));
        }
        !self.quit
    }

    fn draw(&mut self, sprites: &mut SpriteList, uploader: &mut TextureUploader<'_>) {
        let Self {
            text, state, line, ..
        } = self;
        match state {
            State::Boot(boot) => draw_boot(text, line, boot, sprites),
            State::Select(select) => draw_select(text, line, select, sprites),
        }
        if let Some(rgba) = text.take_atlas_update() {
            uploader.upload(ATLAS_SLOT, rgba);
        }
    }

    fn on_key_down(&mut self, key: Keycode) {
        if key == Keycode::Escape {
            self.quit = true;
            return;
        }
        let State::Select(select) = &mut self.state else {
            return;
        };
        match key {
            Keycode::Up => select.move_song(false),
            Keycode::Down => select.move_song(true),
            Keycode::Left => select.move_chart(false),
            Keycode::Right => select.move_chart(true),
            _ => {}
        }
    }
}

fn screen_width_px() -> f32 {
    SCREEN_SIZE_PX[0] as f32
}

fn draw_boot(text: &mut TextRenderer, line: &mut String, boot: &Boot, sprites: &mut SpriteList) {
    line.clear();
    match &boot.latest {
        Some(progress) => {
            let _ = write!(
                line,
                "LOADING  {} / {}   {}",
                progress.index + 1,
                progress.total,
                progress.label
            );
        }
        None => line.push_str("LOADING"),
    }
    let y = SCREEN_SIZE_PX[1] as f32 - MARGIN_X_PX;
    text.draw(
        line,
        [MARGIN_X_PX, y],
        BOOT_TEXT_PX,
        screen_width_px() - MARGIN_X_PX * 2.0,
        TEXT_GRAY,
        ATLAS_IMAGE,
        sprites,
    );
}

fn draw_select(
    text: &mut TextRenderer,
    line: &mut String,
    select: &Select,
    sprites: &mut SpriteList,
) {
    let full_width = screen_width_px() - MARGIN_X_PX * 2.0;
    text.draw(
        "SELECT MUSIC",
        [MARGIN_X_PX, 40.0],
        HEADER_TEXT_PX,
        full_width,
        TEXT_WHITE,
        ATLAS_IMAGE,
        sprites,
    );
    if select.songs.is_empty() {
        text.draw(
            "No songs. Add BMS folders in the launcher.",
            [MARGIN_X_PX, LIST_CENTER_Y_PX],
            LIST_TEXT_PX,
            full_width,
            TEXT_GRAY,
            ATLAS_IMAGE,
            sprites,
        );
        return;
    }

    sprites.push(
        WHITE_IMAGE,
        SpriteBlend::Alpha,
        SpriteInstance {
            color: SELECTION_BAR,
            ..SpriteInstance::plain(
                [
                    MARGIN_X_PX - 10.0,
                    LIST_CENTER_Y_PX,
                    full_width + 20.0,
                    LIST_ROW_HEIGHT_PX,
                ],
                [0.0, 0.0, 1.0, 1.0],
            )
        },
    );
    let first = select.song.saturating_sub(LIST_ROWS_AROUND);
    let last = (select.song + LIST_ROWS_AROUND).min(select.songs.len() - 1);
    for (index, song) in select.songs[first..=last].iter().enumerate() {
        let index = first + index;
        let row_offset = index as f32 - select.song as f32;
        let y = LIST_CENTER_Y_PX + row_offset * LIST_ROW_HEIGHT_PX;
        let selected = index == select.song;
        let title_y = y + (LIST_ROW_HEIGHT_PX - text.line_height_px(LIST_TEXT_PX)) / 2.0;
        text.draw(
            &song.title,
            [MARGIN_X_PX, title_y],
            LIST_TEXT_PX,
            LIST_TITLE_WIDTH_PX,
            if selected { TEXT_WHITE } else { TEXT_GRAY },
            ATLAS_IMAGE,
            sprites,
        );
        if let Some(artist) = &song.artist {
            let artist_y = y + (LIST_ROW_HEIGHT_PX - text.line_height_px(ARTIST_TEXT_PX)) / 2.0;
            text.draw(
                artist,
                [LIST_ARTIST_X_PX, artist_y],
                ARTIST_TEXT_PX,
                screen_width_px() - MARGIN_X_PX - LIST_ARTIST_X_PX,
                TEXT_DIM,
                ATLAS_IMAGE,
                sprites,
            );
        }
    }

    let song = &select.songs[select.song];
    let mut x = MARGIN_X_PX;
    for (index, chart) in song.charts.iter().enumerate() {
        line.clear();
        line.push_str(chart.difficulty.label());
        if let Some(level) = chart.play_level {
            let _ = write!(line, " {level}");
        }
        let mut color = difficulty_color(chart.difficulty);
        if index != select.chart {
            color[3] = UNSELECTED_DIFFICULTY_ALPHA;
        }
        x += text.draw(
            line,
            [x, DIFFICULTY_Y_PX],
            DIFFICULTY_TEXT_PX,
            screen_width_px() - MARGIN_X_PX - x,
            color,
            ATLAS_IMAGE,
            sprites,
        ) + DIFFICULTY_GAP_PX;
    }

    let chart = &song.charts[select.chart];
    line.clear();
    let _ = write!(line, "BPM {:.0}", chart.initial_bpm);
    if let Some(genre) = &chart.genre {
        let _ = write!(line, "   {genre}");
    }
    text.draw(
        line,
        [MARGIN_X_PX, DETAIL_Y_PX],
        DETAIL_TEXT_PX,
        full_width,
        TEXT_GRAY,
        ATLAS_IMAGE,
        sprites,
    );
}

/// 선곡 화면의 난이도 색. IIDX 관례(초록·파랑·노랑·빨강·보라)를 흉내만 낸 표시용 값이다.
fn difficulty_color(difficulty: Difficulty) -> [f32; 4] {
    match difficulty {
        Difficulty::Beginner => [0.4, 0.9, 0.4, 1.0],
        Difficulty::Normal => [0.4, 0.7, 1.0, 1.0],
        Difficulty::Hyper => [1.0, 0.85, 0.3, 1.0],
        Difficulty::Another => [1.0, 0.35, 0.35, 1.0],
        Difficulty::Leggendaria => [0.8, 0.45, 1.0, 1.0],
        Difficulty::Unknown => [0.8, 0.8, 0.8, 1.0],
    }
}

#[cfg(test)]
mod tests {
    use prismic_library::ChartEntry;

    use super::*;

    fn song(difficulties: &[Difficulty]) -> Song {
        Song {
            folder: PathBuf::new(),
            title: String::new(),
            artist: None,
            charts: difficulties
                .iter()
                .map(|&difficulty| ChartEntry {
                    path: PathBuf::new(),
                    title: String::new(),
                    subtitle: None,
                    artist: None,
                    genre: None,
                    play_level: None,
                    difficulty,
                    initial_bpm: 120.0,
                })
                .collect(),
        }
    }

    #[test]
    fn song_list_wraps_around() {
        let mut select = Select::new(vec![song(&[Difficulty::Hyper]); 3]);
        select.move_song(false);
        assert_eq!(select.song, 2);
        select.move_song(true);
        assert_eq!(select.song, 0);
    }

    #[test]
    fn keeps_the_closest_difficulty_when_changing_songs() {
        use Difficulty::*;
        let mut select = Select::new(vec![
            song(&[Normal, Hyper, Another]),
            song(&[Beginner, Normal]),
            song(&[Hyper, Another, Leggendaria]),
        ]);
        assert_eq!(select.chart, 1);
        select.move_chart(true);
        assert_eq!(select.preferred, Another);
        select.move_song(true);
        assert_eq!(select.songs[1].charts[select.chart].difficulty, Normal);
        select.move_song(true);
        assert_eq!(select.songs[2].charts[select.chart].difficulty, Another);
        select.move_chart(true);
        select.move_chart(true);
        assert_eq!(select.chart, 2);
    }
}
