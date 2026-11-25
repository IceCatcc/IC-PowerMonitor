//! AI 适配器生成：收集探测数据 → LLM 生成脚本 → 沙箱试运行 → 失败自动迭代。

mod llm;
mod probe;

use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::core::BatteryProvider;
use crate::providers::script::ScriptProvider;
use crate::settings::AiSettings;

/// 内嵌给 LLM 的任务书（编译进二进制，不依赖安装目录）
const SYSTEM_PROMPT: &str = include_str!("system_prompt.md");
const MAX_ATTEMPTS: u32 = 3;

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateArgs {
    /// 用户选中的目标设备（显示名），空表示让 AI 自己判断
    pub target: String,
    /// 用户补充说明（型号、已知协议、期望行为等）
    #[serde(default)]
    pub note: String,
    /// 用户对上一轮读数的反馈（第二次起）
    #[serde(default)]
    pub feedback: Option<String>,
    /// 上一轮生成的脚本（迭代时回传，保持上下文）
    #[serde(default)]
    pub previous_script: Option<String>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Reading {
    pub device: String,
    pub transport: String,
    pub level: Option<u8>,
    pub charging: Option<bool>,
    pub voltage: Option<u16>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct GenerateResult {
    /// 最终脚本（即使失败也返回，前端可预览/手动微调）
    pub script: String,
    pub id: String,
    pub name: String,
    pub priority: u16,
    pub source: String,
    pub readings: Vec<Reading>,
    pub attempts: u32,
    /// null = 成功；否则为最后一轮的失败原因
    pub error: Option<String>,
}

/// 完整生成流程。阻塞调用（LLM 数轮），由命令层放进 spawn_blocking。
pub fn generate(config: &AiSettings, args: &GenerateArgs) -> GenerateResult {
    if config.api_key.trim().is_empty() {
        return empty_result("未配置 API Key，请先到设置页填写");
    }

    let probe_json = serde_json::to_string(&probe::collect()).unwrap_or_default();
    let mut messages: Vec<(&'static str, String)> =
        vec![("system", SYSTEM_PROMPT.to_string())];

    // 第一轮：探测数据 + 目标 + 要求
    let mut user_msg = format!(
        "本机探测数据：\n{probe_json}\n\n目标设备：{}\n",
        if args.target.trim().is_empty() {
            "（用户未指定，请从探测数据里判断最可能的待适配设备）"
        } else {
            args.target.as_str()
        }
    );
    if !args.note.trim().is_empty() {
        user_msg.push_str(&format!("\n用户补充：{}\n", args.note.trim()));
    }
    user_msg.push_str("\n请输出适配器脚本。");
    messages.push(("user", user_msg));

    // 迭代轮：回传上次脚本与反馈
    if let Some(prev) = args.previous_script.as_deref() {
        messages.push(("assistant", prev.to_string()));
        let fb = args
            .feedback
            .as_deref()
            .unwrap_or("用户没有补充文字，请根据描述自行修正");
        messages.push((
            "user",
            format!("上一版脚本的试运行/用户反馈如下：\n{fb}\n\n请输出修正后的完整脚本。"),
        ));
    }

    let mut last_script = String::new();
    let mut last_error = String::new();
    let mut last_readings: Vec<Reading> = Vec::new();
    let mut attempts = 0;

    for _ in 0..MAX_ATTEMPTS {
        attempts += 1;

        let content = match llm::chat(config, &messages) {
            Ok(c) => c,
            Err(e) => {
                last_error = e;
                break;
            }
        };

        let script = extract_rhai(&content);
        if script.is_empty() {
            last_error = "模型没有输出脚本内容".to_string();
            continue;
        }
        last_script = script.clone();

        match try_run(&script) {
            Ok(readings) => {
                let any_ok = readings.iter().any(|r| r.level.is_some());
                if any_ok {
                    return finish(script, &readings, attempts, None);
                }
                last_error = format!(
                    "脚本可运行但没读到电量：{}",
                    summarize(&readings)
                );
                last_readings = readings.clone();
            }
            Err(e) => {
                last_error = e;
            }
        }

        // 自动迭代：把失败原因喂回去
        messages.push(("assistant", script));
        messages.push((
            "user",
            format!("试运行结果：{last_error}\n\n请修正脚本。仍然只输出完整 .rhai，不要解释。"),
        ));
    }

    let mut result = finish(last_script, &last_readings, attempts, Some(last_error));
    result.attempts = attempts;
    result
}

/// 校验并落盘脚本，然后热重载数据源。
///
/// 返回 (适配器 id, 是否覆盖了旧文件, 重载后的数据源列表)。
pub fn apply(script: &str) -> Result<(String, bool, Vec<String>), String> {
    let provider =
        ScriptProvider::build(script, "ai_apply.rhai").map_err(|e| format!("脚本无效: {e}"))?;

    let meta = provider.meta();
    let id = meta.id.clone();
    if id.is_empty()
        || !id
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '_' | '-'))
    {
        return Err(format!("@id 含非法字符：{id}（只允许字母数字 . _ -）"));
    }

    let dir = adapters_dir()?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("创建目录失败: {e}"))?;
    let path = dir.join(format!("{id}.rhai"));
    let replaced = path.exists();
    std::fs::write(&path, script).map_err(|e| format!("写入失败: {e}"))?;

    crate::providers::reload_registry();

    let providers = crate::core::registry::get()
        .map(|reg| reg.providers().iter().map(|p| p.id().to_string()).collect())
        .unwrap_or_default();

    Ok((id, replaced, providers))
}

// ---------------- 内部 ----------------

fn try_run(script: &str) -> Result<Vec<Reading>, String> {
    let provider =
        ScriptProvider::build(script, "ai_try.rhai").map_err(|e| format!("脚本编译失败: {e}"))?;

    let devices = provider.enumerate();
    if devices.is_empty() {
        let hint = match provider.meta().source {
            crate::providers::script::AdapterSource::Ble => {
                "（BLE 适配器：@match_name 与设备名不匹配，或设备未连接）"
            }
            crate::providers::script::AdapterSource::Hid => {
                "（@match_vid / @match_pid / @match_usage_page 与探测数据对不上？）"
            }
        };
        return Err(format!("未发现设备{hint}"));
    }

    Ok(devices
        .iter()
        .map(|d| {
            let b = provider.read_battery(d);
            Reading {
                device: d.name.clone(),
                transport: d.transport.label().to_string(),
                level: b.as_ref().and_then(|x| x.level),
                charging: b.as_ref().and_then(|x| x.charging),
                voltage: b.as_ref().and_then(|x| x.voltage_mv),
            }
        })
        .collect())
}

/// 从模型输出里提取脚本：优先取 ``` 围栏，否则整段。
fn extract_rhai(content: &str) -> String {
    if let Some(start) = content.find("```") {
        let after = &content[start + 3..];
        // 跳过语言标记行（如 ```rhai）
        let body = match after.find('\n') {
            Some(i) if after[..i].trim().len() <= 12 => &after[i + 1..],
            _ => after,
        };
        let body = match body.find("```") {
            Some(end) => &body[..end],
            None => body,
        };
        return body.trim().to_string();
    }
    content.trim().to_string()
}

fn summarize(readings: &[Reading]) -> String {
    readings
        .iter()
        .map(|r| {
            format!(
                "{}[{}]={}",
                r.device,
                r.transport,
                r.level
                    .map(|v| v.to_string())
                    .unwrap_or_else(|| "--".into())
            )
        })
        .collect::<Vec<_>>()
        .join(", ")
}

fn finish(
    script: String,
    readings: &[Reading],
    attempts: u32,
    error: Option<String>,
) -> GenerateResult {
    let (id, name, priority, source) = ScriptProvider::build(&script, "meta.rhai")
        .map(|p| {
            let m = p.meta();
            (
                m.id.clone(),
                m.name.clone(),
                m.priority,
                format!("{:?}", m.source),
            )
        })
        .unwrap_or_default();

    GenerateResult {
        script,
        id,
        name,
        priority,
        source,
        readings: readings.to_vec(),
        attempts,
        error,
    }
}

fn empty_result(error: &str) -> GenerateResult {
    GenerateResult {
        script: String::new(),
        id: String::new(),
        name: String::new(),
        priority: 0,
        source: String::new(),
        readings: Vec::new(),
        attempts: 0,
        error: Some(error.to_string()),
    }
}

fn adapters_dir() -> Result<std::path::PathBuf, String> {
    let exe = std::env::current_exe().map_err(|e| format!("定位程序目录失败: {e}"))?;
    Ok(exe
        .parent()
        .ok_or("无法定位程序目录")?
        .join("adapters"))
}

/// 供调试 / 开发者页展示探测数据。
pub fn probe_json() -> Value {
    probe::collect()
}

/// 外部 agent Skill 全文（编译进二进制，供开发者页展示 / 复制 / 下载）。
pub fn skill_doc() -> &'static str {
    include_str!("../../../SKILL.md")
}

