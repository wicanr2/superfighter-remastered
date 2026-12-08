//! 資料段 seg002（runtime 0BFAh）中已命名的位移。
//!
//! 名稱是附加語意，等級寫在每項之後：〔已證實〕由指令直接決定；〔強推論〕由用途推得；
//! 〔假說〕待驗。IDA 名稱以 `word_1A4xx` 形式保留在註解，位移 = IDA 線性 - 1A410h。

/// 電腦選角（10F9Dh、1102Dh）還要停下幾次。〔已證實（用法）〕
pub const AI_STOPS: u16 = 0x0000;
/// 電腦選角的移動計數：低 3 位元非 7 時遞減並移一格，位元 4 決定方向。〔已證實（用法）〕
pub const AI_MOVES: u16 = 0x0001;
/// word_1A41A：程式 PSP 段。進入點以 DS 寫入（10793h）。〔已證實〕
pub const PSP_SEG: u16 = 0x000A;
/// 48h 配置區塊的段，64 KiB 畫面緩衝；1013Ah 整塊複製到 A000h。〔強推論〕
pub const SCREEN_BUF_SEG: u16 = 0x000C;
/// 載入緩衝段 = SCREEN_BUF_SEG + 1A80h + 0A00h；圖檔讀入後在此解碼。〔強推論〕
pub const LOAD_BUF_SEG: u16 = 0x000E;
/// 第四個子區段 = LOAD_BUF_SEG + 1010h。用途未知。〔已證實（值）〕
pub const SEG_10: u16 = 0x0010;
/// 資料緩衝段 = SCREEN_BUF_SEG + 1A80h；FIGHT.CFG 與音樂讀入此處。〔強推論〕
pub const DATA_BUF_SEG: u16 = 0x0012;
/// 100DEh 讀檔累計的 byte 數。〔已證實〕
pub const FILE_SIZE: u16 = 0x0014;
/// 目前開啟的檔案代號。〔已證實〕
pub const FILE_HANDLE: u16 = 0x0016;
/// word_1A428：主迴圈分派值，0／1／2／4 進不同流程，3 結束。〔強推論〕
pub const TOP_MODE: u16 = 0x0018;
/// word_1A42A：每次回到標題前清零的計數。〔強推論〕
///
/// 選角（113E4h）另作階段旗標：0 為 P1 選角；P1 選定後設 8000h，換 P2；低位元組非零表示
/// 電腦選角已取初值；展示選角時玩家按鍵或按滑鼠設 FFFFh。〔已證實（選角用法）〕
pub const FRAME_COUNTER: u16 = 0x001A;
/// 標題選單色號 33h 閃爍的步數，0–15 循環（102CAh）。〔已證實〕
pub const MENU_BLINK_STEP: u16 = 0x001C;
/// 上次滑鼠按鍵狀態（102CAh、17C71h 比較變化）。〔已證實（標題選單用法）〕
pub const MOUSE_BUTTONS: u16 = 0x001E;
/// INT 33h AX=0 的回傳值，非零表示有滑鼠。〔已證實〕
pub const MOUSE_PRESENT: u16 = 0x0020;
/// CPU 校準得到的延遲常數（10050h）。〔強推論〕
pub const DELAY_COUNT: u16 = 0x0022;
/// 101FFh 洗牌的餘數。〔已證實〕
pub const SHUFFLE_REM: u16 = 0x002C;
/// 101FFh 洗牌的剩餘長度。〔已證實〕
pub const SHUFFLE_LEN: u16 = 0x0032;
/// 101FFh 洗牌的 10 byte 陣列。〔已證實〕
pub const SHUFFLE_ARRAY: u16 = 0x0034;
/// 101FFh 洗牌的暫存區。〔已證實〕
pub const SHUFFLE_TEMP: u16 = 0x003E;
/// 目前色盤 256 × RGB。〔強推論〕
pub const PALETTE: u16 = 0x0048;
/// 漸變計算用的色盤。〔強推論〕
pub const FADE_PALETTE: u16 = 0x0348;
/// 非零時游標不在畫面上：105A4h 還原背景後減 1，104D1h 畫上後清零。〔已證實（寫入點）〕
pub const CURSOR_HIDDEN: u16 = 0x0648;
/// 非零時 104D1h 才重畫游標；重畫期間與 105A4h 清零。〔已證實（寫入點）〕
pub const MOUSE_CURSOR_ON: u16 = 0x064A;
/// 101FFh 洗牌的被除數。〔已證實〕
pub const SHUFFLE_SEED: u16 = 0x064C;
/// 101FFh 洗牌結果的前四個數字組成的值。〔已證實〕
pub const SHUFFLE_VALUE: u16 = 0x0650;
/// 游標左上角在 A000h 的位移（104D1h 寫）。〔已證實〕
pub const CURSOR_POS: u16 = 0x0654;
/// 游標底下 16×16 的畫面背景（104D1h 存、105A4h 還原）。〔已證實〕
pub const CURSOR_BACKGROUND: u16 = 0x0656;
/// 游標黑色遮罩 16 字組，位元 0 處畫色號 0（104D1h）。〔已證實〕
pub const CURSOR_BLACK_MASK: u16 = 0x07C0;
/// 游標白色遮罩 16 字組，位元 1 處畫色號 FFh（104D1h）。〔已證實〕
pub const CURSOR_WHITE_MASK: u16 = 0x07E0;
/// 標題選單四個選項框，每項 x0、y0、x1、y1 四個字組（10418h、10479h）。〔已證實（用法）〕
pub const MENU_BOXES: u16 = 0x0800;
/// 標題選單選項框閃爍色表，每 4 byte 一組 RGB（102CAh）。〔已證實〕
pub const MENU_BLINK_COLOURS: u16 = 0x0820;
/// 兩個 byte，雙打（1072Bh）複製到 ds:3EB7h、3EB8h；單打只複製第一個。〔已證實（用法）〕
pub const CONTROL_CONFIG: u16 = 0x1230;
/// P1 角色編號。〔強推論〕
pub const FIGHTER_P1: u16 = 0x12AC;
/// P2 角色編號。〔強推論〕
pub const FIGHTER_P2: u16 = 0x12AE;
/// 選角游標所在的格（0–10）。〔已證實〕
pub const SELECT_CURSOR: u16 = 0x12B0;
/// 上次畫成亮框的格，移動時先以色號 F0h 蓋掉。〔已證實〕
pub const SELECT_PREV: u16 = 0x12B2;
/// 肖像在 A000h 的位移：12CBh 為 P1（左），1395h 為 P2（右，鏡像）。也用來分辨正在選的玩家。〔已證實〕
pub const PORTRAIT_POS: u16 = 0x12B4;
/// 位元 i 為 0 的角色在選角畫面變灰（10F50h），電腦選角不停在該格（1102Dh）；低位元組為 0 時 P2 直接指定
/// 魔王（111A0h）。單打開始設 FFFFh。〔已證實（用法）〕；「單打已擊敗的對手」〔假說〕
pub const ROSTER: u16 = 0x12B6;
/// 密技字串輸入完成後非零，之後按 1、2、3 直接選 8、9、10 號角色（11388h）。〔已證實〕
pub const CHEAT_ON: u16 = 0x12B8;
/// 密技字串（ds:12C0h，0 結尾）已比對到第幾個字。〔已證實〕
pub const CHEAT_POS: u16 = 0x12BA;
/// 無呼叫端的 11319h 用的第二、三組密技比對位置；選角開始時清零。〔已證實〕
pub const CHEAT_POS_2: u16 = 0x12BC;
pub const CHEAT_POS_3: u16 = 0x12BE;
/// 11388h 比對的密技字串，0 結尾。〔已證實〕
pub const CHEAT_CODE: u16 = 0x12C0;
/// 選角格框表，每項 x0、y0、x1、y1 四個字組；原表 8 項，游標可到 10，之後讀到後面的變數。〔已證實〕
pub const SELECT_BOXES: u16 = 0x12D7;
/// P1 回合勝數；對戰迴圈與 2 比較。〔強推論〕
pub const ROUND_WINS_P1: u16 = 0x131E;
/// P2 回合勝數。〔強推論〕
pub const ROUND_WINS_P2: u16 = 0x1320;
/// 亂數狀態 ds:159Eh–15A0h（24 位元移位暫存器）與最後輸出 ds:15A1h（1167Bh）。〔已證實〕
pub const RNG_STATE: u16 = 0x159E;
pub const RNG_OUTPUT: u16 = 0x15A1;
/// P1 控制方式；4 為電腦。字組比較時連同下一個 byte。〔強推論〕
pub const CONTROL_P1: u16 = 0x3EB7;
/// P2 控制方式；4 為電腦。〔強推論〕
pub const CONTROL_P2: u16 = 0x3EB8;
/// 配置失敗訊息（'$' 結尾）。〔已證實〕
pub const MSG_NO_MEMORY: u16 = 0x0756;
/// 音樂各曲長度表。〔強推論〕
pub const MUSIC_LENGTHS: u16 = 0x0766;
/// 音樂各曲在檔內的偏移表（遠指標格式，低字在前）。〔強推論〕
pub const MUSIC_OFFSETS: u16 = 0x0784;
/// 音樂檔名（10181h 開啟）。〔已證實〕
pub const MUSIC_FILE_NAME: u16 = 0x0840;
/// 讀檔失敗訊息（'$' 結尾）。〔已證實〕
pub const MSG_FILE_ERROR: u16 = 0x084A;
/// 檔名指標表，100DEh 以 si 索引。〔已證實〕
pub const FILE_NAME_TABLE: u16 = 0x08A5;
/// driver 偵測到的音樂裝置類別（183EFh 寫）。比較域排除。〔已證實〕
pub const DRIVER_MIDI_TYPE: u16 = 0x4657;
/// driver 已安裝旗標（18432h 寫）。比較域排除。〔已證實〕
pub const DRIVER_INSTALLED: u16 = 0x4665;
