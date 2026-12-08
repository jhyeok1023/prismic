//! beatoraja `SkinProperty`의 번호들. 결과·플레이 화면 스킨(LITONE5)이 쓰는 것만 둔다.
//! https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/SkinProperty.java

pub const OPTION_RESULT_CLEAR: i32 = 90;
pub const OPTION_RESULT_FAIL: i32 = 91;
/// 150 = 난이도 없음, 151~155 = BEGINNER~INSANE.
pub const OPTION_DIFFICULTY0: i32 = 150;
pub const OPTION_DIFFICULTY5: i32 = 155;
pub const OPTION_7KEYSONG: i32 = 160;
pub const OPTION_NO_LN: i32 = 172;
pub const OPTION_LN: i32 = 173;
pub const OPTION_NO_STAGEFILE: i32 = 190;
pub const OPTION_STAGEFILE: i32 = 191;
pub const OPTION_NO_REPLAYDATA: i32 = 196;
/// 300~307 = 이번 점수의 AAA~F.
pub const OPTION_RESULT_AAA_1P: i32 = 300;
pub const OPTION_RESULT_F_1P: i32 = 307;
/// 340~347 = 지금까지 친 노트 기준 AAA~F. 결과 화면에서는 이번 점수와 같다.
/// 320~327 = 이전 최고 점수의 AAA~F.
pub const OPTION_BEST_AAA_1P: i32 = 320;
pub const OPTION_BEST_F_1P: i32 = 327;
pub const OPTION_UPDATE_SCORE: i32 = 330;
pub const OPTION_UPDATE_MAXCOMBO: i32 = 331;
pub const OPTION_UPDATE_MISSCOUNT: i32 = 332;
pub const OPTION_UPDATE_SCORERANK: i32 = 335;
pub const OPTION_UPDATE_TARGET: i32 = 336;
pub const OPTION_DRAW_SCORE: i32 = 1330;
pub const OPTION_DRAW_MAXCOMBO: i32 = 1331;
pub const OPTION_DRAW_MISSCOUNT: i32 = 1332;
pub const OPTION_DRAW_SCORERANK: i32 = 1335;
pub const OPTION_DRAW_TARGET: i32 = 1336;
pub const OPTION_NOW_AAA_1P: i32 = 340;
pub const OPTION_NOW_F_1P: i32 = 347;
pub const OPTION_NO_REPLAYDATA2: i32 = 1196;
pub const OPTION_NO_REPLAYDATA3: i32 = 1199;
pub const OPTION_NO_REPLAYDATA4: i32 = 1202;
pub const OPTION_BAD_EXIST: i32 = 2244;
pub const OPTION_POOR_EXIST: i32 = 2245;

pub const NUMBER_SCORE: i32 = 71;
pub const NUMBER_MAXCOMBO: i32 = 75;
pub const NUMBER_MISSCOUNT: i32 = 76;
pub const NUMBER_PLAYLEVEL: i32 = 96;
pub const NUMBER_SCORE_RATE: i32 = 102;
pub const NUMBER_SCORE_RATE_AFTERDOT: i32 = 103;
pub const NUMBER_TOTALNOTES2: i32 = 106;
pub const NUMBER_TARGET_SCORE: i32 = 121;
pub const NUMBER_TARGET_SCORE_RATE: i32 = 122;
pub const NUMBER_TARGET_SCORE_RATE_AFTERDOT: i32 = 123;
pub const NUMBER_HIGHSCORE: i32 = 150;
pub const NUMBER_TARGET_SCORE2: i32 = 151;
pub const NUMBER_DIFF_HIGHSCORE: i32 = 152;
pub const NUMBER_DIFF_TARGETSCORE: i32 = 153;
pub const NUMBER_DIFF_NEXTRANK: i32 = 154;
pub const NUMBER_TARGET_SCORE_RATE2: i32 = 157;
pub const NUMBER_TARGET_SCORE_RATE_AFTERDOT2: i32 = 158;
pub const NUMBER_HIGHSCORE2: i32 = 170;
pub const NUMBER_DIFF_HIGHSCORE2: i32 = 172;
pub const NUMBER_TARGET_MAXCOMBO: i32 = 173;
pub const NUMBER_DIFF_MAXCOMBO: i32 = 175;
pub const NUMBER_TARGET_MISSCOUNT: i32 = 176;
pub const NUMBER_DIFF_MISSCOUNT: i32 = 178;
pub const NUMBER_BEST_RATE: i32 = 183;
pub const NUMBER_BEST_RATE_AFTERDOT: i32 = 184;
pub const NUMBER_GROOVEGAUGE: i32 = 107;
/// 110~114 = PGREAT, GREAT, GOOD, BAD, POOR.
pub const NUMBER_PERFECT: i32 = 110;
pub const NUMBER_POOR: i32 = 114;
pub const NUMBER_GROOVEGAUGE_AFTERDOT: i32 = 407;
/// 410~419 = PGREAT~POOR의 FAST, SLOW가 번갈아 온다.
pub const NUMBER_EARLY_PERFECT: i32 = 410;
pub const NUMBER_LATE_POOR: i32 = 419;
/// 空POOR.
pub const NUMBER_MISS: i32 = 420;
pub const NUMBER_EARLY_MISS: i32 = 421;
pub const NUMBER_LATE_MISS: i32 = 422;
pub const NUMBER_TOTALEARLY: i32 = 423;
pub const NUMBER_TOTALLATE: i32 = 424;
/// 결과를 만든 순간의 로컬 시각. 월은 1~12다.
pub const NUMBER_CURRENT_YEAR: i32 = 21;
pub const NUMBER_CURRENT_MONTH: i32 = 22;
pub const NUMBER_CURRENT_DAY: i32 = 23;
pub const NUMBER_CURRENT_HOUR: i32 = 24;
pub const NUMBER_CURRENT_MINUTE: i32 = 25;
pub const NUMBER_CURRENT_SECOND: i32 = 26;
/// beatoraja `ClearType` 번호. 결과 스킨은 `#SRC_BUTTON` 그림 칸으로도 쓴다.
pub const NUMBER_CLEAR: i32 = 370;
pub const NUMBER_TARGET_CLEAR: i32 = 371;
/// beatoraja 이름은 duration이지만 값은 노트 판정 차이 절댓값의 평균(ms)이다.
pub const NUMBER_AVERAGE_DURATION: i32 = 372;
pub const NUMBER_AVERAGE_DURATION_AFTERDOT: i32 = 373;
pub const NUMBER_TIMING_AVERAGE: i32 = 374;
pub const NUMBER_TIMING_AVERAGE_AFTERDOT: i32 = 375;
pub const NUMBER_TIMING_STDDEV: i32 = 376;
pub const NUMBER_TIMING_STDDEV_AFTERDOT: i32 = 377;
/// `#SRC_BUTTON` 그림 칸 번호(옵션 값). 숫자 값과 같은 자리로 받는다.
pub const BUTTON_RANDOM_1P: i32 = 42;
pub const BUTTON_RANDOM_2P: i32 = 43;
pub const BUTTON_DPOPTION: i32 = 54;
/// 페이스메이커 타깃. 값은 `Target::skin_index`다.
pub const BUTTON_TARGET: i32 = 77;

/// LR2·beatoraja는 라이벌 이름이지만 플레이·결과 화면에서는 타깃 이름이다.
pub const STRING_RIVAL: i32 = 1;
pub const STRING_TITLE: i32 = 10;
pub const STRING_SUBTITLE: i32 = 11;
pub const STRING_FULLTITLE: i32 = 12;
pub const STRING_GENRE: i32 = 13;
pub const STRING_ARTIST: i32 = 14;
pub const STRING_SUBARTIST: i32 = 15;
pub const STRING_FULLARTIST: i32 = 16;

pub const OPTION_BGANORMAL: i32 = 30;
pub const OPTION_BGAEXTEND: i32 = 31;
pub const OPTION_CHART_NO_BPMCHANGE: i32 = 176;
pub const OPTION_CHART_BPMCHANGE: i32 = 177;
/// 180 = VERY HARD, 181 = HARD, 182 = NORMAL, 183 = EASY, 184 = VERY EASY.
pub const OPTION_JUDGE_VERYHARD: i32 = 180;
pub const OPTION_JUDGE_NORMAL: i32 = 182;
pub const OPTION_JUDGE_VERYEASY: i32 = 184;
pub const OPTION_NO_BACKBMP: i32 = 194;
pub const OPTION_BACKBMP: i32 = 195;

pub const NUMBER_LANECOVER1: i32 = 14;
pub const NUMBER_MAXBPM: i32 = 90;
pub const NUMBER_MINBPM: i32 = 91;
pub const NUMBER_POINT: i32 = 100;
pub const NUMBER_SCORE2: i32 = 101;
pub const NUMBER_COMBO: i32 = 104;
pub const NUMBER_MAXCOMBO2: i32 = 105;
pub const NUMBER_TOTAL_RATE: i32 = 115;
pub const NUMBER_TOTAL_RATE_AFTERDOT: i32 = 116;
pub const NUMBER_NOWBPM: i32 = 160;
pub const NUMBER_PLAYTIME_MINUTE: i32 = 161;
pub const NUMBER_PLAYTIME_SECOND: i32 = 162;
pub const NUMBER_TIMELEFT_MINUTE: i32 = 163;
pub const NUMBER_TIMELEFT_SECOND: i32 = 164;
pub const NUMBER_HISPEED: i32 = 310;
pub const NUMBER_HISPEED_AFTERDOT: i32 = 311;
pub const NUMBER_DURATION: i32 = 312;
pub const NUMBER_DURATION_GREEN: i32 = 313;
pub const NUMBER_LIFT1: i32 = 314;
pub const NUMBER_COMBOBREAK: i32 = 425;

/// `RateType`(막대 그래프는 LR2 종류 + 100, 슬라이더는 type 그대로).
/// https://github.com/exch-bms2/beatoraja/blob/master/src/bms/player/beatoraja/skin/property/RateType.java
pub const RATE_LANECOVER: i32 = 4;
pub const RATE_LANECOVER2: i32 = 5;
pub const RATE_MUSIC_PROGRESS: i32 = 6;
pub const RATE_MUSIC_PROGRESS_BAR: i32 = 101;
pub const RATE_SCORE: i32 = 110;
pub const RATE_SCORE_FINAL: i32 = 111;
pub const RATE_BESTSCORE_NOW: i32 = 112;
pub const RATE_BESTSCORE: i32 = 113;
pub const RATE_TARGETSCORE_NOW: i32 = 114;
pub const RATE_TARGETSCORE: i32 = 115;
/// 140~144 = PGREAT~POOR 수 ÷ 총 노트 수.
pub const RATE_PGREAT: i32 = 140;
pub const RATE_POOR: i32 = 144;
pub const RATE_MAXCOMBO: i32 = 145;
pub const RATE_EXSCORE: i32 = 147;

/// 1312~1327: SUD+ 켬/끔 × 녹색 숫자/ms × BPM(지금, main, 최소, 최대)별 표시 시간.
pub const NUMBER_DURATION_LANECOVER_ON: i32 = 1312;
pub const NUMBER_MAXBPM_DURATION_GREEN_LANECOVER_OFF: i32 = 1327;
pub const BUTTON_HSFIX: i32 = 55;
