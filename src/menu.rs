//! 인자 없이 실행했을 때의 부팅(곡 스캔)·곡 선택 상태와, 스킨 없이 그리는 글자 화면.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::thread::JoinHandle;
use std::time::Instant;

use prismic_bms::Lane;
use prismic_library::{ChartEntry, Difficulty, ScanResult, Song};
use prismic_record::BestRecords;
use prismic_render::{NoteColumn, SpriteBlend, SpriteList, SpriteQuad};
use prismic_text::TextRenderer;
use sdl3::keyboard::Keycode;

use crate::result;
use crate::select_skin::{self, PlayTotals, SelectSettings, SelectView};
use crate::song_folder::{self, Folder, FolderEntry, FolderKind};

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

/// 곡 바를 누르고 있을 때: 처음 한 칸 움직인 뒤 LOW 동안 기다리고, 그 뒤로는 HIGH마다 한 칸씩 움직인다.
/// 움직일 때마다 바가 그 시간 동안 이웃 칸에서 미끄러져 온다. beatoraja `Config` 기본값이다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/Config.java
const SCROLL_DURATION_LOW_MS: i64 = 300;
const SCROLL_DURATION_HIGH_MS: i64 = 50;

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
    /// `config.bms.folders`. 곡 선택의 디스크 루트 폴더다.
    roots: Vec<PathBuf>,
}

impl Boot {
    /// 창이 뜨는 동안에도 스캔이 진행되도록 바로 스레드를 띄운다.
    pub(crate) fn start(folders: Vec<PathBuf>) -> Self {
        let roots = folders.clone();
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
            roots,
        }
    }

    pub(crate) fn roots(&self) -> &[PathBuf] {
        &self.roots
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
    /// 곡마다 들어 있는 디스크 폴더(`song_folder::disk_folders`)의 인덱스.
    song_disk_folders: Vec<Option<usize>>,
    folders: Vec<Folder>,
    /// 열린 폴더(`folders` 인덱스). `None`이면 최상위라 바는 `folders`다.
    open: Option<usize>,
    /// 열린 폴더의 곡 바.
    entries: Vec<FolderEntry>,
    /// 바 목록이 바뀔 때마다 1씩 늘린다. 같은 목록 안의 이동과 구분하는 데만 쓴다.
    list_id: u64,
    /// 지금 바 목록(`folders` 또는 `entries`)의 인덱스.
    cursor: usize,
    /// 곡 바를 골랐을 때 그 곡의 `Song::charts` 인덱스.
    chart: usize,
    /// 곡을 옮겨도 같은 난이도를 고르게 기억해 둔다(IIDX 선곡 화면처럼).
    preferred: Difficulty,
    /// 스킨의 제목+부제(폴더 바면 폴더 제목), 아티스트+서브 아티스트. 고른 바·차트가 바뀔 때만 다시 만든다.
    full_title: String,
    full_artist: String,
    /// 고른 차트의 노트 종류 분포. 고른 차트가 바뀔 때만 다시 채운다.
    note_columns: Vec<NoteColumn>,
    /// 누르고 있는 곡 이동 키. 참이면 다음 곡 쪽(아래)이다.
    held: Option<bool>,
    scroll: BarScroll,
    epoch: Instant,
    /// 스킨 누적 플레이 횟수. 기록이 바뀔 때만 다시 센다.
    play_totals: PlayTotals,
}

/// beatoraja `BarRenderer.input`의 키보드 곡 바 이동. 시각은 ms다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/BarRenderer.java
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct BarScroll {
    /// 지금 움직임이 끝나는 시각. 움직이지 않으면 `None`.
    end_ms: Option<i64>,
    /// 지금 움직임의 길이. 양수면 다음 곡 쪽이다.
    step_ms: i64,
    /// 키를 눌러 시작한 움직임이 이어지는 중이다.
    key_input: bool,
}

impl BarScroll {
    /// 한 프레임 진행한다. 움직일 칸 수(+1 = 다음 곡, −1 = 앞 곡, 0)를 돌려준다.
    pub(crate) fn update(&mut self, now_ms: i64, held_forward: Option<bool>) -> i32 {
        let mut moves = 0;
        match held_forward {
            Some(forward) => {
                let direction = if forward { 1 } else { -1 };
                if self.end_ms.is_none() {
                    self.key_input = true;
                    moves = direction;
                    self.end_ms = Some(now_ms + SCROLL_DURATION_LOW_MS);
                    self.step_ms = direction as i64 * SCROLL_DURATION_LOW_MS;
                }
                if self.key_input && self.end_ms.is_some_and(|end_ms| now_ms > end_ms) {
                    moves = direction;
                    self.end_ms = Some(now_ms + SCROLL_DURATION_HIGH_MS);
                    self.step_ms = direction as i64 * SCROLL_DURATION_HIGH_MS;
                }
            }
            None => self.key_input = false,
        }
        if !self.key_input && self.end_ms.is_some_and(|end_ms| now_ms > end_ms) {
            self.end_ms = None;
        }
        moves
    }

    /// `SelectSource::bar_scroll`: 남은 비율에 방향 부호를 붙인 값.
    pub(crate) fn remaining(&self, now_ms: i64) -> f32 {
        match self.end_ms {
            Some(end_ms) if end_ms > now_ms && self.step_ms != 0 => {
                (end_ms - now_ms) as f32 / self.step_ms as f32
            }
            _ => 0.0,
        }
    }
}

/// 곡 선택 위치: (열린 폴더, 바, 차트). 바뀌었는지 볼 때 쓴다.
pub(crate) type SelectPosition = (Option<usize>, usize, usize);

impl Select {
    /// `roots`는 `config.bms.folders`다. 처음에는 최상위 첫 폴더 바를 고른다.
    pub(crate) fn new(songs: Vec<Song>, roots: &[PathBuf], best_records: &BestRecords) -> Self {
        let (disk_folders, song_disk_folders) = song_folder::disk_folders(&songs, roots);
        let folders = song_folder::build_folders(&songs, &disk_folders);
        let mut select = Self {
            songs,
            song_disk_folders,
            folders,
            open: None,
            entries: Vec::new(),
            list_id: 0,
            cursor: 0,
            chart: 0,
            preferred: Difficulty::Hyper,
            full_title: String::new(),
            full_artist: String::new(),
            note_columns: Vec::new(),
            held: None,
            scroll: BarScroll::default(),
            epoch: Instant::now(),
            play_totals: PlayTotals::default(),
        };
        select.refresh_records(best_records);
        select
    }

    pub(crate) fn position(&self) -> SelectPosition {
        (self.open, self.cursor, self.chart)
    }

    pub(crate) fn is_folder_open(&self) -> bool {
        self.open.is_some()
    }

    fn bar_count(&self) -> usize {
        match self.open {
            Some(_) => self.entries.len(),
            None => self.folders.len(),
        }
    }

    fn selected_entry(&self) -> Option<&FolderEntry> {
        self.open?;
        self.entries.get(self.cursor)
    }

    /// 지금 고른 폴더 바. 곡 바를 골랐으면 `None`이다.
    fn selected_folder(&self) -> Option<&Folder> {
        match self.open {
            Some(_) => None,
            None => self.folders.get(self.cursor),
        }
    }

    /// 곡 바를 골랐을 때만 그 차트다.
    pub(crate) fn chart_entry(&self) -> Option<&ChartEntry> {
        let entry = self.selected_entry()?;
        self.songs.get(entry.song)?.charts.get(self.chart)
    }

    /// 위·아래로 한 칸 옮겼을 때 고르게 될 곡 바의 차트. 폴더 바는 내지 않는다.
    pub(crate) fn neighbor_charts(&self) -> impl Iterator<Item = &ChartEntry> {
        let count = match self.open {
            Some(_) => self.entries.len(),
            None => 0,
        };
        // 바가 둘이면 위·아래가 같은 바라 하나만 낸다.
        let neighbor_count = count.saturating_sub(1).min(2);
        let previous = (self.cursor + count.max(1) - 1) % count.max(1);
        let next = (self.cursor + 1) % count.max(1);
        [previous, next]
            .into_iter()
            .take(neighbor_count)
            .map(|index| {
                let entry = &self.entries[index];
                let song = &self.songs[entry.song];
                &song.charts[select_skin::preferred_chart(song, &entry.charts, self.preferred)]
            })
    }

    pub(crate) fn view<'a>(
        &'a self,
        best_records: &'a BestRecords,
        settings: SelectSettings,
    ) -> SelectView<'a> {
        SelectView {
            songs: &self.songs,
            folders: &self.folders,
            entries: self.open.map(|_| self.entries.as_slice()),
            cursor: self.cursor,
            chart: self.chart,
            preferred: self.preferred,
            full_title: &self.full_title,
            full_artist: &self.full_artist,
            best_records,
            note_columns: &self.note_columns,
            bar_scroll: self.scroll.remaining(self.now_ms()),
            list_id: self.list_id,
            directory: self
                .open
                .map_or("", |open| self.folders[open].title.as_str()),
            play_totals: self.play_totals,
            settings,
        }
    }

    fn now_ms(&self) -> i64 {
        i64::try_from(self.epoch.elapsed().as_millis()).unwrap_or(i64::MAX)
    }

    /// 곡 이동 키를 눌렀다. 누르고 있는 동안의 이동은 `tick`이 하므로 OS 키 반복은 아무것도 바꾸지 않는다.
    pub(crate) fn press_song_key(&mut self, forward: bool) {
        self.held = Some(forward);
    }

    /// 곡 이동 키를 뗐다.
    pub(crate) fn release_song_key(&mut self, forward: bool) {
        if self.held == Some(forward) {
            self.held = None;
        }
    }

    /// 곡 이동 키를 모두 뗀 것으로 본다(장면을 떠날 때).
    pub(crate) fn release_song_keys(&mut self) {
        self.held = None;
        self.scroll = BarScroll::default();
    }

    /// 누르고 있는 키로 바를 옮긴다. 매 프레임과 키를 누른 직후에 부른다.
    pub(crate) fn tick(&mut self) {
        let moves = self.scroll.update(self.now_ms(), self.held);
        if moves != 0 {
            self.move_song(moves > 0);
        }
    }

    pub(crate) fn move_song(&mut self, forward: bool) {
        let count = self.bar_count();
        if count == 0 {
            return;
        }
        self.cursor = if forward {
            (self.cursor + 1) % count
        } else {
            (self.cursor + count - 1) % count
        };
        self.pick_preferred_chart();
    }

    /// 지금 곡 바의 이 폴더에서 고를 수 있는 차트 사이에서 옮긴다.
    pub(crate) fn move_chart(&mut self, forward: bool) {
        let Some(entry) = self.selected_entry() else {
            return;
        };
        let position = entry
            .charts
            .iter()
            .position(|&chart| chart == self.chart)
            .unwrap_or(0);
        let next = if forward {
            (position + 1).min(entry.charts.len() - 1)
        } else {
            position.saturating_sub(1)
        };
        let chart = entry.charts[next];
        self.preferred = self.songs[entry.song].charts[chart].difficulty;
        self.chart = chart;
        self.refresh_selected_chart();
    }

    /// 고른 폴더 바를 연다. 최상위가 아니거나 폴더가 비어 있으면 아무것도 하지 않고 거짓이다.
    pub(crate) fn open_folder(&mut self, best_records: &BestRecords) -> bool {
        let Some(folder) = self.selected_folder() else {
            return false;
        };
        let kind = folder.kind;
        song_folder::write_entries(
            kind,
            &self.songs,
            &self.song_disk_folders,
            best_records,
            &mut self.entries,
        );
        if self.entries.is_empty() {
            return false;
        }
        self.open = Some(self.cursor);
        self.list_id += 1;
        self.cursor = 0;
        self.scroll = BarScroll::default();
        self.pick_preferred_chart();
        true
    }

    /// 열린 폴더를 닫고 그 폴더 바를 고른다(beatoraja `BarManager.close`). 최상위면 거짓이다.
    pub(crate) fn close_folder(&mut self) -> bool {
        let Some(folder) = self.open.take() else {
            return false;
        };
        self.cursor = folder;
        self.entries.clear();
        self.list_id += 1;
        self.scroll = BarScroll::default();
        self.refresh_selected_chart();
        true
    }

    /// 기록이 바뀌었다. 폴더 램프 수를 다시 세고, 램프 폴더가 열려 있으면 곡 바를 다시 만든다.
    pub(crate) fn refresh_records(&mut self, best_records: &BestRecords) {
        self.play_totals = PlayTotals::of(best_records);
        song_folder::refresh_lamp_counts(
            &mut self.folders,
            &self.songs,
            &self.song_disk_folders,
            best_records,
        );
        let Some(open) = self.open else {
            self.refresh_selected_chart();
            return;
        };
        let kind = self.folders[open].kind;
        if !matches!(kind, FolderKind::Lamp(_)) {
            return;
        }
        let song = self.selected_entry().map(|entry| entry.song);
        song_folder::write_entries(
            kind,
            &self.songs,
            &self.song_disk_folders,
            best_records,
            &mut self.entries,
        );
        self.list_id += 1;
        if self.entries.is_empty() {
            self.close_folder();
            return;
        }
        self.cursor = self
            .entries
            .iter()
            .position(|entry| Some(entry.song) == song)
            .unwrap_or(self.cursor.min(self.entries.len() - 1));
        let keeps_chart = Some(self.entries[self.cursor].song) == song
            && self.entries[self.cursor].charts.contains(&self.chart);
        if keeps_chart {
            self.refresh_selected_chart();
        } else {
            self.pick_preferred_chart();
        }
    }

    /// 텍스트 화면 목록의 바 하나: (제목, 아티스트). 곡 바면 그 바가 보여주는 차트의 값이다.
    fn bar_text(&self, index: usize) -> (&str, Option<&str>) {
        match self.open {
            Some(_) => {
                let entry = &self.entries[index];
                let song = &self.songs[entry.song];
                let chart = if index == self.cursor {
                    self.chart
                } else {
                    select_skin::preferred_chart(song, &entry.charts, self.preferred)
                };
                match song.charts.get(chart) {
                    Some(chart) => (&chart.title, chart.artist.as_deref()),
                    None => (&song.title, song.artist.as_deref()),
                }
            }
            None => (&self.folders[index].title, None),
        }
    }

    fn refresh_selected_chart(&mut self) {
        let (entry, folder) = match self.open {
            Some(_) => (self.entries.get(self.cursor), None),
            None => (None, self.folders.get(self.cursor)),
        };
        let chart = entry.and_then(|entry| self.songs.get(entry.song)?.charts.get(self.chart));
        select_skin::write_full_names(chart, &mut self.full_title, &mut self.full_artist);
        if let Some(folder) = folder {
            self.full_title.push_str(&folder.title);
        }
        self.note_columns.clear();
        if let Some(chart) = chart {
            self.note_columns.extend(
                chart
                    .details
                    .note_types_per_second
                    .iter()
                    .map(result::note_column),
            );
        }
    }

    /// 기억한 난이도와 가장 가까운 차트를 고른다. 같으면 낮은 쪽이다.
    fn pick_preferred_chart(&mut self) {
        if let Some(entry) = self.selected_entry() {
            self.chart = select_skin::preferred_chart(
                &self.songs[entry.song],
                &entry.charts,
                self.preferred,
            );
        } else {
            self.chart = 0;
        }
        self.refresh_selected_chart();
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
    line.clear();
    line.push_str("SELECT MUSIC");
    if let Some(folder) = select.open {
        let _ = write!(line, " / {}", select.folders[folder].title);
    }
    text.draw(
        line,
        [margin, ui.px(40.0)],
        ui.text_px(HEADER_TEXT_PX),
        full_width,
        TEXT_WHITE,
        ui.atlas_image,
        sprites,
    );
    let bar_count = select.bar_count();
    if select.songs.is_empty() || bar_count == 0 {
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
            SpriteQuad {
                color: SELECTION_BAR,
                ..SpriteQuad::plain(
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
    let first = select.cursor.saturating_sub(LIST_ROWS_AROUND);
    let last = (select.cursor + LIST_ROWS_AROUND).min(bar_count - 1);
    for index in first..=last {
        let (title, artist) = select.bar_text(index);
        let row_offset = index as f32 - select.cursor as f32;
        let y = center_y + row_offset * row_height;
        let selected = index == select.cursor;
        let title_y = y + (row_height - text.line_height_px(list_px)) / 2.0;
        text.draw(
            title,
            [margin, title_y],
            list_px,
            ui.px(LIST_TITLE_WIDTH_PX),
            if selected { TEXT_WHITE } else { TEXT_GRAY },
            ui.atlas_image,
            sprites,
        );
        if let Some(artist) = artist {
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

    let Some(entry) = select.selected_entry() else {
        return;
    };
    let song = &select.songs[entry.song];
    let mut x = margin;
    for &index in &entry.charts {
        let chart = &song.charts[index];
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

/// 곡 선택 옵션 패널. beatoraja `MusicSelectInputProcessor`처럼 START만 누르고 있으면 1, SELECT만이면 2,
/// 둘 다면 3번 패널이 열리고, 떼면 닫힌다.
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/select/MusicSelectInputProcessor.java
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub(crate) struct OptionPanel {
    start_held: bool,
    select_held: bool,
}

/// 옵션 패널 키. `[keys] panel_start`, `panel_select`다.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanelKey {
    Start,
    Select,
}

/// 패널이 열린 동안 건반으로 바꾸는 값.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum PanelAction {
    /// 참이면 `LaneOption::next`, 거짓이면 `previous`.
    LaneOption {
        forward: bool,
    },
    /// 다음 페이스메이커 타깃.
    NextTarget,
    ToggleBga,
    JudgeOffset {
        step_ms: i32,
    },
}

const JUDGE_OFFSET_STEP_MS: i32 = 1;

impl OptionPanel {
    pub(crate) fn set_held(&mut self, key: PanelKey, held: bool) {
        match key {
            PanelKey::Start => self.start_held = held,
            PanelKey::Select => self.select_held = held,
        }
    }

    /// 0이면 닫혀 있다.
    pub(crate) fn panel(self) -> usize {
        match (self.start_held, self.select_held) {
            (true, false) => 1,
            (false, true) => 2,
            (true, true) => 3,
            (false, false) => 0,
        }
    }

    /// 패널 1은 IIDX 옵션 화면처럼 SW1(흰 건반)이 배치 옵션을 아래(다음)로, SW2(검은 건반)가 위(이전)로 옮긴다.
    /// https://p.eagate.573.jp/game/2dx/31/howto/play/option.html
    /// 스크래치는 IIDX처럼(START를 누른 채 턴테이블) 페이스메이커 타깃을 고른다. 키보드 스크래치는 방향이 없어 다음으로만 순환한다.
    /// https://p.eagate.573.jp/game/2dx/31/howto/play/score_graph.html
    /// 패널 3은 1번 건반이 BGA 켬/끔, 3번·5번 건반이 판정 오프셋 −1ms·+1ms다(사용자 결정). 패널 2에 붙인 기능은 없다.
    pub(crate) fn action(self, lane: Lane) -> Option<PanelAction> {
        match (self.panel(), lane) {
            (1, Lane::Key1) => Some(PanelAction::LaneOption { forward: true }),
            (1, Lane::Key2) => Some(PanelAction::LaneOption { forward: false }),
            (1, Lane::Scratch) => Some(PanelAction::NextTarget),
            (3, Lane::Key1) => Some(PanelAction::ToggleBga),
            (3, Lane::Key3) => Some(PanelAction::JudgeOffset {
                step_ms: -JUDGE_OFFSET_STEP_MS,
            }),
            (3, Lane::Key5) => Some(PanelAction::JudgeOffset {
                step_ms: JUDGE_OFFSET_STEP_MS,
            }),
            _ => None,
        }
    }
}

/// 곡 선택은 플레이 입력(Wayland·X11)을 열지 않으므로, 플레이 키 배치를 SDL 키로 읽는다.
pub(crate) fn lane_of_key(bindings: &[prismic_input::KeyBinding], key: Keycode) -> Option<Lane> {
    bindings
        .iter()
        .find(|binding| Keycode::from_name(binding.key.sdl_name()) == Some(key))
        .map(|binding| binding.lane)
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
                    details: Default::default(),
                })
                .collect(),
        }
    }

    #[test]
    fn held_song_key_moves_once_then_repeats_after_the_low_duration() {
        let mut scroll = BarScroll::default();
        let held = Some(true);
        assert_eq!(scroll.update(0, held), 1);
        assert_eq!(scroll.remaining(0), 1.0);
        assert_eq!(scroll.remaining(150), 0.5);
        assert_eq!(scroll.update(300, held), 0);
        assert_eq!(scroll.update(301, held), 1);
        assert_eq!(scroll.remaining(326), 0.5);
        assert_eq!(scroll.update(351, held), 0);
        assert_eq!(scroll.update(352, held), 1);
        // 떼면 지금 움직임만 마치고 멈춘다.
        assert_eq!(scroll.update(360, None), 0);
        assert!(scroll.remaining(360) > 0.0);
        assert_eq!(scroll.update(500, None), 0);
        assert_eq!(scroll.remaining(500), 0.0);
        // 앞 곡 쪽은 음수다.
        assert_eq!(scroll.update(600, Some(false)), -1);
        assert_eq!(scroll.remaining(750), -0.5);
    }

    /// 루트 없이 만들면 최상위 첫 폴더가 ALL SONGS다. 그것을 연 곡 선택.
    fn opened(songs: Vec<Song>) -> Select {
        let records = BestRecords::new();
        let mut select = Select::new(songs, &[], &records);
        select.open_folder(&records);
        select
    }

    fn selected_song(select: &Select) -> Option<usize> {
        select.selected_entry().map(|entry| entry.song)
    }

    #[test]
    fn song_list_wraps_around() {
        let mut select = opened(vec![song(&[Difficulty::Hyper]); 3]);
        select.move_song(false);
        assert_eq!(selected_song(&select), Some(2));
        select.move_song(true);
        assert_eq!(selected_song(&select), Some(0));
    }

    #[test]
    fn neighbors_are_the_songs_above_and_below_without_repeats() {
        let neighbor_count = |song_count| {
            opened(vec![song(&[Difficulty::Hyper]); song_count])
                .neighbor_charts()
                .count()
        };
        assert_eq!(neighbor_count(0), 0);
        assert_eq!(neighbor_count(1), 0);
        assert_eq!(neighbor_count(2), 1);
        assert_eq!(neighbor_count(5), 2);

        use Difficulty::*;
        let select = opened(vec![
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
        let mut select = opened(vec![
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

    fn leveled(levels: &[(Difficulty, u8)], id: u8) -> Song {
        let mut song = song(&levels.iter().map(|(d, _)| *d).collect::<Vec<_>>());
        for (index, chart) in song.charts.iter_mut().enumerate() {
            chart.play_level = Some(levels[index].1);
            chart.sha256 = [id * 10 + index as u8; 32];
        }
        song
    }

    fn folder_index(select: &Select, title: &str) -> usize {
        select
            .folders
            .iter()
            .position(|folder| folder.title == title)
            .unwrap()
    }

    #[test]
    fn closing_a_folder_returns_to_its_bar_and_top_level_has_no_chart() {
        use Difficulty::*;
        let records = BestRecords::new();
        let mut select = Select::new(
            vec![leveled(&[(Hyper, 7)], 1), leveled(&[(Another, 12)], 2)],
            &[],
            &records,
        );
        assert!(!select.is_folder_open());
        assert!(select.chart_entry().is_none());
        assert_eq!(select.full_title, "ALL SONGS");
        let level_12 = folder_index(&select, "LEVEL 12");
        while select.cursor != level_12 {
            select.move_song(true);
        }
        let top_list_id = select.list_id;
        assert!(select.open_folder(&records));
        let folder_list_id = select.list_id;
        assert_ne!(folder_list_id, top_list_id);
        assert_eq!(selected_song(&select), Some(1));
        assert!(select.position() != (None, level_12, 0));
        assert!(!select.open_folder(&records));
        assert_eq!(select.list_id, folder_list_id);
        assert!(select.close_folder());
        assert_ne!(select.list_id, folder_list_id);
        assert_eq!(select.position(), (None, level_12, 0));
        assert!(!select.close_folder());
        // 비어 있는 램프 폴더는 열리지 않는다.
        let full_combo = folder_index(&select, "FULL COMBO");
        while select.cursor != full_combo {
            select.move_song(true);
        }
        assert!(!select.open_folder(&records));
        assert!(!select.is_folder_open());
    }

    #[test]
    fn level_folder_moves_only_between_its_charts() {
        use Difficulty::*;
        let records = BestRecords::new();
        let mut select = Select::new(
            vec![leveled(&[(Normal, 7), (Hyper, 9), (Another, 7)], 1)],
            &[],
            &records,
        );
        let level_7 = folder_index(&select, "LEVEL 7");
        while select.cursor != level_7 {
            select.move_song(true);
        }
        select.open_folder(&records);
        // HYPER(9)는 고를 수 없어 가장 가까운 NORMAL(같으면 낮은 쪽)을 고른다.
        assert_eq!(select.chart, 0);
        select.move_chart(true);
        assert_eq!(select.chart, 2);
        select.move_chart(true);
        assert_eq!(select.chart, 2);
        select.move_chart(false);
        assert_eq!(select.chart, 0);
    }

    #[test]
    fn records_refresh_rebuilds_an_open_lamp_folder() {
        use Difficulty::*;
        let mut records = BestRecords::new();
        let mut select = Select::new(
            vec![leveled(&[(Hyper, 7)], 1), leveled(&[(Hyper, 8)], 2)],
            &[],
            &records,
        );
        let no_play = folder_index(&select, "NO PLAY");
        while select.cursor != no_play {
            select.move_song(true);
        }
        select.open_folder(&records);
        select.move_song(true);
        assert_eq!(selected_song(&select), Some(1));
        let cleared = prismic_record::BestRecord {
            lamp: prismic_record::ClearLamp::Clear,
            ex_score: 0,
            ex_score_counts: Default::default(),
            max_combo: 0,
            note_count: 0,
            miss_count: None,
            play_count: 1,
            clear_count: 1,
        };
        // 고르지 않은 곡이 빠지면 고른 곡에 커서가 남는다.
        records.insert([10; 32], cleared);
        let list_id = select.list_id;
        select.refresh_records(&records);
        assert_ne!(select.list_id, list_id);
        assert_eq!(select.entries.len(), 1);
        assert_eq!(selected_song(&select), Some(1));
        // 폴더가 비면 닫고 그 폴더 바로 돌아간다.
        records.insert([20; 32], cleared);
        select.refresh_records(&records);
        assert_eq!(select.position(), (None, no_play, 0));
        let clear = folder_index(&select, "CLEAR");
        assert_eq!(select.folders[clear].lamp_counts[3], 2);
    }

    #[test]
    fn option_panel_opens_by_held_keys_and_maps_lanes() {
        let mut panel = OptionPanel::default();
        assert_eq!(panel.panel(), 0);
        assert_eq!(panel.action(Lane::Key2), None);
        panel.set_held(PanelKey::Start, true);
        assert_eq!(panel.panel(), 1);
        assert_eq!(
            panel.action(Lane::Key1),
            Some(PanelAction::LaneOption { forward: true })
        );
        assert_eq!(
            panel.action(Lane::Key2),
            Some(PanelAction::LaneOption { forward: false })
        );
        assert_eq!(panel.action(Lane::Key3), None);
        assert_eq!(panel.action(Lane::Key7), None);
        assert_eq!(panel.action(Lane::Scratch), Some(PanelAction::NextTarget));
        panel.set_held(PanelKey::Select, true);
        assert_eq!(panel.panel(), 3);
        assert_eq!(panel.action(Lane::Key1), Some(PanelAction::ToggleBga));
        assert_eq!(
            panel.action(Lane::Key3),
            Some(PanelAction::JudgeOffset { step_ms: -1 })
        );
        assert_eq!(
            panel.action(Lane::Key5),
            Some(PanelAction::JudgeOffset { step_ms: 1 })
        );
        panel.set_held(PanelKey::Start, false);
        assert_eq!(panel.panel(), 2);
        assert_eq!(panel.action(Lane::Key1), None);
        panel.set_held(PanelKey::Select, false);
        assert_eq!(panel.panel(), 0);
    }

    #[test]
    fn select_lanes_follow_the_default_play_keys() {
        let bindings = prismic_input::DEFAULT_KEYBOARD_BINDINGS;
        assert_eq!(lane_of_key(bindings, Keycode::LShift), Some(Lane::Scratch));
        assert_eq!(lane_of_key(bindings, Keycode::Space), Some(Lane::Key4));
        assert_eq!(lane_of_key(bindings, Keycode::L), Some(Lane::Key7));
        assert_eq!(lane_of_key(bindings, Keycode::Tab), None);
    }

    #[test]
    fn default_config_keys_match_the_default_bindings() {
        let keys = prismic_config::KeysConfig::default();
        let bindings = prismic_input::bindings_from_names(keys.lane_names());
        assert_eq!(bindings, prismic_input::DEFAULT_KEYBOARD_BINDINGS);
        assert_eq!(
            prismic_input::Key::from_name(&keys.panel_start),
            Some(prismic_input::Key::Tab)
        );
    }
}
