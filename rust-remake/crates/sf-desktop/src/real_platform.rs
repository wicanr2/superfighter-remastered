//! 實際時鐘的 [`Platform`]：遊戲執行緒以它等待，輸入由視窗執行緒經通道送來，畫格放進共用槽。

use std::sync::mpsc::{Receiver, RecvTimeoutError, Sender};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use crate::host::{Input, Platform, TouchHint};
use crate::screen::Frame;
use crate::sound::Sound;

/// 遊戲執行緒放最新畫格、視窗執行緒取用的槽。`fresh` 表示視窗還沒畫過它。
#[derive(Default)]
pub struct FrameSlot {
    pub frame: Frame,
    pub fresh: bool,
    /// 新的視窗標題（前端狀態），視窗執行緒取走後設定。
    pub title: Option<String>,
    /// 畫格在視窗中的大小，視窗執行緒更新；0 表示還不知道。
    pub picture: (u32, u32),
    /// 觸控層要知道的遊戲狀態（規格 056 A2）。
    pub touch: TouchHint,
}

pub struct RealPlatform {
    start: Instant,
    inputs: Receiver<Input>,
    slot: Arc<Mutex<FrameSlot>>,
    /// 有新畫格時通知視窗執行緒重畫。
    notify: Box<dyn FnMut() + Send>,
    closed: bool,
    /// 音訊執行緒的命令通道；沒有音訊輸出時為 `None`。
    sounds: Option<Sender<Sound>>,
}

impl RealPlatform {
    pub fn new(
        inputs: Receiver<Input>,
        slot: Arc<Mutex<FrameSlot>>,
        notify: Box<dyn FnMut() + Send>,
        sounds: Option<Sender<Sound>>,
    ) -> Self {
        RealPlatform { start: Instant::now(), inputs, slot, notify, closed: false, sounds }
    }
}

impl Platform for RealPlatform {
    fn now(&mut self) -> u64 {
        self.start.elapsed().as_micros() as u64
    }

    fn wait(&mut self, until: u64) -> Vec<Input> {
        let mut out = Vec::new();
        let now = self.now();
        if until > now && !self.closed {
            match self.inputs.recv_timeout(Duration::from_micros(until - now)) {
                Ok(i) => out.push(i),
                Err(RecvTimeoutError::Timeout) => {}
                Err(RecvTimeoutError::Disconnected) => self.closed = true,
            }
        }
        while let Ok(i) = self.inputs.try_recv() {
            out.push(i);
        }
        if self.closed {
            // 視窗執行緒已結束：要求停止。
            out.push(Input::Quit);
        }
        out
    }

    fn present(&mut self, frame: &Frame) {
        {
            let mut s = self.slot.lock().unwrap();
            s.frame.pixels.copy_from_slice(&frame.pixels);
            s.frame.border = frame.border;
            s.frame.fallback = frame.fallback;
            s.frame.overlay = frame.overlay.clone();
            s.frame.hd = frame.hd.clone();
            s.fresh = true;
        }
        (self.notify)();
    }

    fn status(&mut self, text: &str) {
        eprintln!("狀態：{text}");
        self.slot.lock().unwrap().title = Some(text.to_string());
        (self.notify)();
    }

    fn touch_hint(&mut self, hint: TouchHint) {
        self.slot.lock().unwrap().touch = hint;
        (self.notify)();
    }

    fn picture_size(&mut self) -> (u32, u32) {
        match self.slot.lock().unwrap().picture {
            (0, _) | (_, 0) => (960, 720),
            p => p,
        }
    }

    fn sound(&mut self, s: Sound) {
        if let Some(tx) = &self.sounds {
            if tx.send(s).is_err() {
                self.sounds = None;
            }
        }
    }
}
