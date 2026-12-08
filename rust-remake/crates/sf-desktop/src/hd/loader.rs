//! 背景執行緒解碼 HD 圖：背景依場景、角色依編號、整張畫面依種類整組載入。全部角色的姿態解碼後
//! 約 240 MiB，所以只載對戰用到的角色。載入中或失敗時，呈現層退回原貌。

use std::collections::HashMap;
use std::sync::mpsc::{channel, Receiver, Sender};
use std::sync::Arc;

use super::assets::{read_art, Assets};
use super::image::{decode_png, resize, Rgba};
use super::screens;

pub enum Request {
    Background(u8),
    Character(u8),
    /// 把場景背景縮成寬 × 高（隨視窗大小；在這裡做，畫面不停頓）。
    Scale(u8, Arc<Rgba>, u32, u32),
    /// 整張畫面用的 HD 美術（依鍵）。
    ScreenImages(Vec<String>),
    /// 把整張畫面的美術縮成（寬, 高）。
    ScaleScreen(Vec<(String, Arc<Rgba>, u32, u32)>),
}

pub enum Loaded {
    Background(u8, Result<Arc<Rgba>, String>),
    /// 姿態編號 → 圖集中裁出的原稿。
    Character(u8, Result<HashMap<usize, Arc<Rgba>>, String>),
    Scaled(u8, u32, u32, Arc<Rgba>),
    ScreenImages(Vec<(String, Result<Arc<Rgba>, String>)>),
    ScreenScaled(Vec<((String, u32, u32), Arc<Rgba>)>),
}

pub fn spawn(assets: Arc<Assets>) -> (Sender<Request>, Receiver<Loaded>) {
    let (tx, requests) = channel::<Request>();
    let (done, rx) = channel::<Loaded>();
    std::thread::Builder::new()
        .name("hd-loader".into())
        .spawn(move || {
            for r in requests {
                let out = match r {
                    Request::Background(s) => Loaded::Background(s, background(&assets, s)),
                    Request::Character(c) => Loaded::Character(c, character(&assets, c)),
                    Request::Scale(s, img, w, h) => Loaded::Scaled(s, w, h, Arc::new(resize(&img, w, h))),
                    Request::ScreenImages(keys) => Loaded::ScreenImages(screen_images(&assets, &keys)),
                    Request::ScaleScreen(needs) => {
                        Loaded::ScreenScaled(needs.into_iter().map(|(key, img, sw, sh)| ((key, sw, sh), Arc::new(resize(&img, sw, sh)))).collect())
                    }
                };
                if done.send(out).is_err() {
                    return;
                }
            }
        })
        .expect("HD 載入執行緒");
    (tx, rx)
}

fn background(a: &Assets, scene: u8) -> Result<Arc<Rgba>, String> {
    let d = a.backgrounds.iter().find(|d| d.scene == scene).ok_or("沒有這個場景")?;
    let bytes = read_art(&a.dir, &d.image_file, &d.image_sha256, 32 << 20)?;
    let img = decode_png(&bytes, 4096)?;
    if (img.w, img.h) != (d.image_width, d.image_height) {
        return Err(format!("{}：實際尺寸不符", d.image_file));
    }
    Ok(Arc::new(img))
}

fn character(a: &Assets, c: u8) -> Result<HashMap<usize, Arc<Rgba>>, String> {
    let dir = a.dir.join("characters");
    let mut out = HashMap::new();
    for atlas in a.character_atlases(c) {
        let def = &a.atlases[atlas];
        let bytes = read_art(&dir, &def.file, &def.sha256, 32 << 20)?;
        let img = decode_png(&bytes, 4096)?;
        if (img.w, img.h) != (def.width, def.height) {
            return Err(format!("{}：實際尺寸不符", def.file));
        }
        for (i, p) in a.poses.iter().enumerate() {
            if p.character != c || p.atlas != atlas {
                continue;
            }
            let [x0, y0, x1, y1] = p.rect;
            let crop = img.crop(x0, y0, x1, y1);
            // Go 版的檢查：矩形內要有不透明的圖，也要有透明區。
            let opaque = crop.px.iter().any(|&q| q >> 24 >= 0x80);
            let clear = crop.px.iter().any(|&q| q >> 24 == 0);
            if !opaque || !clear {
                return Err(format!("{}：姿態矩形缺少圖像或透明區", def.file));
            }
            out.insert(i, Arc::new(crop));
        }
    }
    if out.is_empty() {
        return Err("沒有這名角色的姿態".into());
    }
    Ok(out)
}

fn screen_images(a: &Assets, keys: &[String]) -> Vec<(String, Result<Arc<Rgba>, String>)> {
    match a.screens.as_ref() {
        Ok(manifest) => screens::load_images(&a.dir, manifest, &a.screen_refs, keys),
        Err(e) => keys.iter().map(|k| (k.clone(), Err(e.clone()))).collect(),
    }
}
