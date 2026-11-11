//! 模拟数据源：仅用于开发调试 UI/托盘，需显式开启：
//!
//! ```text
//! set POWER_MONITOR_MOCK=1 && npm run tauri dev
//! ```
//!
//! 生产环境不会注册（见 `providers::all()`）。

use std::sync::atomic::{AtomicU32, Ordering};

use crate::core::BatteryProvider;
use crate::model::{now_ms, BatteryInfo, DeviceKind, RawDevice, Transport};

pub struct MockProvider {
    tick: AtomicU32,
}

impl MockProvider {
    pub fn new() -> Self {
        Self {
            tick: AtomicU32::new(0),
        }
    }

    fn devices() -> Vec<(RawDevice, u8, bool)> {
        vec![
            (
                {
                    let mut d = RawDevice::new("mock:mouse", "Aurora X1 Wireless", "mock");
                    d.kind = DeviceKind::Mouse;
                    d.transport = Transport::Wireless2g4;
                    d.vendor = Some("Mock".to_string());
                    d.model = Some("X1".into());
                    d
                },
                72,
                false,
            ),
            (
                {
                    let mut d = RawDevice::new("mock:keyboard", "Nimbus 75 HE", "mock");
                    d.kind = DeviceKind::Keyboard;
                    d.transport = Transport::BluetoothLe;
                    d.vendor = Some("Mock".to_string());
                    d.model = Some("N75".into());
                    d
                },
                28,
                false,
            ),
            (
                {
                    let mut d = RawDevice::new("mock:headset", "Studio Pro ANC", "mock");
                    d.kind = DeviceKind::Headset;
                    d.transport = Transport::Bluetooth;
                    d.vendor = Some("Mock".to_string());
                    d.model = Some("SP-ANC".into());
                    d
                },
                96,
                true,
            ),
        ]
    }
}

impl BatteryProvider for MockProvider {
    fn id(&self) -> &'static str {
        "mock"
    }

    fn display_name(&self) -> &'static str {
        "模拟数据源（调试）"
    }

    fn priority(&self) -> u16 {
        9999
    }

    fn enumerate(&self) -> Vec<RawDevice> {
        Self::devices().into_iter().map(|(d, _, _)| d).collect()
    }

    fn read_battery(&self, dev: &RawDevice) -> Option<BatteryInfo> {
        // 每轮轻微衰减，便于观察 UI 变化与托盘重绘。
        let tick = self.tick.fetch_add(1, Ordering::Relaxed);
        let drift = (tick / 6) % 4;

        let (_, base, charging) = Self::devices()
            .into_iter()
            .find(|(d, _, _)| d.id == dev.id)?;

        let level = base.saturating_sub(drift as u8).max(5);
        let mut b = BatteryInfo::now(Some(level), "mock");
        b.charging = Some(charging);
        b.updated_at = now_ms();
        Some(b)
    }
}
