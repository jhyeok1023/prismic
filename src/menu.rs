//! 인자 없이 실행했을 때의 부팅(곡 스캔)·곡 선택 상태와, 스킨 없이 그리는 글자 화면.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;

use prismic_library::{ChartEntry, Difficulty, ScanResult, Song};
use prismic_record::BestRecords;
use prismic_render::{SpriteBlend, SpriteInstance, SpriteList};
use prismic_text::TextRenderer;

use crate::select_skin::{self, SelectView};

/// 스킨 없이 그리는 화면의 좌표계. 스킨이 있으면 스킨 해상도에 맞게 늘인다.
pub(crate) const SCREEN_SIZE_PX: [u32; 2] = [1280, 720];
pub(crate) const WHITE_PIXEL: [u8; 4] = [u8::MAX; 4];
/// 스킨 없는 곡 선택 세트의 이미지 순서. 아틀라스는 스트리밍 슬롯 0이라 이미지 뒤에 온다.
pub(crate) const WHITE_IMAGE: usize = 0;
pub(crate) const ATLAS_IMAGE: usize = 1;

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

/// 글자 화면(부팅, 스킨 없는 곡 선택, 스킨 없는 로딩)을 그리는 자리.
#[derive(Clone, Copy)]
pub(crate) struct Ui {
    /// `SCREEN_SIZE_PX` 좌표를 창 좌표계로 늘이는 비율.
    pub scale: f32,
    pub atlas_image: usize,
    /// 스킨이 있으면 흰 이미지를 올리지 않는다(스킨 없는 곡 선택 화면에서만 쓴다).
    pub white_image: Option<usize>,
}

impl Ui {
    fn px(self, value: f32) -> f32 {
        value * self.scale
    }

    fn text_px(self, size: u16) -> u16 {
        (f32::from(size) * self.scale).round() as u16
    }
}

pub(crate) enum State {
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

pub(crate) struct Boot {
    progress: mpsc::Receiver<BootProgress>,
    scan: Option<JoinHandle<ScanResult>>,
    /// 스캔이 끝났지만 화면 스킨을 기다리는 동안 들고 있는 결과.
    result: Option<ScanResult>,
    latest: Option<BootProgress>,
}

impl Boot {
    /// 창이 뜨는 동안에도 스캔이 진행되도록 바로 스레드를 띄운다.
    pub(crate) fn start(folders: Vec<PathBuf>) -> Self {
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
            result: None,
            latest: None,
        }
    }

    /// 진행 상황을 받고, 스캔이 끝났으면 결과를 받아 둔다.
    pub(crate) fn poll(&mut self) {
        while let Ok(progress) = self.progress.try_recv() {
            self.latest = Some(progress);
        }
        let Some(scan) = self.scan.take_if(|scan| scan.is_finished()) else {
            return;
        };
        self.result = Some(scan.join().unwrap_or_else(|_| {
            log::error!("song scan thread panicked");
            ScanResult::default()
        }));
    }

    pub(crate) fn is_scanned(&self) -> bool {
        self.result.is_some()
    }

    pub(crate) fn take_result(&mut self) -> Option<ScanResult> {
        self.result.take()
    }
}

fn progress_label(path: &Path) -> String {
    let file = path.file_name().unwrap_or_default().to_string_lossy();
    match path.parent().and_then(Path::file_name) {
        Some(folder) => format!("{}/{file}", folder.to_string_lossy()),
        None => file.into_owned(),
    }
}

pub(crate) struct Select {
    pub songs: Vec<Song>,
    song: usize,
    /// `songs[song].charts`의 인덱스.
    chart: usize,
    /// 곡을 옮겨도 같은 난이도를 고르게 기억해 둔다(IIDX 선곡 화면처럼).
    preferred: Difficulty,
    /// 스킨의 제목+부제, 아티스트+서브 아티스트. 고른 차트가 바뀔 때만 다시 만든다.
    full_title: String,
    full_artist: String,
}

impl Select {
    pub(crate) fn new(songs: Vec<Song>) -> Self {
        let mut select = Self {
            songs,
            song: 0,
            chart: 0,
            preferred: Difficulty::Hyper,
            full_title: String::new(),
            full_artist: String::new(),
        };
        select.pick_preferred_chart();
        select
    }

    /// (곡, 차트) 인덱스. 선택이 바뀌었는지 볼 때 쓴다.
    pub(crate) fn position(&self) -> (usize, usize) {
        (self.song, self.chart)
    }

    pub(crate) fn chart_entry(&self) -> Option<&ChartEntry> {
        self.songs.get(self.song)?.charts.get(self.chart)
    }

    /// 위·아래로 한 칸 옮겼을 때 고르게 될 차트. 곡이 하나뿐이면 비어 있다.
    pub(crate) fn neighbor_charts(&self) -> impl Iterator<Item = &ChartEntry> {
        let count = self.songs.len();
        // 곡이 둘이면 위·아래가 같은 곡이라 하나만 낸다.
        let neighbor_count = count.saturating_sub(1).min(2);
        let previous = (self.song + count.max(1) - 1) % count.max(1);
        let next = (self.song + 1) % count.max(1);
        [previous, next]
            .into_iter()
            .take(neighbor_count)
            .map(|index| {
                let song = &self.songs[index];
                &song.charts[select_skin::preferred_chart(song, self.preferred)]
            })
    }

    pub(crate) fn view<'a>(&'a self, best_records: &'a BestRecords) -> SelectView<'a> {
        SelectView {
            songs: &self.songs,
            song: self.song,
            chart: self.chart,
            preferred: self.preferred,
            full_title: &self.full_title,
            full_artist: &self.full_artist,
            best_records,
        }
    }

    pub(crate) fn move_song(&mut self, forward: bool) {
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

    pub(crate) fn move_chart(&mut self, forward: bool) {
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
        self.refresh_full_names();
    }

    fn refresh_full_names(&mut self) {
        let chart = self
            .songs
            .get(self.song)
            .and_then(|song| song.charts.get(self.chart));
        select_skin::write_full_names(chart, &mut self.full_title, &mut self.full_artist);
    }

    /// 기억한 난이도와 가장 가까운 차트를 고른다. 같으면 낮은 쪽이다.
    fn pick_preferred_chart(&mut self) {
        let Some(song) = self.songs.get(self.song) else {
            return;
        };
        self.chart = select_skin::preferred_chart(song, self.preferred);
        self.refresh_full_names();
    }
}

pub(crate) fn draw_boot(
    text: &mut TextRenderer,
    line: &mut String,
    ui: Ui,
    boot: &Boot,
    sprites: &mut SpriteList,
) {
    line.clear();
    match &boot.latest {
        _ if boot.is_scanned() => line.push_str("LOADING SKINS"),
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
    let screen = screen_size(ui);
    text.draw(
        line,
        [ui.px(MARGIN_X_PX), screen[1] - ui.px(MARGIN_X_PX)],
        ui.text_px(BOOT_TEXT_PX),
        screen[0] - ui.px(MARGIN_X_PX) * 2.0,
        TEXT_GRAY,
        ui.atlas_image,
        sprites,
    );
}

/// 스킨 없이 곡을 읽는 동안 보여주는 한 줄.
pub(crate) fn draw_loading(
    text: &mut TextRenderer,
    line: &mut String,
    ui: Ui,
    title: &str,
    sprites: &mut SpriteList,
) {
    line.clear();
    line.push_str("LOADING  ");
    line.push_str(title);
    let screen = screen_size(ui);
    text.draw(
        line,
        [ui.px(MARGIN_X_PX), screen[1] - ui.px(MARGIN_X_PX)],
        ui.text_px(BOOT_TEXT_PX),
        screen[0] - ui.px(MARGIN_X_PX) * 2.0,
        TEXT_GRAY,
        ui.atlas_image,
        sprites,
    );
}

fn screen_size(ui: Ui) -> [f32; 2] {
    SCREEN_SIZE_PX.map(|size| ui.px(size as f32))
}

pub(crate) fn draw_select(
    text: &mut TextRenderer,
    line: &mut String,
    ui: Ui,
    select: &Select,
    sprites: &mut SpriteList,
) {
    let screen_width = screen_size(ui)[0];
    let margin = ui.px(MARGIN_X_PX);
    let full_width = screen_width - margin * 2.0;
    let center_y = ui.px(LIST_CENTER_Y_PX);
    let row_height = ui.px(LIST_ROW_HEIGHT_PX);
    let list_px = ui.text_px(LIST_TEXT_PX);
    let artist_px = ui.text_px(ARTIST_TEXT_PX);
    text.draw(
        "SELECT MUSIC",
        [margin, ui.px(40.0)],
        ui.text_px(HEADER_TEXT_PX),
        full_width,
        TEXT_WHITE,
        ui.atlas_image,
        sprites,
    );
    if select.songs.is_empty() {
        text.draw(
            "No songs. Add BMS folders in the launcher.",
            [margin, center_y],
            list_px,
            full_width,
            TEXT_GRAY,
            ui.atlas_image,
            sprites,
        );
        return;
    }

    if let Some(white_image) = ui.white_image {
        sprites.push(
            white_image,
            SpriteBlend::Alpha,
            SpriteInstance {
                color: SELECTION_BAR,
                ..SpriteInstance::plain(
                    [
                        margin - ui.px(10.0),
                        center_y,
                        full_width + ui.px(20.0),
                        row_height,
                    ],
                    [0.0, 0.0, 1.0, 1.0],
                )
            },
        );
    }
    let first = select.song.saturating_sub(LIST_ROWS_AROUND);
    let last = (select.song + LIST_ROWS_AROUND).min(select.songs.len() - 1);
    for (index, song) in select.songs[first..=last].iter().enumerate() {
        let index = first + index;
        let row_offset = index as f32 - select.song as f32;
        let y = center_y + row_offset * row_height;
        let selected = index == select.song;
        let title_y = y + (row_height - text.line_height_px(list_px)) / 2.0;
        text.draw(
            &song.title,
            [margin, title_y],
            list_px,
            ui.px(LIST_TITLE_WIDTH_PX),
            if selected { TEXT_WHITE } else { TEXT_GRAY },
            ui.atlas_image,
            sprites,
        );
        if let Some(artist) = &song.artist {
            let artist_y = y + (row_height - text.line_height_px(artist_px)) / 2.0;
            text.draw(
                artist,
                [ui.px(LIST_ARTIST_X_PX), artist_y],
                artist_px,
                screen_width - margin - ui.px(LIST_ARTIST_X_PX),
                TEXT_DIM,
                ui.atlas_image,
                sprites,
            );
        }
    }

    let song = &select.songs[select.song];
    let mut x = margin;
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
            [x, ui.px(DIFFICULTY_Y_PX)],
            ui.text_px(DIFFICULTY_TEXT_PX),
            screen_width - margin - x,
            color,
            ui.atlas_image,
            sprites,
        ) + ui.px(DIFFICULTY_GAP_PX);
    }

    let chart = &song.charts[select.chart];
    line.clear();
    let _ = write!(line, "BPM {:.0}", chart.initial_bpm);
    if let Some(genre) = &chart.genre {
        let _ = write!(line, "   {genre}");
    }
    text.draw(
        line,
        [margin, ui.px(DETAIL_Y_PX)],
        ui.text_px(DETAIL_TEXT_PX),
        full_width,
        TEXT_GRAY,
        ui.atlas_image,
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
                    sub_artist: None,
                    genre: None,
                    play_level: None,
                    difficulty,
                    initial_bpm: 120.0,
                    stage_file: None,
                    banner: None,
                    preview: None,
                    sha256: [0; 32],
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
    fn neighbors_are_the_songs_above_and_below_without_repeats() {
        let neighbor_count = |song_count| {
            Select::new(vec![song(&[Difficulty::Hyper]); song_count])
                .neighbor_charts()
                .count()
        };
        assert_eq!(neighbor_count(0), 0);
        assert_eq!(neighbor_count(1), 0);
        assert_eq!(neighbor_count(2), 1);
        assert_eq!(neighbor_count(5), 2);

        use Difficulty::*;
        let select = Select::new(vec![
            song(&[Hyper]),
            song(&[Normal, Another]),
            song(&[Beginner, Hyper]),
        ]);
        let difficulties: Vec<_> = select
            .neighbor_charts()
            .map(|chart| chart.difficulty)
            .collect();
        assert_eq!(difficulties, vec![Hyper, Normal]);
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
