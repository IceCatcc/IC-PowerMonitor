//! 脚本适配器：单文件 `.rhai`，放进 `adapters/` 目录即生效，无需重新编译。
//!
//! 动机：给没有适配的设备（用户 A 的冷门外设）一条自助路径 ——
//! 用任意 AI 工具按接口约定生成一个脚本文件，丢进程序目录就能读电量。
//!
//! 脚本只需实现一个 `read(dev)` 函数，`enumerate` / `claims` 由宿主统一完成：
//!
//! ```text
//! // @id = "atk.vxe"
//! // @name = "ATK / VXE 私有协议"
//! // @priority = 300
//! // @match_vid = 0x373B, 0x3554
//!
//! fn read(dev) {
//!     let h = hid_open(dev.address);
//!     if h == 0 { return (); }
//!     let r = hid_read(h, 17, 200);
//!     hid_close(h);
//!     if r.len() < 8 { return (); }
//!     #{ level: r[7], charging: r[5] != 0 }
//! }
//! ```

mod host;

use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use rhai::{Dynamic, Engine, Scope, AST};

use crate::core::BatteryProvider;
use crate::model::{BatteryInfo, DeviceCapability, DeviceKind, RawDevice, Transport};

use super::hid::{self, EndpointCaps};

/// 适配器从哪种通道发现设备。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AdapterSource {
    /// USB / 2.4G 接收器的 HID 接口（默认）
    Hid,
    /// 蓝牙低功耗 GATT
    Ble,
}

/// 脚本头部 `// @key = value` 声明的元数据。
#[derive(Debug, Clone)]
pub struct AdapterMeta {
    pub id: String,
    pub name: String,
    pub priority: u16,
    pub source: AdapterSource,
    /// 认领的厂商 ID
    pub match_vid: Vec<u16>,
    pub match_pid: Vec<u16>,
    /// 按设备名子串匹配（BLE 设备没有 VID/PID，只能靠名字）
    pub match_name: Vec<String>,
    /// 非空则只接受这些 Usage Page（用于把私有通道和其他接口区分开）
    pub match_usage_page: Vec<u16>,
    /// 通道偏好：同一设备有多个接口时，选 output report 长度最接近该值的
    pub prefer_len: u16,
    /// 覆盖设备大类（通用分类靠产品名猜，猜不准时由脚本声明）
    pub kind: Option<DeviceKind>,
    /// 覆盖连接方式（接收器接在 USB 上，但设备其实是 2.4G 无线）
    pub transport: Option<Transport>,
    pub source_path: PathBuf,
}

/// 引擎全局单例。所有脚本共享一个，避免重复注册宿主函数。
static ENGINE: LazyLock<Arc<Engine>> = LazyLock::new(|| {
    let mut e = Engine::new();
    // 脚本来自第三方：必须设上限，否则死循环会把轮询线程挂死
    e.set_max_operations(2_000_000);
    e.set_max_expr_depths(64, 32);
    e.set_max_call_levels(32);
    host::register(&mut e);
    Arc::new(e)
});

pub struct ScriptProvider {
    meta: AdapterMeta,
    ast: Arc<AST>,
    /// `BatteryProvider` 的契约是 `&'static str`；适配器数量固定且只加载一次，
    /// leak 一份字符串比把 trait 签名改成 `String` 波及面小得多。
    id_static: &'static str,
    name_static: &'static str,
}

impl BatteryProvider for ScriptProvider {
    fn id(&self) -> &'static str {
        self.id_static
    }

    fn display_name(&self) -> &'static str {
        self.name_static
    }

    fn priority(&self) -> u16 {
        self.meta.priority
    }

    fn enumerate(&self) -> Vec<RawDevice> {
        match self.meta.source {
            AdapterSource::Hid => self.enumerate_hid(),
            AdapterSource::Ble => self.enumerate_ble(),
        }
    }

    fn claims(&self, dev: &RawDevice) -> bool {
        // BLE 设备没有 VID，不能按厂商认领；交给 read_battery 的返回值决定，
        // 读不到就继续让内置 ble.gatt 试标准 Battery Service。
        if self.meta.source != AdapterSource::Hid {
            return false;
        }
        // 只按 VID 认领：脚本声明了 match_pid 时不主动抢设备，
        // 交由 read_battery 的返回值决定是否接管
        !self.meta.match_vid.is_empty()
            && dev
                .vendor_id
                .map(|v| self.meta.match_vid.contains(&v))
                .unwrap_or(false)
    }

    /// 脚本可选实现 `fn capabilities(dev)`，返回能力描述数组；没有就当作空。
    fn capabilities(&self, dev: &RawDevice) -> Vec<DeviceCapability> {
        host::reset_handles();
        let mut scope = Scope::new();
        let arg = dev_dynamic(dev);
        let res: Result<Dynamic, Box<rhai::EvalAltResult>> =
            ENGINE.call_fn(&mut scope, &self.ast, "capabilities", (arg,));
        host::reset_handles();

        match res {
            Ok(v) => parse_capabilities(v),
            Err(_) => Vec::new(),
        }
    }

    /// 脚本可选实现 `fn apply(dev, cap, value)`；返回 false 表示未实现下发。
    fn apply_capability(&self, dev: &RawDevice, cap: &str, value: f64) -> bool {
        host::reset_handles();
        let mut scope = Scope::new();
        let arg = dev_dynamic(dev);
        let res: Result<Dynamic, Box<rhai::EvalAltResult>> = ENGINE.call_fn(
            &mut scope,
            &self.ast,
            "apply",
            (arg, cap.to_string(), value as i64),
        );
        host::reset_handles();

        res.map(|v| v.as_bool().unwrap_or(false)).unwrap_or(false)
    }

    fn read_battery(&self, dev: &RawDevice) -> Option<BatteryInfo> {
        host::reset_handles();

        let mut scope = Scope::new();
        let arg = dev_dynamic(dev);
        let res: Result<Dynamic, Box<rhai::EvalAltResult>> =
            ENGINE.call_fn(&mut scope, &self.ast, "read", (arg,));

        // 脚本中途 return 会漏掉 hid_close，这里统一回收
        host::reset_handles();

        match res {
            Ok(v) => parse_result(v, self.id_static),
            Err(e) => {
                // 用户自己写的脚本出问题时必须能看到行号，release 下也保留；
                // 用环境变量兜一层，正常使用不刷屏。
                if cfg!(debug_assertions)
                    || std::env::var_os("POWER_MONITOR_ADAPTER_DEBUG").is_some()
                {
                    eprintln!("[adapter {}] {}", self.meta.id, e);
                }
                None
            }
        }
    }
}

impl ScriptProvider {
    /// 从脚本源码构造适配器（不落盘）。
    ///
    /// 供 AI 生成流程试运行使用：编译失败返回带行号的错误，
    /// 成功则可直接调 `enumerate` / `read_battery` 验证读数。
    pub fn build(src: &str, label: &str) -> Result<ScriptProvider, String> {
        let meta = parse_meta(src, Path::new(label))?;
        let ast = ENGINE
            .compile(src)
            .map_err(|e| format!("语法错误: {e}"))?;
        Ok(ScriptProvider {
            id_static: Box::leak(meta.id.clone().into_boxed_str()),
            name_static: Box::leak(meta.name.clone().into_boxed_str()),
            meta,
            ast: Arc::new(ast),
        })
    }

    pub fn meta(&self) -> &AdapterMeta {
        &self.meta
    }

    /// HID 源：同一物理外设的多个接口合并成一台，按 `@prefer_len` 选通道。
    fn enumerate_hid(&self) -> Vec<RawDevice> {
        // key = vid:pid
        let mut best: Vec<(String, u16, RawDevice)> = Vec::new();

        for (mut dev, caps) in hid::enumerate_endpoints() {
            if !self.accepts(&dev, &caps) {
                continue;
            }
            let Some(vid) = dev.vendor_id else { continue };
            let pid = dev.product_id.unwrap_or(0);
            let key = format!("{:04x}:{:04x}", vid, pid);
            let rank = caps.output_report_len.abs_diff(self.meta.prefer_len);

            match best.iter_mut().find(|(k, _, _)| *k == key) {
                Some(slot) => {
                    // 换到更合适的通道，但保留首次构造的 id / 名称
                    if rank < slot.1 {
                        slot.1 = rank;
                        slot.2.address = dev.address;
                        slot.2.usage_page = dev.usage_page;
                    }
                }
                None => {
                    dev.id = format!("script.{}:{:04x}:{:04x}", self.meta.id, vid, pid);
                    if let Some(k) = self.meta.kind {
                        dev.kind = k;
                    }
                    best.push((key, rank, dev));
                }
            }
        }

        best.into_iter()
            .map(|(_, _, mut dev)| {
                // 优先级：脚本声明 > 实测链路 > 接口路径推断
                if let Some(t) = self.meta.transport {
                    dev.transport = t;
                } else if let (Some(vid), Some(pid)) = (dev.vendor_id, dev.product_id) {
                    if let Some(t) = host::link_hint(vid, pid) {
                        dev.transport = t;
                    }
                }
                dev
            })
            .collect()
    }

    /// BLE 源：设备没有 VID/PID，只能按名称匹配。
    fn enumerate_ble(&self) -> Vec<RawDevice> {
        super::bleio::enumerate()
            .into_iter()
            .filter(|d| self.name_matches(&d.name))
            .map(|mut d| {
                d.id = format!("script.{}:{:08x}", self.meta.id, fnv1a(&d.address));
                if let Some(k) = self.meta.kind {
                    d.kind = k;
                }
                if let Some(t) = self.meta.transport {
                    d.transport = t;
                }
                d
            })
            .collect()
    }

    fn name_matches(&self, name: &str) -> bool {
        if self.meta.match_name.is_empty() {
            return false;
        }
        let n = name.to_lowercase();
        self.meta
            .match_name
            .iter()
            .any(|k| n.contains(&k.to_lowercase()))
    }

    fn accepts(&self, dev: &RawDevice, caps: &EndpointCaps) -> bool {
        if dev.address.is_empty() || caps.output_report_len == 0 {
            return false;
        }
        if !self.meta.match_vid.is_empty()
            && !dev
                .vendor_id
                .map(|v| self.meta.match_vid.contains(&v))
                .unwrap_or(false)
        {
            return false;
        }
        if !self.meta.match_pid.is_empty()
            && !dev
                .product_id
                .map(|p| self.meta.match_pid.contains(&p))
                .unwrap_or(false)
        {
            return false;
        }
        if !self.meta.match_usage_page.is_empty()
            && !self.meta.match_usage_page.contains(&caps.usage_page)
        {
            return false;
        }
        true
    }
}

// ---------------- 脚本 <-> 宿主 数据转换 ----------------

fn dev_dynamic(dev: &RawDevice) -> Dynamic {
    let mut m = rhai::Map::new();
    m.insert("id".into(), Dynamic::from(dev.id.clone()));
    m.insert("name".into(), Dynamic::from(dev.name.clone()));
    m.insert("address".into(), Dynamic::from(dev.address.clone()));
    m.insert(
        "vid".into(),
        Dynamic::from(dev.vendor_id.unwrap_or(0) as i64),
    );
    m.insert(
        "pid".into(),
        Dynamic::from(dev.product_id.unwrap_or(0) as i64),
    );
    m.insert(
        "usage_page".into(),
        Dynamic::from(dev.usage_page.unwrap_or(0) as i64),
    );
    m.insert(
        "vendor".into(),
        Dynamic::from(dev.vendor.clone().unwrap_or_default()),
    );
    m.insert(
        "model".into(),
        Dynamic::from(dev.model.clone().unwrap_or_default()),
    );
    m.insert(
        "transport".into(),
        Dynamic::from(dev.transport.label().to_string()),
    );
    m.insert("kind".into(), Dynamic::from(dev.kind.label()));
    Dynamic::from(m)
}

/// 解析脚本返回的能力描述数组。字段缺失时给合理默认值，
/// 让用户脚本少写几行也能出面板。
fn parse_capabilities(v: Dynamic) -> Vec<DeviceCapability> {
    let Some(arr) = v.try_cast::<rhai::Array>() else {
        return Vec::new();
    };

    let mut out = Vec::new();
    for item in arr {
        let Some(m) = item.try_cast::<rhai::Map>() else {
            continue;
        };
        let get_str = |k: &str| -> String {
            m.get(k)
                .cloned()
                .and_then(|d| d.into_string().ok())
                .unwrap_or_default()
        };
        let get_int = |k: &str| -> f64 {
            m.get(k)
                .and_then(|d| {
                    d.as_int()
                        .or_else(|_| d.as_float().map(|f| f as i64))
                        .ok()
                })
                .unwrap_or(0) as f64
        };

        let kind = {
            let k = get_str("kind");
            if k.is_empty() {
                "slider".to_string()
            } else {
                k
            }
        };
        let mut options = Vec::new();
        if let Some(opts) = m.get("options").and_then(|d| d.clone().try_cast::<rhai::Array>()) {
            for o in opts {
                // 两种写法都收：[value, "label"] 或 #{ value, label }
                if let Some(pair) = o.clone().try_cast::<rhai::Array>() {
                    let value = pair
                        .first()
                        .and_then(|d| d.as_int().ok())
                        .unwrap_or(0) as f64;
                    let label = pair
                        .get(1)
                        .cloned()
                        .and_then(|d| d.into_string().ok())
                        .unwrap_or_default();
                    options.push(crate::model::CapabilityOption { value, label });
                } else if let Some(om) = o.try_cast::<rhai::Map>() {
                    let value = om
                        .get("value")
                        .and_then(|d| d.as_int().ok())
                        .unwrap_or(0) as f64;
                    let label = om
                        .get("label")
                        .cloned()
                        .and_then(|d| d.into_string().ok())
                        .unwrap_or_default();
                    options.push(crate::model::CapabilityOption { value, label });
                }
            }
        }

        let id = get_str("id");
        if id.is_empty() {
            continue;
        }
        out.push(DeviceCapability {
            label: {
                let l = get_str("label");
                if l.is_empty() { id.clone() } else { l }
            },
            min: get_int("min"),
            max: get_int("max"),
            step: {
                let st = get_int("step");
                if st <= 0.0 { 1.0 } else { st }
            },
            unit: get_str("unit"),
            default: get_int("default"),
            kind,
            id,
            options,
        });
    }
    out
}

fn parse_result(v: Dynamic, source: &str) -> Option<BatteryInfo> {
    let map = v.try_cast::<rhai::Map>()?;
    let level = map.get("level").and_then(|d| d.as_int().ok())?;
    if !(0..=100).contains(&level) {
        return None;
    }

    let mut info = BatteryInfo::now(Some(level as u8), source);
    if let Some(b) = map.get("charging").and_then(|d| d.as_bool().ok()) {
        info.charging = Some(b);
    }
    if let Some(mv) = map.get("voltage").and_then(|d| d.as_int().ok()) {
        if (100..=4400).contains(&mv) {
            info.voltage_mv = Some(mv as u16);
        }
    }
    Some(info)
}

// ---------------- 加载 ----------------

/// 扫描所有适配器目录，加载脚本。
pub fn load_all() -> Vec<Arc<dyn BatteryProvider>> {
    let mut out: Vec<Arc<dyn BatteryProvider>> = Vec::new();
    let mut seen: Vec<String> = Vec::new();

    for dir in adapter_dirs() {
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };

        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| {
                p.extension()
                    .map(|e| e.eq_ignore_ascii_case("rhai"))
                    .unwrap_or(false)
            })
            .collect();
        files.sort();

        for path in files {
            match load_one(&path) {
                Ok(p) => {
                    // 同名 id 先到先得，避免用户目录里的旧版覆盖内置脚本
                    if seen.iter().any(|s| s == &p.meta.id) {
                        continue;
                    }
                    seen.push(p.meta.id.clone());
                    out.push(Arc::new(p));
                }
                Err(e) => eprintln!("[adapters] 跳过 {}: {}", path.display(), e),
            }
        }
    }

    out
}

fn load_one(path: &Path) -> Result<ScriptProvider, String> {
    let src = std::fs::read_to_string(path).map_err(|e| e.to_string())?;
    let meta = parse_meta(&src, path)?;
    let ast = ENGINE
        .compile(&src)
        .map_err(|e| format!("语法错误: {e}"))?;

    Ok(ScriptProvider {
        id_static: Box::leak(meta.id.clone().into_boxed_str()),
        name_static: Box::leak(meta.name.clone().into_boxed_str()),
        meta,
        ast: Arc::new(ast),
    })
}

/// 启动 adapters 目录监听线程：外部 agent / 用户改了脚本文件，
/// 10 秒内自动重载数据源，无需重启程序。
pub fn spawn_watcher() {
    std::thread::Builder::new()
        .name("adapter-watcher".into())
        .spawn(move || {
            let mut last = dir_signature();
            loop {
                std::thread::sleep(std::time::Duration::from_secs(10));
                let cur = dir_signature();
                if cur != last {
                    last = cur;
                    crate::providers::reload_registry();
                    eprintln!("[adapters] 目录变更，已重载数据源");
                }
            }
        })
        .ok();
}

/// 适配器目录的指纹：路径 + 各脚本文件的 mtime/大小。
/// 任一脚本被新增/修改/删除都会变化。
fn dir_signature() -> u64 {
    let mut h: u64 = 0xcbf2_9ce4_8422_2325;
    for dir in adapter_dirs() {
        hash(&mut h, dir.to_string_lossy().as_bytes());
        let Ok(entries) = std::fs::read_dir(&dir) else {
            continue;
        };
        for e in entries.flatten() {
            let Ok(m) = e.metadata() else {
                continue;
            };
            if !m.is_file() {
                continue;
            }
            hash(&mut h, e.path().to_string_lossy().as_bytes());
            hash(&mut h, m.len().to_string().as_bytes());
            if let Ok(mtime) = m.modified() {
                if let Ok(d) = mtime.duration_since(std::time::UNIX_EPOCH) {
                    hash(&mut h, d.as_secs().to_string().as_bytes());
                }
            }
        }
    }
    h
}

fn hash(state: &mut u64, data: &[u8]) {
    for b in data {
        *state ^= *b as u64;
        *state = state.wrapping_mul(0x100_0000_01b3);
    }
}

fn adapter_dirs() -> Vec<PathBuf> {    let mut dirs: Vec<PathBuf> = Vec::new();

    // 1) 环境变量覆盖：开发调试 + 便携部署
    if let Ok(v) = std::env::var("POWER_MONITOR_ADAPTERS") {
        for p in v.split(';').filter(|s| !s.trim().is_empty()) {
            dirs.push(PathBuf::from(p.trim()));
        }
    }

    // 2) 程序目录下的 adapters/：用户把脚本扔这里就能用
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.join("adapters")))
    {
        dirs.push(dir);
    }

    // 2b) 程序目录本身。独立分发验证器时，用户习惯把 .rhai 和 exe 放一起
    if let Some(dir) = std::env::current_exe()
        .ok()
        .and_then(|e| e.parent().map(|p| p.to_path_buf()))
    {
        dirs.push(dir);
    }

    // 开发模式下 exe 在 target/debug，脚本还在源码目录里
    #[cfg(debug_assertions)]
    dirs.push(PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("adapters"));

    // 3) 用户配置目录：装到 Program Files 时也能放脚本
    if let Ok(appdata) = std::env::var("APPDATA") {
        dirs.push(
            PathBuf::from(appdata)
                .join("com.zn.powermonitor")
                .join("adapters"),
        );
    }

    dirs.retain(|d| d.is_dir());
    dirs
}

// ---------------- 元数据解析 ----------------

fn parse_meta(src: &str, path: &Path) -> Result<AdapterMeta, String> {
    let stem = path
        .file_stem()
        .and_then(|s| s.to_str())
        .unwrap_or("adapter")
        .to_string();

    let mut meta = AdapterMeta {
        id: stem.clone(),
        name: stem,
        priority: 300,
        source: AdapterSource::Hid,
        match_vid: Vec::new(),
        match_pid: Vec::new(),
        match_name: Vec::new(),
        match_usage_page: Vec::new(),
        prefer_len: 17,
        kind: None,
        transport: None,
        source_path: path.to_path_buf(),
    };

    // 只解析文件顶部的连续注释块，避免脚本体里的 `// @` 注释被误命中
    for line in src.lines() {
        let t = line.trim();
        if t.is_empty() {
            continue;
        }
        if !t.starts_with("//") {
            break;
        }
        let Some(rest) = t.trim_start_matches('/').trim().strip_prefix('@') else {
            continue;
        };
        let Some((key, value)) = rest.split_once('=') else {
            continue;
        };
        let value = value.trim().trim_matches('"');

        match key.trim() {
            "id" => meta.id = value.to_string(),
            "name" => meta.name = value.to_string(),
            "priority" => meta.priority = value.parse().unwrap_or(300),
            "match_vid" => meta.match_vid = parse_u16_list(value)?,
            "match_pid" => meta.match_pid = parse_u16_list(value)?,
            "match_usage_page" => meta.match_usage_page = parse_u16_list(value)?,
            "prefer_len" => meta.prefer_len = value.parse().unwrap_or(17),
            "kind" => meta.kind = parse_kind(value),
            "transport" => meta.transport = parse_transport(value),
            "source" => {
                meta.source = match value.to_lowercase().as_str() {
                    "ble" | "bluetooth" => AdapterSource::Ble,
                    _ => AdapterSource::Hid,
                }
            }
            "match_name" => {
                meta.match_name = value
                    .split(',')
                    .map(|s| s.trim().to_string())
                    .filter(|s| !s.is_empty())
                    .collect()
            }
            _ => {}
        }
    }

    match meta.source {
        AdapterSource::Hid => {
            if meta.match_vid.is_empty() && meta.match_pid.is_empty() {
                return Err("HID 适配器需要 @match_vid 或 @match_pid".into());
            }
        }
        AdapterSource::Ble => {
            if meta.match_name.is_empty() {
                return Err("BLE 适配器需要 @match_name 匹配设备名".into());
            }
        }
    }

    Ok(meta)
}

fn parse_u16_list(s: &str) -> Result<Vec<u16>, String> {
    let mut out = Vec::new();
    for part in s.split(',') {
        let p = part.trim();
        if p.is_empty() {
            continue;
        }
        let v = if let Some(h) = p.strip_prefix("0x").or_else(|| p.strip_prefix("0X")) {
            u16::from_str_radix(h, 16)
        } else {
            p.parse::<u16>()
        };
        out.push(v.map_err(|_| format!("无法解析数值: {p}"))?);
    }
    Ok(out)
}

fn parse_kind(s: &str) -> Option<DeviceKind> {
    Some(match s.to_lowercase().as_str() {
        "mouse" => DeviceKind::Mouse,
        "keyboard" => DeviceKind::Keyboard,
        "headset" => DeviceKind::Headset,
        "gamepad" => DeviceKind::Gamepad,
        "speaker" => DeviceKind::Speaker,
        "pen" => DeviceKind::Pen,
        "other" => DeviceKind::Other,
        _ => return None,
    })
}

fn parse_transport(s: &str) -> Option<Transport> {
    Some(match s.to_lowercase().as_str() {
        "usb" => Transport::Usb,
        "2.4g" | "wireless2g4" => Transport::Wireless2g4,
        "bluetooth" | "bt" => Transport::Bluetooth,
        "ble" => Transport::BluetoothLe,
        "unknown" => Transport::Unknown,
        _ => return None,
    })
}

fn fnv1a(s: &str) -> u32 {
    let mut hash: u32 = 0x811c9dc5;
    for b in s.as_bytes() {
        hash ^= *b as u32;
        hash = hash.wrapping_mul(0x01000193);
    }
    hash
}
