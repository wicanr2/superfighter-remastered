//! 虛擬時鐘的 [`Platform`]：時間只在等待時前進，輸入依預定時刻送達。測試與無視窗執行用。

use std::collections::VecDeque;

use crate::host::{Input, Platform, TouchHint};
use crate::screen::Frame;
use crate::sound::Sound;

#[derive(Default)]
pub struct VirtualPlatform {
    now: u64,
    /// 依時刻排序的預定輸入。
    script: VecDeque<(u64, Input)>,
    /// 送出的畫格數與最後一個畫格。
    pub presents: u64,
    pub last: Option<Frame>,
    /// 每個畫格送出時呼叫，可用來存檔或檢查。
    pub on_present: Option<Box<dyn FnMut(u64, &Frame)>>,
    /// 收到的音效命令與時刻。
    pub sounds: Vec<(u64, Sound)>,
    /// 收到的觸控層狀態。
    pub hints: Vec<TouchHint>,
    /// 畫格在視窗中的大小；None 時用預設的 1280×960。
    pub picture: Option<(u32, u32)>,
}

impl VirtualPlatform {
    pub fn new(mut script: Vec<(u64, Input)>) -> Self {
        script.sort_by_key(|&(t, _)| t);
        VirtualPlatform { script: script.into(), ..Default::default() }
    }

    pub fn push(&mut self, at: u64, input: Input) {
        let i = self.script.iter().position(|&(t, _)| t > at).unwrap_or(self.script.len());
        self.script.insert(i, (at, input));
    }
}

impl Platform for VirtualPlatform {
    fn now(&mut self) -> u64 {
        self.now
    }

    fn wait(&mut self, until: u64) -> Vec<Input> {
        let mut out = Vec::new();
        if let Some(&(t, _)) = self.script.front() {
            if t <= until {
                self.now = self.now.max(t);
                while let Some(&(t, i)) = self.script.front() {
                    if t > self.now {
                        break;
                    }
                    out.push(i);
                    self.script.pop_front();
                }
                return out;
            }
        }
        self.now = self.now.max(until);
        out
    }

    fn present(&mut self, frame: &Frame) {
        self.presents += 1;
        if let Some(f) = self.on_present.as_mut() {
            f(self.now, frame);
        }
        self.last = Some(frame.clone());
    }

    fn sound(&mut self, s: Sound) {
        self.sounds.push((self.now, s));
    }

    fn picture_size(&mut self) -> (u32, u32) {
        self.picture.unwrap_or((1280, 960))
    }

    fn touch_hint(&mut self, hint: TouchHint) {
        self.hints.push(hint);
    }
}
