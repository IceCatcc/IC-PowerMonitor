# 新增设备适配器

品牌 / 型号私有协议**一律走脚本**，不再编进程序：

| 方式 | 适用 | 代价 | 文档 |
|---|---|---|---|
| **脚本适配器**（默认） | 一切走 HID 通道的私有协议 | 写一个 `.rhai` 文件，放进 `adapters/` | [ADAPTER_SCRIPTS.md](ADAPTER_SCRIPTS.md) |
| **内置适配器**（例外） | 需要脚本拿不到的能力：BLE GATT、WMI、厂商 SDK、注册表 | 改 Rust 代码 + 重新编译 | 本文 |

目前内置的只有跨厂商通用来源：`hid.generic`（HID 标准电量）与 `ble.gatt`（蓝牙 GATT）。
ATK / VXE / VGN、Sony INZONE 等品牌适配器都已迁移为 `adapters/` 下的脚本。

脚本开发不需要编译环境，也不需要安装主程序 —— 单文件 `adapter_probe.exe`（约 3 MB，免安装）即可完成设备枚举、协议试探、读数验证全流程。构建方式：

```bash
cd src-tauri
cargo build --release --bin adapter_probe
```

---

仅在确实需要新平台能力时，才按下面的方式写内置 provider。

Core 只认 `BatteryProvider` 接口，实现放在 `src-tauri/src/providers/` 下。

## 1. 接口

```rust
pub trait BatteryProvider: Send + Sync {
    fn id(&self) -> &'static str;              // 稳定唯一 id，如 "logitech.hidpp"
    fn display_name(&self) -> &'static str;    // UI 展示名
    fn priority(&self) -> u16 { 500 }          // 越小越先尝试
    fn enumerate(&self) -> Vec<RawDevice>;     // 发现设备（要快，会被周期性调用）
    fn read_battery(&self, dev: &RawDevice) -> Option<BatteryInfo>;
    fn claims(&self, _dev: &RawDevice) -> bool { false }  // 是否独占该设备
}
```

## 2. 仲裁规则

`Registry::scan()` 按 `priority` 升序遍历：

1. 某个 provider `claims(dev) == true` → 由它接管，**不再询问通用协议**（即使读取失败也不会回退）。
2. 否则第一个 `read_battery` 返回 `Some` 的 provider 胜出。
3. 结果按设备名归并：同名设备保留"有电量且优先级更高"的一条。

内置优先级参考：品牌适配器建议 `100..400`，HID 通用 `600`，BLE GATT `700`，脚本适配器按元数据 `@priority`。

## 3. 最小实现（以罗技 HID++ 为例）

> 提醒：HID++ 走的是纯 HID 通道，**正常情况下应该写成 `.rhai` 脚本**，见
> [ADAPTER_SCRIPTS.md](ADAPTER_SCRIPTS.md)。下面只是内置 provider 的写法示例，
> 用于确实需要 Rust 侧能力（调用厂商 DLL、读注册表、走 GATT）的场景。

```rust
// src-tauri/src/providers/logitech.rs
use crate::core::BatteryProvider;
use crate::model::{BatteryInfo, RawDevice};

pub struct LogitechHidpp;

impl BatteryProvider for LogitechHidpp {
    fn id(&self) -> &'static str { "logitech.hidpp" }
    fn display_name(&self) -> &'static str { "罗技 HID++" }
    fn priority(&self) -> u16 { 200 }

    // 只接管罗技自家设备，避免误读其他 HID 设备
    fn claims(&self, dev: &RawDevice) -> bool {
        dev.vendor_id == Some(0x046D)
    }

    fn enumerate(&self) -> Vec<RawDevice> {
        // 复用 HID 枚举结果，过滤出支持 HID++ 的接口（report id 0x11 长报文）
        crate::providers::hid::enumerate_raw()
            .into_iter()
            .filter(|d| d.vendor_id == Some(0x046D))
            .collect()
    }

    fn read_battery(&self, dev: &RawDevice) -> Option<BatteryInfo> {
        // 1) 打开设备写句柄
        // 2) 发 feature 0x0000 (Root) getFeature(0x1004)
        // 3) feature 0x1004 (UnifiedBattery) getBatteryLevelStatus
        //    返回 (state_of_charge, level, charging)
        // 也可退回 feature 0x1000 (BatteryVoltage) → 电压转百分比
        read_hidpp_level(&dev.address)
    }
}
```

## 4. 注册

```rust
// src-tauri/src/providers/mod.rs
pub fn all() -> Vec<Arc<dyn BatteryProvider>> {
    let mut v: Vec<Arc<dyn BatteryProvider>> = Vec::new();
    #[cfg(windows)]
    { v.push(Arc::new(bluetooth::BluetoothProvider::new())); }
    v.push(Arc::new(hid::HidProvider::new()));
    v.push(Arc::new(logitech::LogitechHidpp));   // 追加这一行
    v
}
```

前端、托盘、设置页无需改动：新 provider 的 `id` 会自动出现在「关于 → 已注册数据源」。

## 5. 调试建议

- 设备名来自 `HidD_GetProductString`，为空时退化为 `HID 设备 VID:PID`，可据此反查。
- `RawDevice::address` 是 HID 设备接口路径（`\\?\hid#vid_046d&pid_...`）或 BLE 设备 Id，适配器直接用它打开句柄。
- 读数失败返回 `None` 即可，不要 panic：Provider 运行在后台轮询线程里。
