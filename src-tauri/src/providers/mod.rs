//! 电量数据源注册。
//!
//! 品牌/型号私有协议不再内置编译，全部走 `adapters/` 目录下的 `.rhai` 脚本 ——
//! 用户改协议、加设备都不需要重新编译主程序。
//! 这里只保留跨厂商的通用来源：HID 标准电量、蓝牙 GATT、以及脚本宿主。

pub mod hid;
pub mod mock;

#[cfg(windows)]
pub mod bleio;
#[cfg(windows)]
pub mod bluetooth;
/// 经典蓝牙（BR/EDR）耳机电量：读 Windows 设备属性，与系统设置显示同源。
#[cfg(windows)]
pub mod hfp;
/// 原始 HID 通道读写，内置与脚本适配器共用。
#[cfg(windows)]
pub mod hidio;
/// 脚本适配器：`adapters/` 目录下的 `.rhai` 单文件，运行时加载。
#[cfg(windows)]
pub mod script;

use std::sync::Arc;

use crate::core::BatteryProvider;

/// 重新构建并安装数据源（脚本变更 / AI 落盘后调用）。
pub fn reload_registry() {
    let providers = all();
    crate::core::registry::install(std::sync::Arc::new(crate::core::registry::Registry::new(
        providers,
    )));
}

/// 全部数据源。
///
/// priority 约定（`Registry` 升序仲裁）：
/// - 100..400 品牌私有协议（脚本适配器）
/// - 600      通用 HID 标准电量
/// - 650      经典蓝牙 HFP 属性（与系统设置同源）
/// - 700      蓝牙 BLE GATT
pub fn all() -> Vec<Arc<dyn BatteryProvider>> {
    let mut v: Vec<Arc<dyn BatteryProvider>> = Vec::new();

    #[cfg(windows)]
    {
        v.push(Arc::new(bluetooth::BluetoothProvider::new()));
        v.push(Arc::new(hfp::HfpProvider::new()));

        // 外部脚本适配器：用户/社区放进 adapters/ 目录即可生效
        v.extend(script::load_all());
    }
    v.push(Arc::new(hid::HidProvider::new()));

    // 调试用模拟数据源，需 POWER_MONITOR_MOCK=1
    if std::env::var("POWER_MONITOR_MOCK").ok().as_deref() == Some("1") {
        v.push(Arc::new(mock::MockProvider::new()));
    }

    v
}
