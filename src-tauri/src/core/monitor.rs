//! 轮询调度与变更推送。
//!
//! 单一后台线程负责扫描，UI 与托盘都订阅同一份快照，避免重复读设备。

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::sync::Arc;
use std::time::Duration;

use parking_lot::RwLock;
use tauri::{AppHandle, Emitter};

use super::registry;
use crate::model::Device;

pub const EVENT_DEVICES: &str = "devices://updated";

pub type ChangeHook = Arc<dyn Fn(&[Device]) + Send + Sync>;

pub struct Monitor {
    snapshot: Arc<RwLock<Vec<Device>>>,
    interval: Arc<AtomicU64>,
    kick: Sender<()>,
    kick_rx: Arc<parking_lot::Mutex<Option<std::sync::mpsc::Receiver<()>>>>,
    /// 设备数据变化时才调用（托盘文案、前端刷新推送）
    hook: Arc<RwLock<Option<ChangeHook>>>,
    /// 每轮扫描后都调用，与数据是否变化无关（用于跟随任务栏布局变化重定位面板）
    tick_hook: Arc<RwLock<Option<ChangeHook>>>,
}

impl Monitor {
    pub fn snapshot(&self) -> Vec<Device> {
        self.snapshot.read().clone()
    }

    pub fn set_interval(&self, secs: u64) {
        self.interval.store(secs.max(2), Ordering::Relaxed);
    }

    pub fn interval(&self) -> u64 {
        self.interval.load(Ordering::Relaxed)
    }

    /// 请求立即重新扫描（不阻塞）。
    pub fn trigger(&self) {
        let _ = self.kick.send(());
    }

    pub fn set_hook(&self, hook: ChangeHook) {
        *self.hook.write() = Some(hook);
    }

    pub fn set_tick_hook(&self, hook: ChangeHook) {
        *self.tick_hook.write() = Some(hook);
    }

    pub fn start(&self, app: AppHandle) {
        let snapshot = self.snapshot.clone();
        let interval = self.interval.clone();
        let rx = self
            .kick_rx
            .lock()
            .take()
            .expect("monitor already started");
        let hook = self.hook.clone();
        let tick_hook = self.tick_hook.clone();

        std::thread::Builder::new()
            .name("battery-monitor".into())
            .spawn(move || {
                let mut last_fingerprint = String::new();
                loop {
                    let started = std::time::Instant::now();
                    if let Some(reg) = registry::get() {
                        let devices = reg.scan();
                        let fingerprint = fingerprint_of(&devices);
                        *snapshot.write() = devices.clone();

                        // 每轮都跑：任务栏图标增减会改变任务栏布局，面板需要跟着重定位，
                        // 这与电量数据是否变化无关。放在变化判断之外。
                        if let Some(h) = tick_hook.read().as_ref() {
                            h(&devices);
                        }

                        if fingerprint != last_fingerprint {
                            last_fingerprint = fingerprint;
                            let _ = app.emit(EVENT_DEVICES, &devices);
                            if let Some(h) = hook.read().as_ref() {
                                h(&devices);
                            }
                        }
                    }

                    // 等待下一轮：要么被 trigger 唤醒，要么到期。
                    let base = interval.load(Ordering::Relaxed);
                    let wait = Duration::from_secs(base).saturating_sub(started.elapsed());
                    match rx.recv_timeout(wait.max(Duration::from_millis(200))) {
                        Ok(_) => {
                            // 消费掉积压的多次触发
                            while rx.try_recv().is_ok() {}
                        }
                        Err(RecvTimeoutError::Timeout) => {}
                        Err(RecvTimeoutError::Disconnected) => break,
                    }
                }
            })
            .expect("spawn monitor thread");
    }
}

fn fingerprint_of(devices: &[Device]) -> String {
    // 只对影响展示的字段做指纹，避免 updatedAt 抖动导致无意义推送。
    let mut s = String::with_capacity(devices.len() * 48);
    for d in devices {
        s.push_str(&d.id);
        s.push('|');
        s.push_str(&d.name);
        s.push('|');
        s.push(if d.online { '1' } else { '0' });
        s.push('|');
        if let Some(b) = &d.battery {
            s.push_str(&format!(
                "{:?}:{:?}:{:?}",
                b.level, b.charging, b.voltage_mv
            ));
        }
        s.push(';');
    }
    s
}

pub fn create(interval_secs: u64) -> Monitor {
    let (tx, rx) = mpsc::channel();
    Monitor {
        snapshot: Arc::new(RwLock::new(Vec::new())),
        interval: Arc::new(AtomicU64::new(interval_secs.max(2))),
        kick: tx,
        kick_rx: Arc::new(parking_lot::Mutex::new(Some(rx))),
        hook: Arc::new(RwLock::new(None)),
        tick_hook: Arc::new(RwLock::new(None)),
    }
}
