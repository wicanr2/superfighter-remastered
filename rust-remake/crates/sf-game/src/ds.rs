//! 資料段 seg002（runtime 0BFAh）中已命名的位移。
//!
//! 名稱是附加語意，等級寫在每項之後：〔已證實〕由指令直接決定；〔強推論〕由用途推得；
//! 〔假說〕待驗。IDA 名稱以 `word_1A4xx` 形式保留在註解，位移 = IDA 線性 - 1A410h。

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
