//! 适配器工具箱 —— 独立可分发，用户不需要安装主程序。
//!
//! 典型用法（用户 + AI 配合，确认自己的设备能不能读电量）：
//!
//! ```text
//! adapter_probe --devices                                   看这台机器上所有 HID 接口
//! adapter_probe --dev 373B:1152 --send "08 04" --recv 17    试探一个报文
//! adapter_probe --dir .                                     跑当前目录的 .rhai 脚本
//! adapter_probe --dir . --watch 3                           每 3 秒读一次，看充电/休眠变化
//! adapter_probe --dir . --json                              机器可读，便于 AI 判断
//! adapter_probe --scan                                      完整仲裁（内置 + 脚本）
//! ```
//!
//! 输出刻意保持「字段名 + 原始字节」直白，方便人核对，也方便 AI 解析。

use std::time::{Duration, Instant};

use power_monitor_lib::model::RawDevice;
use power_monitor_lib::providers;
use power_monitor_lib::providers::hid::{enumerate_endpoints, EndpointCaps};

// ---------------- 参数 ----------------

struct Args {
    dir: Option<String>,
    json: bool,
    scan: bool,
    devices: bool,
    ble: bool,
    ai_probe: bool,
    watch: Option<u64>,
    dev: Option<String>,
    send: Option<String>,
    recv: usize,
    timeout: u32,
    repeat: u32,
    usage_page: Option<u16>,
}

fn parse_args() -> Args {
    let mut a = Args {
        dir: None,
        json: false,
        scan: false,
        devices: false,
        ble: false,
        ai_probe: false,
        watch: None,
        dev: None,
        send: None,
        recv: 0,
        timeout: 300,
        repeat: 1,
        usage_page: None,
    };

    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut i = 0;
    while i < argv.len() {
        match argv[i].as_str() {
            "--dir" => {
                i += 1;
                a.dir = argv.get(i).cloned();
            }
            "--json" => a.json = true,
            "--scan" => a.scan = true,
            "--devices" => a.devices = true,
            "--ble" => a.ble = true,
            "--ai-probe" => a.ai_probe = true,
            "--watch" => {
                i += 1;
                a.watch = Some(argv.get(i).and_then(|s| s.parse().ok()).unwrap_or(3));
            }
            "--dev" => {
                i += 1;
                a.dev = argv.get(i).cloned();
            }
            "--send" => {
                i += 1;
                a.send = argv.get(i).cloned();
            }
            "--recv" => {
                i += 1;
                a.recv = argv.get(i).and_then(|s| s.parse().ok()).unwrap_or(0);
            }
            "--timeout" => {
                i += 1;
                a.timeout = argv.get(i).and_then(|s| s.parse().ok()).unwrap_or(300);
            }
            "--repeat" => {
                i += 1;
                a.repeat = argv.get(i).and_then(|s| s.parse().ok()).unwrap_or(1);
            }
            "--usage-page" => {
                i += 1;
                a.usage_page = argv.get(i).and_then(|s| parse_u16(s).ok());
            }
            "-h" | "--help" => {
                print_help();
                std::process::exit(0);
            }
            other => {
                eprintln!("未知参数: {other}（--help 查看用法）");
                std::process::exit(2);
            }
        }
        i += 1;
    }
    a
}

fn print_help() {
    println!(
        r#"适配器工具箱 —— 确认外设电量能否读取

用法:
  adapter_probe [选项]

看设备:
  --devices              列出所有 HID 接口（VID/PID/UsagePage/报文长度）
  --ble                  列出已连接 BLE 设备及其 GATT 服务/特征值
  --ai-probe             输出主程序同款探测 JSON（设备已合并，供外部 agent 用）
  --json                 配合其它模式，输出机器可读 JSON

跑脚本:
  --dir <路径>           脚本所在目录（默认自动找 exe 同级和 adapters/）
  --watch <秒>           持续轮询，标出电量/充电/链路变化
  --scan                 完整仲裁链（内置 + 脚本），等价主程序结果

试探协议:
  --dev <VID:PID>        目标设备，也可直接给完整接口路径
  --usage-page <0xFF02>  按 Usage Page 过滤接口
  --send "08 04 00 ..."  发送报文（hex，首字节为 report id）
  --recv <长度>          读取应答字节数
  --timeout <毫秒>       单次读取超时，默认 300
  --repeat <次数>        重复发送，默认 1

示例:
  adapter_probe --devices
  adapter_probe --ble
  adapter_probe --dir . --watch 3
  adapter_probe --dev 373B:1152 --send "00 02 96 24" --recv 33"#
    );
}

// ---------------- 主流程 ----------------

fn main() {
    let a = parse_args();

    if let Some(dir) = &a.dir {
        std::env::set_var("POWER_MONITOR_ADAPTERS", dir);
    }

    if a.send.is_some() {
        std::process::exit(run_raw(&a));
    }

    if a.devices {
        run_devices(&a);
        return;
    }

    if a.ble {
        run_ble(&a);
        return;
    }

    if a.ai_probe {
        println!(
            "{}",
            serde_json::to_string_pretty(&power_monitor_lib::ai::probe_json())
                .unwrap_or_default()
        );
        return;
    }

    if let Some(secs) = a.watch {
        run_watch(&a, secs.max(1));
        return;
    }

    if a.scan {
        run_scan(&a);
        return;
    }

    run_scripts(&a);
}

// ---------------- 模式：列设备 ----------------

fn run_devices(a: &Args) {
    let all = enumerate_endpoints();

    if a.json {
        let rows: Vec<_> = all
            .iter()
            .map(|(d, c)| {
                serde_json::json!({
                    "name": d.name,
                    "vid": format!("0x{:04X}", d.vendor_id.unwrap_or(0)),
                    "pid": format!("0x{:04X}", d.product_id.unwrap_or(0)),
                    "usage_page": format!("0x{:04X}", c.usage_page),
                    "usage": format!("0x{:04X}", c.usage),
                    "in_len": c.input_report_len,
                    "out_len": c.output_report_len,
                    "transport": d.transport.label(),
                    "address": d.address,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows).unwrap_or_default());
        return;
    }

    println!("HID 接口 {} 个\n", all.len());
    println!(
        "{:<6} {:<6} {:<10} {:<10} {:<8} {}",
        "VID", "PID", "UsagePage", "出/入字节", "传输", "名称"
    );
    println!("{}", "-".repeat(90));
    for (d, c) in &all {
        println!(
            "{:<6} {:<6} {:<10} {:<10} {:<8} {}",
            format!("{:04X}", d.vendor_id.unwrap_or(0)),
            format!("{:04X}", d.product_id.unwrap_or(0)),
            format!("0x{:04X}", c.usage_page),
            format!("{}/{}", c.output_report_len, c.input_report_len),
            d.transport.label(),
            d.name,
        );
    }
    println!("\n提示：厂商私有通道通常是 0xFF00 以上的 UsagePage，且出/入字节相等。");
}

// ---------------- 模式：原始报文试探 ----------------

fn run_raw(a: &Args) -> i32 {
    let sel = a.dev.clone().unwrap_or_default();
    if sel.is_empty() {
        eprintln!("--send 需要配合 --dev <VID:PID> 指定目标设备");
        return 2;
    }

    let Some((dev, caps)) = pick_device(&sel, a.usage_page) else {
        eprintln!("找不到设备: {sel}");
        eprintln!("用 --devices 查看可用接口");
        return 2;
    };

    let payload = match parse_hex(a.send.as_deref().unwrap_or("")) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("报文解析失败: {e}");
            return 2;
        }
    };

    if !a.json {
        println!(
            "设备: {}  (UsagePage 0x{:04X}, 出 {}B / 入 {}B)",
            dev.name, caps.usage_page, caps.output_report_len, caps.input_report_len
        );
        println!("接口: {}", dev.address);
        println!();
    }

    let Some(h) = providers::hidio::open(&dev.address) else {
        eprintln!("打开接口失败（可能被厂商软件独占）");
        return 2;
    };

    let mut ok_rounds = 0;
    for round in 0..a.repeat.max(1) {
        let t0 = Instant::now();
        let written = providers::hidio::write(h, &payload);
        let resp = if a.recv > 0 {
            providers::hidio::read(h, a.recv, a.timeout)
        } else {
            None
        };
        let elapsed = t0.elapsed().as_millis();

        if a.json {
            println!(
                "{}",
                serde_json::json!({
                    "round": round + 1,
                    "written": written,
                    "tx": payload.iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>(),
                    "rx": resp.as_ref().map(|v| v.iter().map(|b| format!("{:02X}", b)).collect::<Vec<_>>()),
                    "rx_len": resp.as_ref().map(|v| v.len()),
                    "elapsed_ms": elapsed,
                })
            );
        } else {
            println!("#{} 发送({}B): {}", round + 1, payload.len(), hex(&payload));
            match &resp {
                Some(v) => {
                    println!("    接收({}B): {}   耗时 {}ms", v.len(), hex(v), elapsed);
                    println!("    字节索引: {}", index_hint(v.len()));
                }
                None if a.recv > 0 => println!("    接收: 超时（{}ms 内无应答）", a.timeout),
                None => {}
            }
        }

        if written && resp.is_some() {
            ok_rounds += 1;
        }
        if round + 1 < a.repeat.max(1) {
            std::thread::sleep(Duration::from_millis(120));
        }
    }

    providers::hidio::close(h);

    if ok_rounds == 0 {
        if !a.json {
            println!("\n没有任何一轮拿到应答。");
            println!("· 设备可能休眠：动一下鼠标/敲一下键盘再试");
            println!("· report id 或命令字可能不对：换 usage-page 或改首字节");
        }
        return 1;
    }
    0
}

/// 打印 0..n 的字节索引，方便对着协议文档数位置
fn index_hint(n: usize) -> String {
    (0..n).map(|i| format!("{}", i % 10)).collect()
}

fn hex(v: &[u8]) -> String {
    v.iter()
        .map(|b| format!("{:02X}", b))
        .collect::<Vec<_>>()
        .join(" ")
}

// ---------------- 模式：BLE 探测 ----------------

fn run_ble(a: &Args) {
    use power_monitor_lib::providers::bleio;

    let devices = bleio::enumerate();
    if devices.is_empty() {
        println!("没有已连接的 BLE 设备。");
        println!("先在「设置 → 蓝牙和设备」里配对并连接，再运行本命令。");
        return;
    }

    if a.json {
        let rows: Vec<_> = devices
            .iter()
            .map(|d| {
                let services: Vec<_> = bleio::list_services(&d.address)
                    .unwrap_or_default()
                    .into_iter()
                    .map(|s| {
                        let chars: Vec<_> = bleio::list_characteristics(&d.address, &s)
                            .unwrap_or_default()
                            .into_iter()
                            .map(|c| {
                                serde_json::json!({
                                    "uuid": c,
                                    "hint": bleio::uuid_hint(&c),
                                })
                            })
                            .collect();
                        serde_json::json!({
                            "uuid": s,
                            "hint": bleio::uuid_hint(&s),
                            "characteristics": chars,
                        })
                    })
                    .collect();
                serde_json::json!({
                    "name": d.name,
                    "id": d.address,
                    "services": services,
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows).unwrap_or_default());
        return;
    }

    println!("已连接 BLE 设备 {} 个\n", devices.len());

    for d in &devices {
        println!("── {}  [{:?}]", d.name, d.kind);
        println!("   id: {}", d.address);

        let Some(services) = bleio::list_services(&d.address) else {
            println!("   无法读取服务列表（设备可能已断开）\n");
            continue;
        };

        for s in services {
            let hint = bleio::uuid_hint(&s).unwrap_or("");
            println!("   └ {} {}", s, hint);

            let Some(chars) = bleio::list_characteristics(&d.address, &s) else {
                continue;
            };
            for c in chars {
                let ch_hint = bleio::uuid_hint(&c).unwrap_or("");

                // 标准电量特征值直接试读，其他不动（写/读可能有副作用）
                if c == "2a19" {
                    if let Some(v) = bleio::read(&d.address, &s, &c) {
                        println!(
                            "      └ {} {}   [读: {}]",
                            c,
                            ch_hint,
                            v.first().copied().unwrap_or(0)
                        );
                        continue;
                    }
                }
                println!("      └ {} {}", c, ch_hint);
            }
        }
        println!();
    }

    println!("提示：标准 2a19 能读说明设备无需适配器；要读私有服务，记下 UUID 后写 .rhai。");
}

// ---------------- 模式：跑脚本 ----------------

struct Reading {
    name: String,
    transport: &'static str,
    provider: String,
    level: Option<u8>,
    charging: Option<bool>,
    voltage: Option<u16>,
}

fn collect_script_readings() -> Vec<Reading> {
    let mut out = Vec::new();
    for p in providers::script::load_all() {
        for dev in p.enumerate() {
            let b = p.read_battery(&dev);
            out.push(Reading {
                name: dev.name.clone(),
                transport: dev.transport.label(),
                provider: p.id().to_string(),
                level: b.as_ref().and_then(|x| x.level),
                charging: b.as_ref().and_then(|x| x.charging),
                voltage: b.as_ref().and_then(|x| x.voltage_mv),
            });
        }
    }
    out
}

fn run_scripts(a: &Args) {
    let list = providers::script::load_all();

    if list.is_empty() {
        println!("没有加载到任何适配器脚本。");
        println!();
        println!("把 .rhai 文件放到下面任一位置，或用 --dir 指定目录：");
        println!("  · 本程序（adapter_probe.exe）所在目录");
        println!("  · 该目录下的 adapters\\ 子目录");
        println!("  · %APPDATA%\\com.zn.powermonitor\\adapters\\");
        return;
    }

    if a.json {
        let rows: Vec<_> = list
            .iter()
            .flat_map(|p| {
                p.enumerate().into_iter().map(move |dev| {
                    let b = p.read_battery(&dev);
                    serde_json::json!({
                        "adapter": p.id(),
                        "adapter_name": p.display_name(),
                        "device": dev.name,
                        "vid": format!("0x{:04X}", dev.vendor_id.unwrap_or(0)),
                        "pid": format!("0x{:04X}", dev.product_id.unwrap_or(0)),
                        "usage_page": format!("0x{:04X}", dev.usage_page.unwrap_or(0)),
                        "transport": dev.transport.label(),
                        "level": b.as_ref().and_then(|x| x.level),
                        "charging": b.as_ref().and_then(|x| x.charging),
                        "voltage_mv": b.as_ref().and_then(|x| x.voltage_mv),
                        "ok": b.is_some(),
                        "address": dev.address,
                    })
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows).unwrap_or_default());
        return;
    }

    println!("已加载 {} 个脚本适配器\n", list.len());

    for p in &list {
        println!(
            "── {}  ({})  priority={}",
            p.display_name(),
            p.id(),
            p.priority()
        );

        let devices = p.enumerate();
        if devices.is_empty() {
            println!("   未发现设备（VID 不匹配，或设备未连接）\n");
            continue;
        }

        for dev in devices {
            println!(
                "   · {}  [VID={:04X} PID={:04X} UsagePage=0x{:04X} {}]",
                dev.name,
                dev.vendor_id.unwrap_or(0),
                dev.product_id.unwrap_or(0),
                dev.usage_page.unwrap_or(0),
                dev.transport.label(),
            );
            match p.read_battery(&dev) {
                Some(b) => {
                    println!(
                        "     电量={:?}%  充电={:?}  电压={:?}mV",
                        b.level, b.charging, b.voltage_mv
                    );
                }
                None => {
                    println!("     读数失败（设备休眠 / 协议不匹配 / 脚本有 bug）");
                }
            }
        }
        println!();
    }
}

// ---------------- 模式：完整仲裁 ----------------

fn run_scan(a: &Args) {
    use power_monitor_lib::core::registry::Registry;

    if a.json {
        let reg = Registry::new(providers::all());
        let rows: Vec<_> = reg
            .scan()
            .iter()
            .map(|d| {
                serde_json::json!({
                    "device": d.name,
                    "transport": d.transport.label(),
                    "provider": d.provider,
                    "level": d.battery.as_ref().and_then(|b| b.level),
                    "charging": d.battery.as_ref().and_then(|b| b.charging),
                    "voltage_mv": d.battery.as_ref().and_then(|b| b.voltage_mv),
                })
            })
            .collect();
        println!("{}", serde_json::to_string_pretty(&rows).unwrap_or_default());
        return;
    }

    println!("全部数据源：");
    for p in providers::all() {
        println!(
            "  · {}  ({})  priority={}",
            p.display_name(),
            p.id(),
            p.priority()
        );
    }

    println!("\n扫描结果：");
    let reg = Registry::new(providers::all());
    for d in reg.scan() {
        println!(
            "  {:<30} [{:<7}] provider={:<18} 电量={:?} 充电={:?}",
            d.name,
            d.transport.label(),
            d.provider,
            d.battery.as_ref().and_then(|b| b.level),
            d.battery.as_ref().and_then(|b| b.charging),
        );
    }
}

// ---------------- 模式：持续轮询 ----------------

fn run_watch(a: &Args, secs: u64) {
    println!("每 {} 秒读取一次，Ctrl+C 退出", secs);
    println!("提示：插拔充电线、静置设备，观察「充电」「链路」是否跟着变\n");

    let mut prev: Vec<Reading> = Vec::new();

    loop {
        let now = current_hms();
        let cur = collect_script_readings();

        if cur.is_empty() && prev.is_empty() {
            println!("[{now}] 没有脚本适配器认领到任何设备");
        }

        for r in &cur {
            let delta = match prev.iter().find(|p| p.name == r.name) {
                Some(b) => describe_change(b, r),
                None => String::new(),
            };
            println!(
                "[{}] {} | 电量 {} | 充电 {} | 链路 {}{}",
                now,
                r.name,
                r.level
                    .map(|v| format!("{}%", v))
                    .unwrap_or_else(|| "--".into()),
                match r.charging {
                    Some(true) => "是",
                    Some(false) => "否",
                    None => "?",
                },
                r.transport,
                delta,
            );
        }

        if a.json {
            let rows: Vec<_> = cur
                .iter()
                .map(|r| {
                    serde_json::json!({
                        "t": now,
                        "device": r.name,
                        "level": r.level,
                        "charging": r.charging,
                        "voltage_mv": r.voltage,
                        "transport": r.transport,
                        "adapter": r.provider,
                    })
                })
                .collect();
            println!("{}", serde_json::json!({ "tick": now, "devices": rows }));
        }

        prev = cur;
        std::thread::sleep(Duration::from_secs(secs));
    }
}

fn describe_change(before: &Reading, now: &Reading) -> String {
    let mut parts = Vec::new();
    if before.level != now.level {
        parts.push(format!("电量 {:?} -> {:?}", before.level, now.level));
    }
    if before.charging != now.charging {
        parts.push(format!("充电 {:?} -> {:?}", before.charging, now.charging));
    }
    if before.transport != now.transport {
        parts.push(format!("链路 {} -> {}", before.transport, now.transport));
    }
    if parts.is_empty() {
        String::new()
    } else {
        format!("← {}", parts.join("，"))
    }
}

fn current_hms() -> String {
    // 只用于时间戳展示，东八区粗略换算
    let secs = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0);
    let local = secs + 8 * 3600;
    format!(
        "{:02}:{:02}:{:02}",
        (local / 3600) % 24,
        (local / 60) % 60,
        local % 60
    )
}

// ---------------- 工具 ----------------

fn pick_device(sel: &str, usage_page: Option<u16>) -> Option<(RawDevice, EndpointCaps)> {
    let all = enumerate_endpoints();
    let (want_vid, want_pid) = parse_vidpid(sel);

    all.into_iter()
        .filter(|(_, c)| usage_page.map(|u| c.usage_page == u).unwrap_or(true))
        .find(|(d, _)| {
            if d.address == sel {
                return true;
            }
            match (want_vid, want_pid) {
                (Some(v), Some(p)) => d.vendor_id == Some(v) && d.product_id == Some(p),
                (Some(v), None) => d.vendor_id == Some(v),
                _ => false,
            }
        })
}

fn parse_vidpid(s: &str) -> (Option<u16>, Option<u16>) {
    let mut it = s.split(':');
    let vid = it.next().and_then(|v| parse_u16(v).ok());
    let pid = it.next().and_then(|v| parse_u16(v).ok());
    (vid, pid)
}

fn parse_u16(s: &str) -> Result<u16, String> {
    let t = s.trim();
    let t = t
        .strip_prefix("0x")
        .or_else(|| t.strip_prefix("0X"))
        .unwrap_or(t);
    // VID/PID 习惯写十六进制，不带前缀时也按十六进制解析
    u16::from_str_radix(t, 16).map_err(|_| format!("无法解析: {s}"))
}

fn parse_hex(s: &str) -> Result<Vec<u8>, String> {
    let parts: Vec<&str> = s
        .split(|c: char| c.is_whitespace() || c == ',' || c == '-')
        .filter(|p| !p.is_empty())
        .collect();
    if parts.is_empty() {
        return Err("报文为空".into());
    }

    let tokens: Vec<String> = if parts.len() > 1 {
        parts
            .iter()
            .map(|p| {
                p.trim_start_matches("0x")
                    .trim_start_matches("0X")
                    .to_string()
            })
            .collect()
    } else {
        let c = parts[0].trim_start_matches("0x").trim_start_matches("0X");
        if c.len() % 2 != 0 {
            return Err("连续 hex 串长度必须是偶数，或改用空格分隔".into());
        }
        (0..c.len() / 2)
            .map(|i| c[i * 2..i * 2 + 2].to_string())
            .collect()
    };

    tokens
        .iter()
        .map(|t| u8::from_str_radix(t, 16).map_err(|_| format!("非法字节: {t}")))
        .collect()
}
