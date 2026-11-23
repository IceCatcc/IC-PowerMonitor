//! 电量数据源注册。

pub mod atk;
pub mod hid;
pub mod inzone;
pub mod mock;

#[cfg(windows)]
pub mod bluetooth;

use std::sync::Arc;

use crate::core::BatteryProvider;

/// 全部内置 provider。
///
/// 品牌/型号适配器（罗技 HID++、雷蛇、赛睿…）在此加入，priority 设为 < 500，
/// 即可优先拦截自家设备；通用协议保持 500+。
pub fn all() -> Vec<Arc<dyn BatteryProvider>> {
    let mut v: Vec<Arc<dyn BatteryProvider>> = Vec::new();

    #[cfg(windows)]
    {
        v.push(Arc::new(inzone::InzoneProvider::new()));
        v.push(Arc::new(atk::AtkProvider::new()));
        v.push(Arc::new(bluetooth::BluetoothProvider::new()));
    }
    v.push(Arc::new(hid::HidProvider::new()));

    // 调试用模拟数据源，需 POWER_MONITOR_MOCK=1
    if std::env::var("POWER_MONITOR_MOCK").ok().as_deref() == Some("1") {
        v.push(Arc::new(mock::MockProvider::new()));
    }

    v
}
