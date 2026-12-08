//! HD 素材清單與原檔核對（規格 053 E）。讀 Go 版同一套素材：
//!
//! - 背景：`internal/hd/background-sources.json` 的十一景定義（編入程式），圖在素材目錄。
//!   場景由畫面記憶體裡 480×204 原背景的 SHA-256 辨認，不另讀遊戲變數。
//! - 角色：素材目錄 `characters/manifest.json`。每個姿態以原檔的圖檔指標表核對位移、尺寸與
//!   圖的 SHA-256；原檔是玩家自備的原版目錄，只讀。
//!
//! 這裡只讀清單與原檔（小檔）。PNG 在 [`super::loader`] 依需要於背景執行緒解碼。

use std::collections::HashMap;
use std::path::{Path, PathBuf};

use serde::Deserialize;
use sf_machine::dos::read_original;
use sf_machine::sha256::sha256;

use super::banners::BannerArt;
use super::hud::HudArt;
use super::screens::{ScreenManifest, ScreenRefs};
use super::shadows::{self, ShadowArt};

/// 背景定義，與 Go 版 `internal/hd/background-sources.json` 相同。
const BACKGROUNDS: &str = include_str!("../../../../../internal/hd/background-sources.json");
/// 同角色第二人用的替代色盤 MAN.COL（規格 041）。
const ALTERNATE_SHA256: &str = "7153214bf444684179b5296ad1c4dfc874385cbf6e2d5e0c215c13e711749ce5";

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct BackgroundDef {
    pub scene: u8,
    pub source: String,
    pub source_sha256: String,
    pub reference_sha256: String,
    pub palette_sha256: String,
    pub image_file: String,
    pub image_sha256: String,
    pub image_width: u32,
    pub image_height: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    #[serde(default)]
    source_bank: String,
    character: u8,
    file: String,
    sha256: String,
}

#[derive(Clone, Debug, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct AtlasDef {
    pub file: String,
    pub sha256: String,
    pub width: u32,
    pub height: u32,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct PoseJson {
    #[serde(default)]
    source_bank: String,
    #[serde(default)]
    palette_bank: u8,
    character: u8,
    slot: u8,
    width: u8,
    height: u8,
    source_offset: usize,
    source_sha256: String,
    atlas: String,
    rect: [u32; 4],
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Manifest {
    version: u32,
    kind: String,
    sources: Vec<Source>,
    atlases: Vec<AtlasDef>,
    poses: Vec<PoseJson>,
    #[allow(dead_code)]
    evidence: Vec<String>,
}

/// 一個姿態：原檔來源與圖集中的矩形。
#[derive(Clone, Debug)]
pub struct Pose {
    pub character: u8,
    /// 勝利圖檔（WIN.FIG）的圖，否則是 SFMANxx.DAT。
    pub victory: bool,
    /// 色盤組：0 主色盤（C0h／E0h），1 第二色盤（D0h／F0h）。
    pub palette: u8,
    pub slot: u8,
    pub width: u8,
    pub height: u8,
    pub source_sha256: [u8; 32],
    pub atlas: usize,
    pub rect: [u32; 4],
    /// 原圖用到的色號（位元 i 表示色號 i）。
    pub used: u16,
    /// 可由主色盤原稿換色成第二色盤（Go 版 addSecondaryMainPose 的條件）。
    pub secondary_main: bool,
}

pub type Palette16 = [[u8; 3]; 16];

pub struct Assets {
    pub dir: PathBuf,
    pub backgrounds: Vec<BackgroundDef>,
    pub atlases: Vec<AtlasDef>,
    pub poses: Vec<Pose>,
    index: HashMap<(u8, u8, u8), usize>,
    /// (角色, 色盤組) → 原檔 16 色（6 位元）。
    pub palettes: HashMap<(u8, u8), Palette16>,
    /// MAN.COL 的各角色替代色（6 位元）；原版目錄沒有 MAN.COL 時為空。
    pub alternate: HashMap<u8, Palette16>,
    /// (角色, 是否勝利圖檔) → 原檔的 72 項圖檔指標表（120h byte）。
    pub tables: HashMap<(u8, bool), Vec<u8>>,
    /// 柔邊陰影用的原檔影子圖；讀不到或不符時寫明原因，影子照原版點畫。
    pub shadow: Result<ShadowArt, String>,
    /// HD 介面用的原檔；讀不到或不符時寫明原因，介面照原版點畫。
    pub hud: Result<HudArt, String>,
    /// 開場與勝負字樣用的原檔；讀不到或不符時寫明原因，字樣照原版點畫。
    pub banners: Result<BannerArt, String>,
    /// 整張畫面（標題、選角）的 HD 美術清單；讀不到或不符時寫明原因，這些畫面照原版。
    pub screens: Result<ScreenManifest, String>,
    /// 整張畫面辨識用的原檔參照。
    pub screen_refs: ScreenRefs,
}

fn hex32(s: &str) -> Result<[u8; 32], String> {
    if s.len() != 64 {
        return Err(format!("SHA-256 長度錯誤：{s}"));
    }
    let mut out = [0u8; 32];
    for (i, b) in out.iter_mut().enumerate() {
        *b = u8::from_str_radix(&s[i * 2..i * 2 + 2], 16).map_err(|_| format!("SHA-256 格式錯誤：{s}"))?;
    }
    Ok(out)
}

/// 素材目錄內的相對路徑：不得跳出目錄。
pub fn art_path(dir: &Path, name: &str) -> Result<PathBuf, String> {
    if name.is_empty() || name.contains('\\') || name.contains(':') || name.starts_with('/') {
        return Err(format!("素材路徑錯誤：{name}"));
    }
    if name.split('/').any(|p| p.is_empty() || p == "." || p == "..") {
        return Err(format!("素材路徑錯誤：{name}"));
    }
    Ok(dir.join(name))
}

/// 讀素材檔並核對 SHA-256 與大小上限。
pub fn read_art(dir: &Path, name: &str, sha: &str, limit: u64) -> Result<Vec<u8>, String> {
    let path = art_path(dir, name)?;
    let meta = std::fs::symlink_metadata(&path).map_err(|e| format!("{name}：{e}"))?;
    if !meta.is_file() || meta.len() > limit {
        return Err(format!("{name}：型態或大小錯誤"));
    }
    let bytes = std::fs::read(&path).map_err(|e| format!("{name}：{e}"))?;
    if !sha.is_empty() && sha256(&bytes) != hex32(sha)? {
        return Err(format!("{name}：SHA-256 不符"));
    }
    Ok(bytes)
}

pub(crate) fn original(orig: &Path, name: &str, sha: &str) -> Result<Vec<u8>, String> {
    let bytes = read_original(orig, name).map_err(|e| format!("原檔 {name}：{e}"))?;
    if sha256(&bytes) != hex32(sha)? {
        return Err(format!("原檔 {name} 的 SHA-256 不符"));
    }
    Ok(bytes)
}

/// 背景定義（編入程式的 JSON）。
pub fn background_defs() -> Result<Vec<BackgroundDef>, String> {
    let defs: Vec<BackgroundDef> = serde_json::from_str(BACKGROUNDS).map_err(|e| format!("背景定義：{e}"))?;
    let mut seen = [false; 11];
    for d in &defs {
        if d.scene > 10 || seen[d.scene as usize] {
            return Err("背景定義的場景重複或越界".into());
        }
        seen[d.scene as usize] = true;
        for s in [&d.source_sha256, &d.reference_sha256, &d.palette_sha256, &d.image_sha256] {
            hex32(s)?;
        }
    }
    Ok(defs)
}

/// 圖的寬、高與原圖用到的色號。`packed` 是含 2 byte 表頭的原圖。
fn used_colours(packed: &[u8]) -> u16 {
    let (w, h) = (packed[0] as usize, packed[1] as usize);
    let stride = w.div_ceil(2);
    let mut used = 0u16;
    for y in 0..h {
        for x in 0..w {
            let b = packed[2 + y * stride + x / 2];
            let v = if x % 2 == 0 { b >> 4 } else { b & 0x0F };
            if v != 0 {
                used |= 1 << v;
            }
        }
    }
    used
}

impl Assets {
    /// 讀清單、核對原檔與每個姿態的來源。任何一項不符就整組不載入。
    pub fn load(dir: &Path, orig: &Path) -> Result<Assets, String> {
        let backgrounds = background_defs()?;
        let cdir = dir.join("characters");
        let bytes = read_art(&cdir, "manifest.json", "", 1 << 20)?;
        let m: Manifest = serde_json::from_slice(&bytes).map_err(|e| format!("角色清單：{e}"))?;
        if !(1..=3).contains(&m.version) || m.kind != "original-draw-characters" {
            return Err("角色清單版本錯誤".into());
        }
        if m.sources.is_empty() || m.sources.len() > 22 || m.atlases.is_empty() || m.atlases.len() > 128 {
            return Err("角色清單數量錯誤".into());
        }
        if m.poses.is_empty() || m.poses.len() > 11 * 216 {
            return Err("角色姿態數量錯誤".into());
        }
        let mut sources: HashMap<(u8, bool), Vec<u8>> = HashMap::new();
        let mut palettes = HashMap::new();
        let mut tables = HashMap::new();
        for s in &m.sources {
            let victory = match s.source_bank.as_str() {
                "" | "normal" => false,
                "victory" => true,
                _ => return Err("角色來源群組錯誤".into()),
            };
            if s.character > 10 || sources.contains_key(&(s.character, victory)) {
                return Err("角色來源重複或越界".into());
            }
            let (expected_ok, min) = if victory {
                (s.file.len() == 9 && s.file.ends_with("WIN.FIG"), 0x180)
            } else {
                (s.file == format!("SFMAN{:02}.DAT", s.character + 1), 0xC48)
            };
            if !expected_ok {
                return Err(format!("角色來源檔名不符：{}", s.file));
            }
            let data = original(orig, &s.file, &s.sha256)?;
            if data.len() < min {
                return Err(format!("原檔 {} 過短", s.file));
            }
            let table = if victory { 0x60 } else { 0xB28 };
            tables.insert((s.character, victory), data[table..table + 0x120].to_vec());
            if !victory {
                for bank in 0..m.version.min(2) as usize {
                    let mut p = [[0u8; 3]; 16];
                    for (i, c) in p.iter_mut().enumerate() {
                        for (k, v) in c.iter_mut().enumerate() {
                            *v = data[0xAC8 + bank * 48 + i * 3 + k];
                            if *v > 63 {
                                return Err(format!("原檔 {} 的色盤錯誤", s.file));
                            }
                        }
                    }
                    palettes.insert((s.character, bank as u8), p);
                }
            }
            sources.insert((s.character, victory), data);
        }
        let mut alternate = HashMap::new();
        match read_original(orig, "MAN.COL") {
            Ok(data) => {
                if sha256(&data) != hex32(ALTERNATE_SHA256)? || data.iter().any(|&v| v > 63) {
                    return Err("MAN.COL 不符".into());
                }
                for c in 0..11u8 {
                    if palettes.contains_key(&(c, 0)) {
                        let mut p = [[0u8; 3]; 16];
                        for (i, col) in p.iter_mut().enumerate() {
                            col.copy_from_slice(&data[c as usize * 48 + i * 3..c as usize * 48 + i * 3 + 3]);
                        }
                        alternate.insert(c, p);
                    }
                }
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {}
            Err(e) => return Err(format!("MAN.COL：{e}")),
        }
        let mut atlas_index = HashMap::new();
        let mut total = 0u64;
        for (i, a) in m.atlases.iter().enumerate() {
            if atlas_index.insert(a.file.clone(), i).is_some() || a.width == 0 || a.height == 0 {
                return Err("角色圖集重複或尺寸錯誤".into());
            }
            if a.width > 4096 || a.height > 4096 {
                return Err("角色圖集尺寸錯誤".into());
            }
            total += a.width as u64 * a.height as u64;
            if total > 128 << 20 {
                return Err("角色圖集超過記憶體限制".into());
            }
            hex32(&a.sha256)?;
            art_path(&cdir, &a.file)?;
        }
        let mut poses = Vec::with_capacity(m.poses.len());
        let mut index = HashMap::new();
        for p in &m.poses {
            let victory = match p.source_bank.as_str() {
                "" | "normal" => false,
                "victory" => true,
                _ => return Err("角色姿態群組錯誤".into()),
            };
            if p.slot >= 72 || p.palette_bank as u32 >= m.version.min(2) || (victory && p.palette_bank != 0) {
                return Err("角色姿態編號錯誤".into());
            }
            let kind = if victory { 2 } else { p.palette_bank };
            let data = sources.get(&(p.character, victory)).ok_or("角色姿態缺少來源")?;
            if !sources.contains_key(&(p.character, false)) {
                return Err("角色姿態缺少一般來源".into());
            }
            let atlas = *atlas_index.get(&p.atlas).ok_or("角色姿態的圖集不存在")?;
            let (table, payload) = if victory { (0x60, 0x180) } else { (0xB28, 0xC48) };
            let ptr = table + p.slot as usize * 4;
            let seg = u16::from_le_bytes([data[ptr], data[ptr + 1]]) as usize;
            let off = u16::from_le_bytes([data[ptr + 2], data[ptr + 3]]) as usize;
            let offset = payload + seg * 16 + off;
            if offset + 2 > data.len() {
                return Err("角色原始指標越界".into());
            }
            let (w, h) = (data[offset], data[offset + 1]);
            let end = offset + 2 + (w as usize).div_ceil(2) * h as usize;
            let sha = hex32(&p.source_sha256)?;
            if w == 0 || h == 0 || end > data.len() || (w, h) != (p.width, p.height) || offset != p.source_offset {
                return Err("角色姿態來源不符".into());
            }
            if sha256(&data[offset..end]) != sha {
                return Err("角色姿態來源 SHA-256 不符".into());
            }
            let [x0, y0, x1, y1] = p.rect;
            let a = &m.atlases[atlas];
            if x0 >= x1 || y0 >= y1 || x1 > a.width || y1 > a.height {
                return Err("角色圖集矩形越界".into());
            }
            let used = used_colours(&data[offset..end]);
            let secondary_main = !victory
                && p.palette_bank == 0
                && used != 0
                && match (palettes.get(&(p.character, 0)), palettes.get(&(p.character, 1))) {
                    (Some(base), Some(second)) => !(1..16).any(|i| {
                        (i + 1..16).any(|j| {
                            used & (1 << i) != 0 && used & (1 << j) != 0 && base[i] == base[j] && second[i] != second[j]
                        })
                    }),
                    _ => false,
                };
            if index.insert((p.character, p.slot, kind), poses.len()).is_some() {
                return Err("角色姿態重複".into());
            }
            poses.push(Pose {
                character: p.character,
                victory,
                palette: p.palette_bank,
                slot: p.slot,
                width: w,
                height: h,
                source_sha256: sha,
                atlas,
                rect: p.rect,
                used,
                secondary_main,
            });
        }
        let shadow = original(orig, "SHADOW.XLP", shadows::SOURCE_SHA256)
            .and_then(|x| ShadowArt::new(x, &original(orig, "BOARD.COL", shadows::BOARD_COL_SHA256)?));
        Ok(Assets { dir: dir.to_path_buf(), backgrounds, atlases: m.atlases, poses, index, palettes, alternate, tables, shadow, hud: HudArt::load(orig), banners: BannerArt::load(orig), screens: ScreenManifest::load(dir), screen_refs: ScreenRefs::load(orig) })
    }

    /// (角色, 圖號, 群組) 的姿態。`kind` 0／1 是一般圖檔的色盤組，2 是勝利圖檔。
    pub fn pose(&self, character: u8, slot: u8, kind: u8) -> Option<usize> {
        self.index.get(&(character, slot, kind)).copied()
    }

    /// 角色用到的圖集。
    pub fn character_atlases(&self, character: u8) -> Vec<usize> {
        let mut out: Vec<usize> = self.poses.iter().filter(|p| p.character == character).map(|p| p.atlas).collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    pub fn background_by_reference(&self, sha: &[u8; 32]) -> Option<&BackgroundDef> {
        self.backgrounds.iter().find(|d| hex32(&d.reference_sha256).is_ok_and(|r| &r == sha))
    }

    pub fn palette_sha(def: &BackgroundDef) -> [u8; 32] {
        hex32(&def.palette_sha256).unwrap_or([0; 32])
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn background_definitions_cover_eleven_scenes() {
        let defs = background_defs().unwrap();
        assert_eq!(defs.len(), 11);
        assert!(defs.iter().all(|d| d.image_width >= 960 && d.image_height >= 600));
    }

    #[test]
    fn art_paths_stay_inside() {
        let d = Path::new("/a");
        assert!(art_path(d, "candidates/dojo.png").is_ok());
        for bad in ["", "../x.png", "a/../../b", "/etc/passwd", "a\\b", "c:x", "a//b"] {
            assert!(art_path(d, bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn colours_in_packed_image() {
        // 3×2：第一列 1 2 3、第二列 0 0 F（每列 2 byte，第二 byte 的低半位元是補位）。
        let packed = [3, 2, 0x12, 0x30, 0x00, 0xF0];
        assert_eq!(used_colours(&packed), 1 << 1 | 1 << 2 | 1 << 3 | 1 << 15);
    }
}
