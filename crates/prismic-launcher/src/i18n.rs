//! 런처 UI 문구. 문구마다 네 언어를 한곳에 나란히 두어 번역 누락을 컴파일러가 잡게 한다.
//!
//! 용어는 CLAUDE.md의 용어표를 따른다. 판정 오프셋·디스플레이 오프셋·키음·차트는 언어마다 한 가지 이름만 쓴다.

use std::path::Path;

use prismic_config::Language;

pub(crate) const LANGUAGE_NAMES: [(Language, &str); 4] = [
    (Language::Korean, "한국어"),
    (Language::English, "English"),
    (Language::Japanese, "日本語"),
    (Language::SimplifiedChinese, "简体中文"),
];

fn pick(
    language: Language,
    ko: &'static str,
    en: &'static str,
    ja: &'static str,
    zh: &'static str,
) -> &'static str {
    match language {
        Language::Korean => ko,
        Language::English => en,
        Language::Japanese => ja,
        Language::SimplifiedChinese => zh,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum Text {
    TabSkin,
    TabBms,
    TabVideo,
    TabAudio,
    TabPlay,
    TabKeys,
    TabEtc,
    ScreenPlay,
    ScreenSelect,
    ScreenDecide,
    ScreenResult,
    Save,
    Launch,
    Scanning,
    Theme,
    SelectTheme,
    SelectSkin,
    NoSkinForScreen,
    SkinResolution,
    SkinResolutionAuto,
    NoFilesToChoose,
    AddFolder,
    Remove,
    NoFolders,
    PickFolderTitle,
    WindowSize,
    WindowSizeFullscreen,
    Fullscreen,
    PresentMode,
    MaxFps,
    Unlimited,
    Xwayland,
    OutputDevice,
    ReadingDevices,
    SystemDefault,
    BufferSize,
    KeyScratch1,
    KeyScratch2,
    KeyStart,
    KeySelect,
    KeyCapturing,
    KeysHelp,
    KeysReset,
    UnsupportedKey,
    GreenNumber,
    GreenHelp,
    SuddenPlus,
    SuddenWhite,
    LiftWhite,
    WhiteHelp,
    JudgeOffset,
    DisplayOffset,
    OffsetHelp,
    Autoplay,
    Bga,
    DiscordRichPresence,
    SkinPipeline,
    SkinPipelineLegacy,
    SkinPipelineNative,
    Launched,
    NoExePath,
}

pub(crate) fn tr(language: Language, text: Text) -> &'static str {
    use Text::*;
    let l = language;
    match text {
        TabSkin => pick(l, "스킨", "Skin", "スキン", "皮肤"),
        TabBms => pick(l, "BMS 폴더", "BMS folders", "BMSフォルダ", "BMS 文件夹"),
        TabVideo => pick(l, "영상", "Video", "映像", "视频"),
        TabAudio => pick(l, "오디오", "Audio", "オーディオ", "音频"),
        TabPlay => pick(l, "플레이", "Play", "プレイ", "游玩"),
        TabKeys => pick(l, "키 설정", "Keys", "キー設定", "按键设置"),
        TabEtc => pick(l, "기타", "Other", "その他", "其他"),
        ScreenPlay => pick(l, "플레이", "Play", "プレイ", "游玩"),
        ScreenSelect => pick(l, "곡 선택", "Song select", "選曲", "选曲"),
        ScreenDecide => pick(
            l,
            "곡 결정 (로딩)",
            "Song decide (loading)",
            "曲決定（ロード）",
            "曲目确认（载入）",
        ),
        ScreenResult => pick(l, "결과", "Result", "リザルト", "结果"),
        Save => pick(l, "저장", "Save", "保存", "保存"),
        Launch => pick(l, "실행", "Launch", "起動", "启动"),
        Scanning => pick(
            l,
            "스킨 폴더를 읽는 중...",
            "Reading the skin folder...",
            "スキンフォルダを読み込み中...",
            "正在读取皮肤文件夹...",
        ),
        Theme => pick(
            l,
            "테마(모든 화면에 적용)",
            "Theme (applies to all screens)",
            "テーマ(全画面に適用)",
            "主题(应用于所有画面)",
        ),
        SelectTheme => pick(l, "테마 선택", "Select a theme", "テーマを選択", "选择主题"),
        SelectSkin => pick(l, "스킨 선택", "Select a skin", "スキンを選択", "选择皮肤"),
        NoSkinForScreen => pick(
            l,
            "이 화면의 스킨이 없습니다",
            "No skins for this screen",
            "この画面のスキンがありません",
            "没有此画面的皮肤",
        ),
        SkinResolution => pick(l, "해상도", "Resolution", "解像度", "分辨率"),
        SkinResolutionAuto => pick(
            l,
            "스킨 설정 따름",
            "Follow skin",
            "スキンの設定に従う",
            "跟随皮肤",
        ),
        NoFilesToChoose => pick(
            l,
            "선택할 파일이 없습니다",
            "No files to choose from",
            "選択できるファイルがありません",
            "没有可选择的文件",
        ),
        AddFolder => pick(
            l,
            "폴더 추가",
            "Add folders",
            "フォルダを追加",
            "添加文件夹",
        ),
        Remove => pick(l, "제거", "Remove", "削除", "移除"),
        NoFolders => pick(
            l,
            "추가한 폴더가 없습니다. '폴더 추가'에서 여러 폴더를 한 번에 고를 수 있습니다.",
            "No folders added. You can pick several folders at once with \"Add folders\".",
            "追加したフォルダがありません。「フォルダを追加」で複数のフォルダをまとめて選択できます。",
            "尚未添加文件夹。可在“添加文件夹”中一次选择多个文件夹。",
        ),
        PickFolderTitle => pick(
            l,
            "BMS 폴더 선택",
            "Select BMS folders",
            "BMSフォルダを選択",
            "选择 BMS 文件夹",
        ),
        WindowSize => pick(l, "창 크기", "Window size", "ウィンドウサイズ", "窗口大小"),
        WindowSizeFullscreen => pick(
            l,
            "창 크기 (전체화면에서는 모니터 해상도)",
            "Window size (monitor resolution in fullscreen)",
            "ウィンドウサイズ（フルスクリーンではモニターの解像度）",
            "窗口大小（全屏时为显示器分辨率）",
        ),
        Fullscreen => pick(
            l,
            "전체화면 (보더리스)",
            "Fullscreen (borderless)",
            "フルスクリーン（ボーダーレス）",
            "全屏（无边框）",
        ),
        PresentMode => pick(
            l,
            "화면 동기화 방식",
            "Present mode",
            "画面同期方式",
            "画面同步方式",
        ),
        MaxFps => pick(l, "최대 FPS", "Max FPS", "最大FPS", "最大 FPS"),
        Unlimited => pick(l, "제한 없음", "Unlimited", "無制限", "不限制"),
        Xwayland => pick(
            l,
            "XWayland로 실행 (화면 공유 중 VSYNC가 20fps로 제한될 때 사용)",
            "Run with XWayland (use when VSYNC drops to 20fps during screen sharing)",
            "XWaylandで実行（画面共有中にVSYNCが20fpsに制限される場合に使用）",
            "使用 XWayland 运行（屏幕共享时 VSYNC 被限制为 20fps 时使用）",
        ),
        OutputDevice => pick(l, "출력 장치", "Output device", "出力デバイス", "输出设备"),
        ReadingDevices => pick(
            l,
            "장치 목록을 읽는 중...",
            "Reading the device list...",
            "デバイス一覧を読み込み中...",
            "正在读取设备列表...",
        ),
        SystemDefault => pick(
            l,
            "시스템 기본",
            "System default",
            "システム既定",
            "系统默认",
        ),
        BufferSize => pick(
            l,
            "버퍼 크기",
            "Buffer size",
            "バッファサイズ",
            "缓冲区大小",
        ),
        KeyScratch1 => pick(l, "스크래치 1", "Scratch 1", "スクラッチ 1", "皿 1"),
        KeyScratch2 => pick(l, "스크래치 2", "Scratch 2", "スクラッチ 2", "皿 2"),
        KeyStart => pick(
            l,
            "START (곡 선택 옵션 패널)",
            "START (song select option panel)",
            "START（選曲オプションパネル）",
            "START（选曲选项面板）",
        ),
        KeySelect => pick(
            l,
            "SELECT (곡 선택 옵션 패널)",
            "SELECT (song select option panel)",
            "SELECT（選曲オプションパネル）",
            "SELECT（选曲选项面板）",
        ),
        KeyCapturing => pick(
            l,
            "키를 누르세요 (Esc: 취소)",
            "Press a key (Esc: cancel)",
            "キーを押してください（Esc: キャンセル）",
            "请按下按键（Esc：取消）",
        ),
        KeysHelp => pick(
            l,
            "키 이름은 키보드 배열과 무관한 물리적 위치(US 배열 기준)입니다. 스크래치는 두 키 중 어느 쪽을 쳐도 입력됩니다. 같은 키를 두 곳에 지정할 수 없습니다. 변경한 키는 게임을 다시 실행해야 적용됩니다.",
            "Key names are physical positions independent of the keyboard layout (US layout). Either scratch key counts as scratch input. The same key cannot be assigned twice. Changed keys take effect the next time the game starts.",
            "キー名はキーボード配列に依存しない物理的な位置（US配列基準）です。スクラッチはどちらのキーを押しても入力されます。同じキーを2か所に割り当てることはできません。変更したキーはゲームを再起動すると反映されます。",
            "按键名称表示与键盘布局无关的物理位置（以 US 布局为准）。两个皿键中按下任意一个都算作皿输入。同一个按键不能分配到两处。更改后的按键需要重新启动游戏才会生效。",
        ),
        KeysReset => pick(
            l,
            "기본값으로 되돌리기",
            "Reset to defaults",
            "初期値に戻す",
            "恢复默认值",
        ),
        UnsupportedKey => pick(
            l,
            "지원하지 않는 키입니다",
            "Unsupported key",
            "サポートされていないキーです",
            "不支持的按键",
        ),
        GreenNumber => pick(l, "녹색 숫자", "Green number", "緑数字", "绿色数字"),
        GreenHelp => pick(
            l,
            "플레이 중 Enter(START)를 누른 채 검은 건반을 치면 빠르게, 흰 건반을 치면 느리게 바뀝니다. 바뀐 값은 곡이 끝날 때 저장됩니다.",
            "During play, hold Enter (START) and press a black key to speed up or a white key to slow down. The changed value is saved when the song ends.",
            "プレイ中にEnter（START）を押しながら黒鍵を押すと速く、白鍵を押すと遅くなります。変更した値は曲の終了時に保存されます。",
            "游玩时按住 Enter（START）并按黑键会加快，按白键会减慢。更改后的值会在曲目结束时保存。",
        ),
        SuddenPlus => pick(
            l,
            "SUD+ (위쪽 레인 커버)",
            "SUD+ (upper lane cover)",
            "SUD+（レーン上部のカバー）",
            "SUD+（上方轨道遮罩）",
        ),
        SuddenWhite => pick(
            l,
            "SUD+ 흰 숫자",
            "SUD+ white number",
            "SUD+ 白数字",
            "SUD+ 白色数字",
        ),
        LiftWhite => pick(
            l,
            "LIFT 흰 숫자",
            "LIFT white number",
            "LIFT 白数字",
            "LIFT 白色数字",
        ),
        WhiteHelp => pick(
            l,
            "흰 숫자는 레인 전체를 1000으로 보았을 때 가려지는 길이이고, 녹색 숫자는 가려지지 않은 구간이 지나가는 시간입니다. 플레이 중 Enter를 두 번 누르면 SUD+가 켜지고 꺼지며, Enter+스크래치로 SUD+를 내립니다(끝에 닿으면 0으로 돌아갑니다). LIFT는 0이면 꺼집니다.",
            "The white number is the covered length when the whole lane is 1000, and the green number is the time the uncovered section takes to pass. Pressing Enter twice during play toggles SUD+, and Enter + scratch lowers SUD+ (it wraps back to 0 at the end). LIFT is off at 0.",
            "白数字はレーン全体を1000としたときの隠れる長さ、緑数字は隠れていない区間が流れる時間です。プレイ中にEnterを2回押すとSUD+のオン/オフ、Enter+スクラッチでSUD+を下げます（最後まで下げると0に戻ります）。LIFTは0でオフです。",
            "白色数字是将整个轨道视为 1000 时被遮住的长度，绿色数字是未被遮住的区间流过所需的时间。游玩时连按两次 Enter 可开关 SUD+，Enter+皿可降低 SUD+（到底后回到 0）。LIFT 为 0 时关闭。",
        ),
        JudgeOffset => pick(
            l,
            "판정 오프셋(ms)",
            "Judge offset (ms)",
            "判定オフセット(ms)",
            "判定偏移(ms)",
        ),
        DisplayOffset => pick(
            l,
            "디스플레이 오프셋(ms)",
            "Display offset (ms)",
            "ディスプレイオフセット(ms)",
            "显示偏移(ms)",
        ),
        OffsetHelp => pick(
            l,
            "판정 오프셋은 입력 시각에, 디스플레이 오프셋은 노트를 그리는 위치에 더합니다. 곡 선택 화면에서 패널 키 둘을 함께 누른 채 3번·5번 건반을 치면 판정 오프셋을 1ms씩 바꿀 수 있습니다.",
            "The judge offset is added to the input time and the display offset to where notes are drawn. On the song select screen, hold both panel keys and press key 3 or key 5 to change the judge offset by 1 ms.",
            "判定オフセットは入力時刻に、ディスプレイオフセットはノーツを描く位置に加算されます。選曲画面でパネルキーを2つとも押しながら3鍵・5鍵を押すと、判定オフセットを1msずつ変更できます。",
            "判定偏移会加到输入时刻上，显示偏移会加到音符的绘制位置上。在选曲界面同时按住两个面板键并按 3 号键或 5 号键，可按 1ms 调整判定偏移。",
        ),
        Autoplay => pick(
            l,
            "오토플레이 (기록이 저장되지 않습니다)",
            "Autoplay (records are not saved)",
            "オートプレイ（記録は保存されません）",
            "自动演奏（不保存记录）",
        ),
        Bga => pick(l, "BGA", "BGA", "BGA", "BGA"),
        DiscordRichPresence => pick(
            l,
            "Discord에 플레이 중인 곡 표시",
            "Show the song you are playing on Discord",
            "Discordにプレイ中の曲を表示",
            "在 Discord 上显示正在游玩的曲目",
        ),
        SkinPipeline => pick(
            l,
            "스킨 파이프라인(실험)",
            "Skin pipeline (experimental)",
            "スキンパイプライン（実験）",
            "皮肤管线（实验）",
        ),
        SkinPipelineLegacy => pick(l, "기존", "Legacy", "従来", "旧版"),
        SkinPipelineNative => pick(
            l,
            "새 형식(.pskin)",
            "New format (.pskin)",
            "新形式（.pskin）",
            "新格式（.pskin）",
        ),
        Launched => pick(
            l,
            "게임을 실행했습니다",
            "Launched the game",
            "ゲームを起動しました",
            "已启动游戏",
        ),
        NoExePath => pick(
            l,
            "실행 파일 위치를 알 수 없어 저장할 수 없습니다",
            "Cannot save because the executable location is unknown",
            "実行ファイルの場所が不明なため保存できません",
            "无法确定可执行文件的位置，因此无法保存",
        ),
    }
}

pub(crate) fn key_slot_label(language: Language, slot: usize) -> String {
    match slot {
        0 => tr(language, Text::KeyScratch1).to_owned(),
        1 => tr(language, Text::KeyScratch2).to_owned(),
        2..=8 => {
            let number = slot - 1;
            match language {
                Language::Korean => format!("{number}번 건반"),
                Language::English => format!("Key {number}"),
                Language::Japanese => format!("{number}鍵"),
                Language::SimplifiedChinese => format!("{number} 号键"),
            }
        }
        9 => tr(language, Text::KeyStart).to_owned(),
        _ => tr(language, Text::KeySelect).to_owned(),
    }
}

pub(crate) fn skin_label(language: Language, screen_label: &str) -> String {
    match language {
        Language::Korean => format!("{screen_label} 스킨"),
        Language::English => format!("{screen_label} skin"),
        Language::Japanese => format!("{screen_label}スキン"),
        Language::SimplifiedChinese => format!("{screen_label}皮肤"),
    }
}

pub(crate) fn quantum_label(language: Language, frames: u32, duration_ms: f64) -> String {
    match language {
        Language::Korean => format!("{frames} 프레임 ({duration_ms:.1} ms)"),
        Language::English => format!("{frames} frames ({duration_ms:.1} ms)"),
        Language::Japanese => format!("{frames}フレーム ({duration_ms:.1} ms)"),
        Language::SimplifiedChinese => format!("{frames} 帧 ({duration_ms:.1} ms)"),
    }
}

pub(crate) fn no_themes(language: Language, skins_dir: &str) -> String {
    match language {
        Language::Korean => format!("{skins_dir}에서 스킨 테마를 찾을 수 없습니다"),
        Language::English => format!("No skin themes found in {skins_dir}"),
        Language::Japanese => format!("{skins_dir} にスキンテーマが見つかりません"),
        Language::SimplifiedChinese => format!("在 {skins_dir} 中找不到皮肤主题"),
    }
}

pub(crate) fn missing_skin(language: Language, path: &Path) -> String {
    let path = path.display();
    match language {
        Language::Korean => format!("설정된 스킨을 찾을 수 없습니다: {path}"),
        Language::English => format!("The configured skin was not found: {path}"),
        Language::Japanese => format!("設定されたスキンが見つかりません: {path}"),
        Language::SimplifiedChinese => format!("找不到已设置的皮肤: {path}"),
    }
}

pub(crate) fn folder_count(language: Language, count: usize) -> String {
    match language {
        Language::Korean => format!("폴더 {count}개"),
        Language::English => format!("{count} folder(s)"),
        Language::Japanese => format!("フォルダ {count}個"),
        Language::SimplifiedChinese => format!("{count} 个文件夹"),
    }
}

pub(crate) fn folders_added(language: Language, added: usize, skipped: usize) -> String {
    match (language, skipped) {
        (Language::Korean, 0) => format!("폴더 {added}개를 추가했습니다"),
        (Language::Korean, _) => {
            format!("폴더 {added}개를 추가했습니다. 이미 있는 {skipped}개는 건너뛰었습니다")
        }
        (Language::English, 0) => format!("Added {added} folder(s)"),
        (Language::English, _) => {
            format!("Added {added} folder(s); skipped {skipped} already in the list")
        }
        (Language::Japanese, 0) => format!("フォルダを{added}個追加しました"),
        (Language::Japanese, _) => {
            format!("フォルダを{added}個追加しました。登録済みの{skipped}個はスキップしました")
        }
        (Language::SimplifiedChinese, 0) => format!("已添加 {added} 个文件夹"),
        (Language::SimplifiedChinese, _) => {
            format!("已添加 {added} 个文件夹，已存在的 {skipped} 个已跳过")
        }
    }
}

pub(crate) fn devices_failed(language: Language, error: &str) -> String {
    match language {
        Language::Korean => format!("장치 목록을 읽지 못했습니다: {error}"),
        Language::English => format!("Failed to read the device list: {error}"),
        Language::Japanese => format!("デバイス一覧を読み込めませんでした: {error}"),
        Language::SimplifiedChinese => format!("无法读取设备列表: {error}"),
    }
}

pub(crate) fn device_disconnected(language: Language, node_name: &str) -> String {
    match language {
        Language::Korean => format!("{node_name} (연결 안 됨)"),
        Language::English => format!("{node_name} (not connected)"),
        Language::Japanese => format!("{node_name} (未接続)"),
        Language::SimplifiedChinese => format!("{node_name} (未连接)"),
    }
}

pub(crate) fn key_unassignable(language: Language, name: &str) -> String {
    match language {
        Language::Korean => format!("{name}은(는) 지정할 수 없는 키입니다"),
        Language::English => format!("{name} cannot be assigned"),
        Language::Japanese => format!("{name} は割り当てられないキーです"),
        Language::SimplifiedChinese => format!("无法分配 {name}"),
    }
}

pub(crate) fn key_already_used(language: Language, name: &str, slot_label: &str) -> String {
    match language {
        Language::Korean => format!("{name} 키는 이미 '{slot_label}'에 지정되어 있습니다"),
        Language::English => format!("{name} is already assigned to \"{slot_label}\""),
        Language::Japanese => format!("{name} は既に「{slot_label}」に割り当てられています"),
        Language::SimplifiedChinese => format!("{name} 已分配给“{slot_label}”"),
    }
}

pub(crate) fn path_unknown(language: Language, error: &str) -> String {
    match language {
        Language::Korean => format!("실행 파일 위치를 알 수 없습니다: {error}"),
        Language::English => format!("Cannot determine the executable location: {error}"),
        Language::Japanese => format!("実行ファイルの場所が不明です: {error}"),
        Language::SimplifiedChinese => format!("无法确定可执行文件的位置: {error}"),
    }
}

pub(crate) fn config_read_failed(language: Language, error: &str) -> String {
    match language {
        Language::Korean => {
            format!("설정 파일을 읽지 못해 기본값을 사용합니다. 저장하면 덮어씁니다: {error}")
        }
        Language::English => {
            format!(
                "Could not read the settings file; using defaults (saving overwrites it): {error}"
            )
        }
        Language::Japanese => format!(
            "設定ファイルを読み込めなかったため初期値を使用します（保存すると上書きされます）: {error}"
        ),
        Language::SimplifiedChinese => {
            format!("无法读取设置文件，将使用默认值（保存会覆盖该文件）: {error}")
        }
    }
}

pub(crate) fn green_number_range(language: Language, min: u32, max: u32, saved: u32) -> String {
    match language {
        Language::Korean => format!(
            "녹색 숫자는 {min}~{max} 범위의 정수만 입력할 수 있습니다. 저장된 값({saved})을 유지합니다"
        ),
        Language::English => format!(
            "The green number must be an integer from {min} to {max}. Keeping the saved value ({saved})"
        ),
        Language::Japanese => format!(
            "緑数字は{min}～{max}の整数のみ入力できます。保存済みの値（{saved}）を維持します"
        ),
        Language::SimplifiedChinese => {
            format!("绿色数字只能输入 {min}~{max} 的整数。保留已保存的值（{saved}）")
        }
    }
}

pub(crate) fn white_number_range(
    language: Language,
    name: &str,
    min: u32,
    max: u32,
    saved: u32,
) -> String {
    match language {
        Language::Korean => format!(
            "{name} 흰 숫자는 SUD+와 LIFT의 합이 {min}~{max}인 정수만 입력할 수 있습니다. 저장된 값({saved})을 유지합니다"
        ),
        Language::English => format!(
            "The {name} white number must be an integer such that SUD+ plus LIFT is {min} to {max}. Keeping the saved value ({saved})"
        ),
        Language::Japanese => format!(
            "{name} 白数字は、SUD+とLIFTの合計が{min}～{max}になる整数のみ入力できます。保存済みの値（{saved}）を維持します"
        ),
        Language::SimplifiedChinese => format!(
            "{name} 白色数字必须是使 SUD+ 与 LIFT 之和为 {min}~{max} 的整数。保留已保存的值（{saved}）"
        ),
    }
}

pub(crate) fn offset_range(
    language: Language,
    name: &str,
    min: i32,
    max: i32,
    saved: i32,
) -> String {
    match language {
        Language::Korean => format!(
            "{name}는 {min}~{max} 범위의 정수만 입력할 수 있습니다. 저장된 값({saved})을 유지합니다"
        ),
        Language::English => format!(
            "The {name} must be an integer from {min} to {max}. Keeping the saved value ({saved})"
        ),
        Language::Japanese => format!(
            "{name}は{min}～{max}の整数のみ入力できます。保存済みの値（{saved}）を維持します"
        ),
        Language::SimplifiedChinese => {
            format!("{name}只能输入 {min}~{max} 的整数。保留已保存的值（{saved}）")
        }
    }
}

pub(crate) fn offset_name(language: Language, display: bool) -> &'static str {
    if display {
        pick(
            language,
            "디스플레이 오프셋",
            "display offset",
            "ディスプレイオフセット",
            "显示偏移",
        )
    } else {
        pick(
            language,
            "판정 오프셋",
            "judge offset",
            "判定オフセット",
            "判定偏移",
        )
    }
}

pub(crate) fn saved(language: Language, path: &Path) -> String {
    let path = path.display();
    match language {
        Language::Korean => format!("저장했습니다: {path}"),
        Language::English => format!("Saved: {path}"),
        Language::Japanese => format!("保存しました: {path}"),
        Language::SimplifiedChinese => format!("已保存: {path}"),
    }
}

pub(crate) fn save_failed(language: Language, error: &str) -> String {
    match language {
        Language::Korean => format!("저장하지 못했습니다: {error}"),
        Language::English => format!("Failed to save: {error}"),
        Language::Japanese => format!("保存できませんでした: {error}"),
        Language::SimplifiedChinese => format!("保存失败: {error}"),
    }
}

pub(crate) fn launch_failed(language: Language, exe: &Path, error: &str) -> String {
    let exe = exe.display();
    match language {
        Language::Korean => format!("{exe}을(를) 실행하지 못했습니다: {error}"),
        Language::English => format!("Failed to launch {exe}: {error}"),
        Language::Japanese => format!("{exe} を起動できませんでした: {error}"),
        Language::SimplifiedChinese => format!("无法启动 {exe}: {error}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALL_TEXTS: [Text; 61] = {
        use Text::*;
        [
            TabSkin,
            TabBms,
            TabVideo,
            TabAudio,
            TabPlay,
            TabKeys,
            TabEtc,
            ScreenPlay,
            ScreenSelect,
            ScreenDecide,
            ScreenResult,
            Save,
            Launch,
            Scanning,
            Theme,
            SelectTheme,
            SelectSkin,
            NoSkinForScreen,
            SkinResolution,
            SkinResolutionAuto,
            NoFilesToChoose,
            AddFolder,
            Remove,
            NoFolders,
            PickFolderTitle,
            WindowSize,
            WindowSizeFullscreen,
            Fullscreen,
            PresentMode,
            MaxFps,
            Unlimited,
            Xwayland,
            OutputDevice,
            ReadingDevices,
            SystemDefault,
            BufferSize,
            KeyScratch1,
            KeyScratch2,
            KeyStart,
            KeySelect,
            KeyCapturing,
            KeysHelp,
            KeysReset,
            UnsupportedKey,
            GreenNumber,
            GreenHelp,
            SuddenPlus,
            SuddenWhite,
            LiftWhite,
            WhiteHelp,
            JudgeOffset,
            DisplayOffset,
            OffsetHelp,
            Autoplay,
            Bga,
            DiscordRichPresence,
            SkinPipeline,
            SkinPipelineLegacy,
            SkinPipelineNative,
            Launched,
            NoExePath,
        ]
    };

    #[test]
    fn every_text_is_filled_in_for_every_language() {
        for language in Language::ALL {
            for text in ALL_TEXTS {
                assert!(
                    !tr(language, text).trim().is_empty(),
                    "{language:?} {text:?}"
                );
            }
        }
    }

    #[test]
    fn language_names_cover_every_language() {
        for language in Language::ALL {
            assert!(LANGUAGE_NAMES.iter().any(|(l, _)| *l == language));
        }
    }

    #[test]
    fn key_slots_are_numbered_like_the_lanes() {
        assert_eq!(key_slot_label(Language::Korean, 2), "1번 건반");
        assert_eq!(key_slot_label(Language::English, 8), "Key 7");
        assert_eq!(key_slot_label(Language::Japanese, 5), "4鍵");
    }

    #[test]
    fn quantum_label_shows_frames_and_milliseconds() {
        assert_eq!(
            quantum_label(Language::Korean, 128, 2.666),
            "128 프레임 (2.7 ms)"
        );
    }
}
