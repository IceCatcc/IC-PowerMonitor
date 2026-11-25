//! OpenAI 兼容 chat/completions 客户端。
//!
//! 只做这一种协议：DeepSeek / Kimi / 智谱 / OpenRouter / OpenAI 全部兼容。
//! 同步阻塞调用（ureq），在 Tauri 命令线程里跑，不进 async 运行时。

use serde::{Deserialize, Serialize};

use crate::settings::AiSettings;

const DEFAULT_BASE: &str = "https://api.openai.com";
const TIMEOUT_SECS: u64 = 120;

#[derive(Serialize)]
struct ChatMessage<'a> {
    role: &'a str,
    content: &'a str,
}

#[derive(Serialize)]
struct ChatRequest<'a> {
    model: &'a str,
    messages: Vec<ChatMessage<'a>>,
    temperature: f32,
}

#[derive(Deserialize)]
struct ChatResponse {
    choices: Vec<ChatChoice>,
}

#[derive(Deserialize)]
struct ChatChoice {
    message: ChatReply,
}

#[derive(Deserialize)]
struct ChatReply {
    content: Option<String>,
}

#[derive(Deserialize)]
struct ErrorBody {
    error: Option<ErrorDetail>,
}

#[derive(Deserialize)]
struct ErrorDetail {
    message: Option<String>,
}

/// 一次对话调用，返回模型文本。
pub fn chat(config: &AiSettings, messages: &[(&str, String)]) -> Result<String, String> {
    let url = chat_url(&config.endpoint);
    let model = config.model.trim();
    if model.is_empty() {
        return Err("未配置模型名".into());
    }

    let body = ChatRequest {
        model,
        temperature: 0.3,
        messages: messages
            .iter()
            .map(|(role, content)| ChatMessage { role, content })
            .collect(),
    };

    let agent = agent();
    let resp = agent
        .post(&url)
        .set(
            "Authorization",
            &format!("Bearer {}", config.api_key.trim()),
        )
        .send_json(body)
        .map_err(|e| format!("请求失败: {e}"))?;

    let status = resp.status();
    let text = resp.into_string().map_err(|e| format!("读取响应失败: {e}"))?;

    if !(200..300).contains(&status) {
        return Err(extract_error(status, &text));
    }

    let parsed: ChatResponse =
        serde_json::from_str(&text).map_err(|e| format!("响应解析失败: {e}"))?;
    parsed
        .choices
        .first()
        .and_then(|c| c.message.content.clone())
        .ok_or_else(|| "响应中没有内容".to_string())
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout(std::time::Duration::from_secs(TIMEOUT_SECS))
        .build()
}

/// endpoint 允许三种写法：空（官方）、base URL、完整 /chat/completions URL。
fn chat_url(endpoint: &str) -> String {
    let base = {
        let t = endpoint.trim();
        if t.is_empty() {
            DEFAULT_BASE.to_string()
        } else {
            t.trim_end_matches('/').to_string()
        }
    };
    if base.ends_with("/chat/completions") {
        return base;
    }
    format!("{base}/chat/completions")
}

fn extract_error(status: u16, body: &str) -> String {
    if let Ok(parsed) = serde_json::from_str::<ErrorBody>(body) {
        if let Some(msg) = parsed.error.and_then(|e| e.message) {
            return format!("API 错误({}): {}", status, msg);
        }
    }
    // 保留原始 body 的前 300 字符，方便定位
    let short: String = body.chars().take(300).collect();
    format!("API 错误({}): {}", status, short)
}
