// 对话请求：走系统 curl 子进程，避免引入 TLS 库与 C 依赖
// Copyright © 2026 attahalo (光明环星). All rights reserved.

use crate::provider::{Protocol, Provider};
use anyhow::{anyhow, Context, Result};
use serde::{Deserialize, Serialize};
use std::io::Write;
use std::process::{Command, Stdio};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Msg {
    pub role: String,
    pub text: String,
}

impl Msg {
    pub fn user(t: impl Into<String>) -> Self {
        Self { role: "user".into(), text: t.into() }
    }
    pub fn assistant(t: impl Into<String>) -> Self {
        Self { role: "assistant".into(), text: t.into() }
    }
}

#[derive(Debug, Clone)]
pub struct ChatRequest {
    pub provider_id: String,
    pub endpoint: String,
    pub model: String,
    pub key: String,
    pub system: String,
    pub messages: Vec<Msg>,
    pub temperature: f32,
    pub max_tokens: u32,
}

#[derive(Debug, Clone)]
pub struct ChatReply {
    pub text: String,
    pub model: String,
    pub total_tokens: Option<u64>,
}

/// curl 可执行名。Windows 10 1803 起系统自带 curl.exe，Linux/macOS 也有。
fn curl_bin() -> &'static str {
    if cfg!(windows) { "curl.exe" } else { "curl" }
}

pub fn curl_available() -> bool {
    Command::new(curl_bin())
        .arg("--version")
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

/// 把协议差异收在一个地方：请求体 + 请求头 + 响应文本提取
pub fn build(provider: &Provider, r: &ChatRequest) -> Result<(String, Vec<String>, String)> {
    let mut headers = vec!["Content-Type: application/json".to_string()];
    let body;

    match provider.protocol {
        Protocol::OpenAi => {
            if !r.key.is_empty() {
                headers.push(format!("Authorization: Bearer {}", r.key));
            }
            let mut msgs = Vec::new();
            if !r.system.trim().is_empty() {
                msgs.push(serde_json::json!({"role": "system", "content": r.system}));
            }
            for m in &r.messages {
                msgs.push(serde_json::json!({"role": m.role, "content": m.text}));
            }
            body = serde_json::json!({
                "model": r.model,
                "messages": msgs,
                "temperature": r.temperature,
                "max_tokens": r.max_tokens,
                "stream": false,
            })
            .to_string();
        }
        Protocol::Anthropic => {
            headers.push(format!("x-api-key: {}", r.key));
            headers.push("anthropic-version: 2023-06-01".to_string());
            let msgs: Vec<_> = r
                .messages
                .iter()
                .map(|m| serde_json::json!({"role": m.role, "content": m.text}))
                .collect();
            let mut v = serde_json::json!({
                "model": r.model,
                "messages": msgs,
                "max_tokens": r.max_tokens,
                "temperature": r.temperature,
            });
            if !r.system.trim().is_empty() {
                v["system"] = serde_json::json!(r.system);
            }
            body = v.to_string();
        }
        Protocol::Gemini => {
            headers.push(format!("x-goog-api-key: {}", r.key));
            let mut contents: Vec<_> = r
                .messages
                .iter()
                .map(|m| {
                    // Gemini 把 assistant 叫 model
                    let role = if m.role == "assistant" { "model" } else { "user" };
                    serde_json::json!({"role": role, "parts": [{"text": m.text}]})
                })
                .collect();
            if !r.system.trim().is_empty() {
                contents.insert(0, serde_json::json!({
                    "role": "user",
                    "parts": [{"text": format!("[系统指令，后续对话都必须遵守]\n{}", r.system)}]
                }));
            }
            body = serde_json::json!({
                "contents": contents,
                "generationConfig": {
                    "temperature": r.temperature,
                    "maxOutputTokens": r.max_tokens,
                }
            })
            .to_string();
        }
    }

    if r.endpoint.trim().is_empty() {
        return Err(anyhow!("端点为空，请先填写 API 端点"));
    }
    let url = if r.endpoint.contains("{model}") {
        r.endpoint.replace("{model}", &r.model)
    } else {
        r.endpoint.clone()
    };
    Ok((url, headers, body))
}

/// 用 curl 发一次请求。body 落临时文件，避免命令行长度与引号转义问题。
pub fn send(provider: &Provider, r: &ChatRequest) -> Result<ChatReply> {
    if !curl_available() {
        return Err(anyhow!(
            "系统里找不到 curl。Windows 10 1803 以上自带 curl.exe，请确认 PATH 未把它裁掉。"
        ));
    }

    let (url, headers, body) = build(provider, r)?;

    let stamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map(|d| d.as_nanos())
        .unwrap_or(0);
    let tmp = std::env::temp_dir().join(format!("anchorpoint-ai-{stamp}.json"));
    {
        let mut f = std::fs::File::create(&tmp).context("无法创建临时请求体")?;
        f.write_all(body.as_bytes())?;
    }

    let mut cmd = Command::new(curl_bin());
    cmd.arg("-sS")
        .arg("--max-time")
        .arg("120")
        .arg("-X")
        .arg("POST")
        .arg(&url);
    for h in &headers {
        cmd.arg("-H").arg(h);
    }
    cmd.arg("--data-binary").arg(format!("@{}", tmp.display()));

    let out = cmd.output().context("调用 curl 失败")?;
    let _ = std::fs::remove_file(&tmp);

    let stdout = String::from_utf8_lossy(&out.stdout).to_string();
    let stderr = String::from_utf8_lossy(&out.stderr).to_string();

    if !out.status.success() && stdout.trim().is_empty() {
        return Err(anyhow!("网络请求失败：{}", stderr.trim()));
    }

    parse(provider, &stdout)
}

pub fn parse(provider: &Provider, raw: &str) -> Result<ChatReply> {
    let v: serde_json::Value = serde_json::from_str(raw)
        .with_context(|| format!("服务端返回的不是 JSON：{}", head(raw, 220)))?;

    if let Some(err) = v.get("error") {
        let msg = err
            .get("message")
            .and_then(|m| m.as_str())
            .or_else(|| err.as_str())
            .unwrap_or("未知错误");
        return Err(anyhow!("接口报错：{msg}"));
    }

    let text_of = |s: &serde_json::Value| s.as_str().unwrap_or("").to_string();

    let (text, model, tokens) = match provider.protocol {
        Protocol::OpenAi => {
            let choice = v
                .get("choices")
                .and_then(|c| c.get(0))
                .ok_or_else(|| anyhow!("响应里没有 choices：{}", head(raw, 220)))?;
            let msg = choice.get("message").cloned().unwrap_or_default();
            let mut t = text_of(msg.get("content").unwrap_or(&serde_json::Value::Null));
            // 部分推理模型把正文放在 reasoning_content 里
            if t.is_empty() {
                t = text_of(msg.get("reasoning_content").unwrap_or(&serde_json::Value::Null));
            }
            if t.is_empty() {
                t = text_of(choice.get("text").unwrap_or(&serde_json::Value::Null));
            }
            let model = text_of(v.get("model").unwrap_or(&serde_json::Value::Null));
            let tok = v.get("usage").and_then(|u| u.get("total_tokens")).and_then(|x| x.as_u64());
            (t, model, tok)
        }
        Protocol::Anthropic => {
            let arr = v
                .get("content")
                .and_then(|c| c.as_array())
                .ok_or_else(|| anyhow!("响应里没有 content：{}", head(raw, 220)))?;
            let mut t = String::new();
            for part in arr {
                if part.get("type").and_then(|x| x.as_str()) == Some("text") {
                    t.push_str(&text_of(part.get("text").unwrap_or(&serde_json::Value::Null)));
                }
            }
            let model = text_of(v.get("model").unwrap_or(&serde_json::Value::Null));
            let tok = v
                .get("usage")
                .and_then(|u| {
                    let a = u.get("input_tokens").and_then(|x| x.as_u64()).unwrap_or(0);
                    let b = u.get("output_tokens").and_then(|x| x.as_u64()).unwrap_or(0);
                    Some(a + b)
                });
            (t, model, tok)
        }
        Protocol::Gemini => {
            let cand = v
                .get("candidates")
                .and_then(|c| c.get(0))
                .ok_or_else(|| anyhow!("响应里没有 candidates：{}", head(raw, 220)))?;
            // 安全策略拦截时 finishReason 会是 SAFETY
            if let Some(reason) = cand.get("finishReason").and_then(|x| x.as_str()) {
                if reason == "SAFETY" || reason == "BLOCKED" {
                    return Err(anyhow!("内容被安全策略拦截（{reason}）"));
                }
            }
            let parts = cand
                .get("content")
                .and_then(|c| c.get("parts"))
                .and_then(|p| p.as_array())
                .cloned()
                .unwrap_or_default();
            let t: String = parts
                .iter()
                .map(|p| text_of(p.get("text").unwrap_or(&serde_json::Value::Null)))
                .collect();
            let model = text_of(v.get("modelVersion").unwrap_or(&serde_json::Value::Null));
            let tok = v
                .get("usageMetadata")
                .and_then(|u| u.get("totalTokenCount"))
                .and_then(|x| x.as_u64());
            (t, model, tok)
        }
    };

    if text.trim().is_empty() {
        return Err(anyhow!("模型返回了空内容：{}", head(raw, 220)));
    }
    Ok(ChatReply { text, model, total_tokens: tokens })
}

fn head(s: &str, n: usize) -> String {
    let t: String = s.chars().take(n).collect();
    if s.chars().count() > n { format!("{t}…") } else { t }
}

/// 连通性测试：发一句最短的话，只关心能不能通
pub fn ping(r: &ChatRequest) -> Result<String> {
    let mut probe = r.clone();
    probe.max_tokens = 48;
    probe.temperature = 0.0;
    probe.system = "你是连通性测试。只回复两个字：通了。".into();
    probe.messages = vec![Msg::user("测试")];
    let p = crate::provider::find(&r.provider_id);
    let reply = send(p, &probe)?;
    Ok(reply.text)
}
