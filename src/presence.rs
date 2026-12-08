//! Discord 상태에 보일 문구. 게임은 런처 언어를 읽지 않으므로 한국어로 고정한다.

use std::time::{SystemTime, UNIX_EPOCH};

use prismic_discord::Activity;
use prismic_library::Difficulty;

pub(crate) const DISCORD_APPLICATION_ID: &str = "1579768137522356257";

const UNKNOWN_SONG: &str = "플레이 중";

/// 곡 선택·결과 화면. Discord가 애플리케이션 이름(prismic)만 보인다.
pub(crate) fn app_only() -> Activity {
    Activity::default()
}

pub(crate) struct SongInfo<'a> {
    pub title: &'a str,
    pub subtitle: Option<&'a str>,
    pub artist: Option<&'a str>,
    pub difficulty: Difficulty,
    pub play_level: Option<u8>,
}

/// 첫 줄은 제목과 부제, 둘째 줄은 아티스트와 `ANOTHER ☆12`다. 시작 시각은 플레이를 시작할 때 채운다.
pub(crate) fn song(info: &SongInfo<'_>) -> Activity {
    let mut details = info.title.trim().to_owned();
    if let Some(subtitle) = non_empty(info.subtitle) {
        details.push(' ');
        details.push_str(subtitle);
    }
    if details.is_empty() {
        UNKNOWN_SONG.clone_into(&mut details);
    }
    let mut level = match info.difficulty {
        Difficulty::Unknown => String::new(),
        difficulty => difficulty.label().to_owned(),
    };
    if let Some(play_level) = info.play_level {
        if !level.is_empty() {
            level.push(' ');
        }
        level.push_str(&format!("☆{play_level}"));
    }
    let state = match (non_empty(info.artist), level.is_empty()) {
        (Some(artist), false) => Some(format!("{artist} · {level}")),
        (Some(artist), true) => Some(artist.to_owned()),
        (None, false) => Some(level),
        (None, true) => None,
    };
    Activity {
        details: Some(details),
        state,
        start_unix_sec: None,
    }
}

fn non_empty(text: Option<&str>) -> Option<&str> {
    text.map(str::trim).filter(|text| !text.is_empty())
}

pub(crate) fn now_unix_sec() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| {
            i64::try_from(elapsed.as_secs()).unwrap_or(i64::MAX)
        })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn info<'a>(
        title: &'a str,
        subtitle: Option<&'a str>,
        artist: Option<&'a str>,
        difficulty: Difficulty,
        play_level: Option<u8>,
    ) -> SongInfo<'a> {
        SongInfo {
            title,
            subtitle,
            artist,
            difficulty,
            play_level,
        }
    }

    #[test]
    fn song_shows_title_subtitle_artist_difficulty_and_level() {
        let activity = song(&info(
            "Title",
            Some("[ANOTHER]"),
            Some("Artist"),
            Difficulty::Another,
            Some(12),
        ));
        assert_eq!(activity.details.as_deref(), Some("Title [ANOTHER]"));
        assert_eq!(activity.state.as_deref(), Some("Artist · ANOTHER ☆12"));
        assert_eq!(activity.start_unix_sec, None);
    }

    #[test]
    fn missing_parts_are_left_out() {
        let activity = song(&info(
            "Title",
            Some(" "),
            None,
            Difficulty::Unknown,
            Some(5),
        ));
        assert_eq!(activity.details.as_deref(), Some("Title"));
        assert_eq!(activity.state.as_deref(), Some("☆5"));

        let activity = song(&info("", None, Some("Artist"), Difficulty::Unknown, None));
        assert_eq!(activity.details.as_deref(), Some(UNKNOWN_SONG));
        assert_eq!(activity.state.as_deref(), Some("Artist"));

        let activity = song(&info("T", None, None, Difficulty::Unknown, None));
        assert_eq!(activity.state, None);
    }
}
