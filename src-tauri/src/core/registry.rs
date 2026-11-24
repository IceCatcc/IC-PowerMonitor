//! Provider 注册表与仲裁逻辑。

use std::collections::HashMap;
use std::sync::{Arc, LazyLock};

use parking_lot::RwLock;

use super::BatteryProvider;
use crate::model::{BatteryInfo, Device, RawDevice};

/// 上一次成功读到的电量。设备休眠/偶发超时时沿用，避免界面在百分比和 "--" 之间闪。
/// 键是设备 id；设备不再被枚举到时会自动消失（读完就清理）。
static LAST_GOOD: LazyLock<parking_lot::Mutex<HashMap<String, BatteryInfo>>> =
    LazyLock::new(|| parking_lot::Mutex::new(HashMap::new()));

pub struct Registry {
    providers: Vec<Arc<dyn BatteryProvider>>,
    /// 设备 id -> (provider 下标, 原始设备)。能力查询/下发时按 id 找回 provider。
    raw_map: RwLock<HashMap<String, (usize, RawDevice)>>,
}

impl Registry {
    pub fn new(mut providers: Vec<Arc<dyn BatteryProvider>>) -> Self {
        providers.sort_by_key(|p| p.priority());
        Self {
            providers,
            raw_map: RwLock::new(HashMap::new()),
        }
    }

    /// 按 id 找回当初枚举/接管它的 provider 与原始设备。
    pub fn device_provider(&self, id: &str) -> Option<(Arc<dyn BatteryProvider>, RawDevice)> {
        let (idx, raw) = self.raw_map.read().get(id).cloned()?;
        Some((self.providers[idx].clone(), raw))
    }

    pub fn providers(&self) -> &[Arc<dyn BatteryProvider>] {
        &self.providers
    }

    /// 扫描全部 provider，去重后返回设备快照。
    ///
    /// 去重规则：同一 `id` 只保留最高优先级 provider 的枚举结果。
    pub fn scan(&self) -> Vec<Device> {
        let mut raws: Vec<RawDevice> = Vec::new();
        let mut owners: Vec<usize> = Vec::new();
        let mut seen: Vec<String> = Vec::new();

        for (pi, p) in self.providers.iter().enumerate() {
            for dev in p.enumerate() {
                if seen.iter().any(|s| s == &dev.id) {
                    continue;
                }
                seen.push(dev.id.clone());
                owners.push(pi);
                raws.push(dev);
            }
        }

        let mut out = Vec::with_capacity(raws.len());
        for (raw_idx, raw) in raws.iter().enumerate() {
            // 找出应该接管该设备的 provider：品牌适配器优先，否则按优先级逐个试读。
            let mut battery: Option<BatteryInfo> = None;
            let mut owner = String::from("none");
            let mut owner_priority = u16::MAX;

            let mut ordered: Vec<(usize, &Arc<dyn BatteryProvider>)> = self
                .providers
                .iter()
                .enumerate()
                .collect();
            ordered.sort_by_key(|(_, p)| p.priority());

            for (oi, p) in ordered {
                if p.claims(raw) {
                    owner = p.id().to_string();
                    owner_priority = p.priority();
                    if let Some(b) = p.read_battery(raw) {
                        battery = Some(b);
                    }
                    // 认领后不再让通用协议插手，避免误读。
                    owners[raw_idx] = oi;
                    break;
                }
                if let Some(b) = p.read_battery(raw) {
                    owner = p.id().to_string();
                    owner_priority = p.priority();
                    battery = Some(b);
                    owners[raw_idx] = oi;
                    break;
                }
            }

            // 本轮没读到（设备休眠、瞬时超时）就沿用上一次的值，
            // 否则界面每次刷新都会在数字和 "--" 之间跳。
            let battery = match battery {
                Some(b) => {
                    LAST_GOOD.lock().insert(raw.id.clone(), b.clone());
                    Some(b)
                }
                None => LAST_GOOD.lock().get(&raw.id).cloned(),
            };

            out.push((
                Device {
                    id: raw.id.clone(),
                    name: raw.name.clone(),
                    kind: raw.kind,
                    transport: raw.transport,
                    vendor: raw.vendor.clone(),
                    model: raw.model.clone(),
                    online: battery.is_some(),
                    battery,
                    provider: owner,
                },
                owner_priority,
            ));
        }

        // 同一物理外设常被多个来源看到（如 BLE 耳机同时出现在 HID 与 GATT 列表），
        // 按名称归并，保留"有电量且优先级更高"的那条。
        let mut merged: Vec<(Device, u16)> = Vec::with_capacity(out.len());
        for (dev, prio) in out {
            if let Some(existing) = merged
                .iter_mut()
                .find(|(e, _)| e.name.eq_ignore_ascii_case(&dev.name))
            {
                let old_has = existing.0.battery.is_some();
                let new_has = dev.battery.is_some();
                if (new_has && !old_has) || (new_has == old_has && prio < existing.1) {
                    *existing = (dev, prio);
                }
                continue;
            }
            merged.push((dev, prio));
        }

        let mut out: Vec<Device> = merged.into_iter().map(|(d, _)| d).collect();

        {
            let alive: Vec<String> = out.iter().map(|d| d.id.clone()).collect();
            LAST_GOOD.lock().retain(|k, _| alive.iter().any(|a| a == k));
            let mut map = self.raw_map.write();
            map.retain(|k, _| alive.iter().any(|a| a == k));
            for (i, raw) in raws.iter().enumerate() {
                map.insert(raw.id.clone(), (owners[i], raw.clone()));
            }
        }

        // 在线且有电量的排前面，其次按名称。
        out.sort_by(|a, b| {
            b.online
                .cmp(&a.online)
                .then_with(|| kind_rank(a.kind).cmp(&kind_rank(b.kind)))
                .then_with(|| a.name.to_lowercase().cmp(&b.name.to_lowercase()))
        });
        out
    }
}

fn kind_rank(k: crate::model::DeviceKind) -> u8 {
    use crate::model::DeviceKind::*;
    match k {
        Mouse => 0,
        Keyboard => 1,
        Headset => 2,
        Gamepad => 3,
        Speaker => 4,
        Pen => 5,
        Other => 6,
    }
}

/// 全局单例，供 Tauri 命令访问。
static REGISTRY: RwLock<Option<Arc<Registry>>> = RwLock::new(None);

pub fn install(reg: Arc<Registry>) {
    *REGISTRY.write() = Some(reg);
}

pub fn get() -> Option<Arc<Registry>> {
    REGISTRY.read().clone()
}
