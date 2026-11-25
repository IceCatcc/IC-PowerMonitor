//! 设备探测数据收集：喂给 LLM 的「现场情报」。

use serde_json::{json, Value};

use crate::providers::{bleio, hid};

/// 收集本机全部可探测信息，返回紧凑 JSON。
///
/// HID 不含 address —— 脚本里的 `dev.address` 运行时才有，放进去只会烧 token。
pub fn collect() -> Value {
    json!({
        "hid": hid_table(),
        "ble": ble_table(),
        "adapters": loaded_adapters(),
    })
}

/// 按 VID:PID 把同一物理设备的多个 HID 接口合并成一条。
///
/// 一个外设常同时暴露多个接口（如键盘的普通通道 + 私有 0xFF60 通道）。
/// 让 AI 自己从 `channels` 里挑，用户不需要知道"通道"这回事。
fn hid_table() -> Vec<Value> {
    let mut devices: Vec<(String, Value)> = Vec::new();

    for (d, c) in hid::enumerate_endpoints() {
        let vid = d.vendor_id.unwrap_or(0);
        let pid = d.product_id.unwrap_or(0);
        let key = format!("{vid}:{pid}");
        let channel = json!({
            "usagePage": format!("0x{:04X}", c.usage_page),
            "inLen": c.input_report_len,
            "outLen": c.output_report_len,
            "transport": d.transport.label(),
        });

        if let Some((_, entry)) = devices.iter_mut().find(|(k, _)| *k == key) {
            entry["channels"].as_array_mut().unwrap().push(channel);
        } else {
            devices.push((
                key,
                json!({
                    "name": d.name,
                    "vid": format!("0x{vid:04X}"),
                    "pid": format!("0x{pid:04X}"),
                    "transport": d.transport.label(),
                    "channels": [channel],
                }),
            ));
        }
    }

    devices.into_iter().map(|(_, v)| v).collect()
}

fn ble_table() -> Vec<Value> {
    bleio::enumerate()
        .into_iter()
        .map(|d| {
            let services = bleio::list_services(&d.address).unwrap_or_default();
            let tree: Vec<Value> = services
                .iter()
                .take(20)
                .map(|s| {
                    let chars = bleio::list_characteristics(&d.address, s).unwrap_or_default();
                    json!({
                        "service": s,
                        "hint": bleio::uuid_hint(s),
                        "characteristics": chars.into_iter().take(20).collect::<Vec<_>>(),
                    })
                })
                .collect();
            json!({
                "name": d.name,
                "id": d.address,
                "services": tree,
            })
        })
        .collect()
}

fn loaded_adapters() -> Vec<String> {
    crate::core::registry::get()
        .map(|reg| {
            reg.providers()
                .iter()
                .map(|p| p.id().to_string())
                .collect()
        })
        .unwrap_or_default()
}
