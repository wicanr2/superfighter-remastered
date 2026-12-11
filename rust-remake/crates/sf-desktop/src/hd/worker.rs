//! 另一執行緒的 HD 合成（規格 058）。模擬執行緒送出合成工作；合成執行緒每次取最新的一份畫，
//! 較舊、還沒開始的略過。結果在模擬執行緒送畫面時收下。
//!
//! 「段」是一連串可以顯示 HD 的畫格。這一格退回原貌時結束一段：之前送出的工作不畫，
//! 畫好的結果不用，所以退回原貌之後不會再顯示退回之前的畫格。

use std::sync::atomic::{AtomicU64, Ordering::Relaxed};
use std::sync::mpsc::{channel, Receiver, Sender, TryRecvError};
use std::sync::Arc;

use super::Picture;

struct Work<J> {
    id: u64,
    epoch: u64,
    job: J,
}

/// 畫好的一份工作。
pub(super) struct Done<J> {
    pub id: u64,
    pub job: J,
    pub result: Result<Arc<Picture>, String>,
    /// 畫這一份花的時間（微秒）。
    pub us: u64,
}

pub(super) struct Worker<J> {
    tx: Sender<Work<J>>,
    rx: Receiver<(u64, Done<J>)>,
    /// 目前的段。合成執行緒讀它，略過較舊段的工作。
    epoch: Arc<AtomicU64>,
    /// 沒畫就被較新的工作取代，或所屬的段已結束而略過的工作數。
    skipped: Arc<AtomicU64>,
    next: u64,
    /// 目前段最近送出、最近收到結果的工作編號。
    sent: Option<u64>,
    done: Option<u64>,
    /// 合成執行緒已結束。
    stopped: bool,
}

impl<J: Send + 'static> Worker<J> {
    pub fn spawn(name: &str, mut paint: impl FnMut(&J) -> Result<Picture, String> + Send + 'static) -> Self {
        let (tx, jobs) = channel::<Work<J>>();
        let (results, rx) = channel();
        let epoch = Arc::new(AtomicU64::new(0));
        let skipped = Arc::new(AtomicU64::new(0));
        let (current, count) = (epoch.clone(), skipped.clone());
        std::thread::Builder::new()
            .name(name.into())
            .spawn(move || {
                // 送出端（Hd）丟掉時結束。
                while let Ok(mut w) = jobs.recv() {
                    while let Ok(newer) = jobs.try_recv() {
                        count.fetch_add(1, Relaxed);
                        w = newer;
                    }
                    if w.epoch != current.load(Relaxed) {
                        count.fetch_add(1, Relaxed);
                        continue;
                    }
                    let t = std::time::Instant::now();
                    let result = paint(&w.job).map(Arc::new);
                    let us = t.elapsed().as_micros() as u64;
                    if results.send((w.epoch, Done { id: w.id, job: w.job, result, us })).is_err() {
                        return;
                    }
                }
            })
            .expect("HD 合成執行緒");
        Worker { tx, rx, epoch, skipped, next: 0, sent: None, done: None, stopped: false }
    }

    /// 在目前段送出一份工作。
    pub fn submit(&mut self, job: J) {
        self.next += 1;
        if self.tx.send(Work { id: self.next, epoch: self.epoch.load(Relaxed), job }).is_err() {
            self.stopped = true;
        }
        self.sent = Some(self.next);
    }

    /// 收下目前段畫好的工作，依完成順序（編號遞增）；其他段的丟掉。
    pub fn collect(&mut self) -> Vec<Done<J>> {
        let now = self.epoch.load(Relaxed);
        let mut out = Vec::new();
        loop {
            match self.rx.try_recv() {
                Ok((e, d)) if e == now => {
                    self.done = Some(d.id);
                    out.push(d);
                }
                Ok(_) => {}
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    self.stopped = true;
                    break;
                }
            }
        }
        out
    }

    /// 結束目前段。
    pub fn reset(&mut self) {
        self.epoch.fetch_add(1, Relaxed);
        self.sent = None;
        self.done = None;
    }

    /// 目前段最近送出的工作還沒有結果。
    pub fn waiting(&self) -> bool {
        !self.stopped && self.sent.is_some() && self.sent != self.done
    }

    pub fn skipped(&self) -> u64 {
        self.skipped.load(Relaxed)
    }

    pub fn stopped(&self) -> bool {
        self.stopped
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc::sync_channel;
    use std::time::{Duration, Instant};

    /// 假畫圖：開始畫時回報工作值，等測試放行才完成；畫格只有一點，值等於工作值。
    fn gated() -> (Worker<u32>, Receiver<u32>, Sender<()>) {
        let (started, starts) = channel();
        let (go, gate) = channel::<()>();
        let w = Worker::spawn("hd-paint-test", move |&j: &u32| {
            started.send(j).unwrap();
            gate.recv().map_err(|e| e.to_string())?;
            Ok(Picture { w: 1, h: 1, px: vec![j] })
        });
        (w, starts, go)
    }

    fn wait_done(w: &mut Worker<u32>, n: usize) -> Vec<Done<u32>> {
        let end = Instant::now() + Duration::from_secs(10);
        let mut out = Vec::new();
        while out.len() < n {
            out.extend(w.collect());
            assert!(Instant::now() < end, "10 秒內沒有收到 {n} 個結果");
            std::thread::sleep(Duration::from_millis(1));
        }
        out
    }

    #[test]
    fn paints_only_the_newest_job() {
        let (mut w, starts, go) = gated();
        w.submit(1);
        assert_eq!(starts.recv_timeout(Duration::from_secs(10)), Ok(1));
        // 畫 1 的期間送出 2–5：只畫 5。
        for j in 2..=5 {
            w.submit(j);
        }
        assert!(w.waiting());
        go.send(()).unwrap();
        assert_eq!(starts.recv_timeout(Duration::from_secs(10)), Ok(5));
        go.send(()).unwrap();
        let done = wait_done(&mut w, 2);
        let got: Vec<(u64, u32, u32)> = done.iter().map(|d| (d.id, d.job, d.result.as_ref().unwrap().px[0])).collect();
        assert_eq!(got, [(1, 1, 1), (5, 5, 5)]);
        assert_eq!(w.skipped(), 3);
        assert!(!w.waiting());
    }

    #[test]
    fn reset_drops_old_jobs_and_results() {
        let (mut w, starts, go) = gated();
        w.submit(1);
        assert_eq!(starts.recv_timeout(Duration::from_secs(10)), Ok(1));
        w.submit(2);
        // 畫 1 的期間結束這一段：1 的結果不用，2 不畫。
        w.reset();
        assert!(!w.waiting());
        w.submit(3);
        assert!(w.waiting());
        go.send(()).unwrap();
        assert_eq!(starts.recv_timeout(Duration::from_secs(10)), Ok(3));
        go.send(()).unwrap();
        let done = wait_done(&mut w, 1);
        assert_eq!(done.iter().map(|d| d.job).collect::<Vec<_>>(), [3]);
        assert_eq!(w.skipped(), 1);
        assert!(!w.waiting());
        // 不會再收到 1。
        std::thread::sleep(Duration::from_millis(20));
        assert!(w.collect().is_empty());
    }

    #[test]
    fn stopped_thread_is_reported() {
        let (gate_tx, gate) = sync_channel::<()>(0);
        let mut w = Worker::spawn("hd-paint-test", move |_: &u32| -> Result<Picture, String> {
            let _ = gate.recv();
            panic!("測試：合成執行緒崩潰");
        });
        w.submit(1);
        let _ = gate_tx.send(());
        let end = Instant::now() + Duration::from_secs(10);
        while !w.stopped() {
            w.collect();
            assert!(Instant::now() < end, "沒有發現合成執行緒結束");
            std::thread::sleep(Duration::from_millis(1));
        }
        assert!(!w.waiting());
    }
}
