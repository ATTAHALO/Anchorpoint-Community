// 厂商与协议：把「主流 API」收敛成三种线协议
// Copyright © 2026 attahalo (光明环星). All rights reserved.

use serde::{Deserialize, Serialize};

/// 线上协议。绝大多数厂商都兼容 OpenAI 的 /chat/completions 形状，
/// 只有 Anthropic 与 Gemini 需要单独拼请求和拆响应。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum Protocol {
    OpenAi,
    Anthropic,
    Gemini,
}

#[derive(Debug, Clone, Copy)]
pub struct Provider {
    pub id: &'static str,
    pub name: &'static str,
    pub protocol: Protocol,
    /// 完整端点；Gemini 用 {model} 占位，其余直接 POST
    pub endpoint: &'static str,
    pub models: &'static [&'static str],
    pub key_hint: &'static str,
    pub key_page: &'static str,
    /// 本地服务不需要 Key
    pub needs_key: bool,
    /// 是否允许用户改写端点（自建网关 / 代理）
    pub editable_endpoint: bool,
}

pub const PROVIDERS: &[Provider] = &[
    Provider {
        id: "openai",
        name: "OpenAI",
        protocol: Protocol::OpenAi,
        endpoint: "https://api.openai.com/v1/chat/completions",
        models: &["gpt-4o-mini", "gpt-4o", "gpt-4.1-mini", "o4-mini"],
        key_hint: "sk-...",
        key_page: "platform.openai.com/api-keys",
        needs_key: true,
        editable_endpoint: true,
    },
    Provider {
        id: "anthropic",
        name: "Anthropic Claude",
        protocol: Protocol::Anthropic,
        endpoint: "https://api.anthropic.com/v1/messages",
        models: &["claude-sonnet-4-20250514", "claude-3-5-haiku-20241022"],
        key_hint: "sk-ant-...",
        key_page: "console.anthropic.com",
        needs_key: true,
        editable_endpoint: true,
    },
    Provider {
        id: "gemini",
        name: "Google Gemini",
        protocol: Protocol::Gemini,
        endpoint: "https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent",
        models: &["gemini-2.5-flash", "gemini-2.5-pro"],
        key_hint: "AIza...",
        key_page: "aistudio.google.com/apikey",
        needs_key: true,
        editable_endpoint: false,
    },
    Provider {
        id: "deepseek",
        name: "DeepSeek",
        protocol: Protocol::OpenAi,
        endpoint: "https://api.deepseek.com/chat/completions",
        models: &["deepseek-chat", "deepseek-reasoner"],
        key_hint: "sk-...",
        key_page: "platform.deepseek.com",
        needs_key: true,
        editable_endpoint: true,
    },
    Provider {
        id: "dashscope",
        name: "通义千问",
        protocol: Protocol::OpenAi,
        endpoint: "https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions",
        models: &["qwen-plus", "qwen-max", "qwen-turbo"],
        key_hint: "sk-...",
        key_page: "bailian.console.aliyun.com",
        needs_key: true,
        editable_endpoint: true,
    },
    Provider {
        id: "zhipu",
        name: "智谱 GLM",
        protocol: Protocol::OpenAi,
        endpoint: "https://open.bigmodel.cn/api/paas/v4/chat/completions",
        models: &["glm-4-plus", "glm-4-flash", "glm-4-air"],
        key_hint: ".....",
        key_page: "bigmodel.cn/usercenter/apikeys",
        needs_key: true,
        editable_endpoint: true,
    },
    Provider {
        id: "moonshot",
        name: "月之暗面 Kimi",
        protocol: Protocol::OpenAi,
        endpoint: "https://api.moonshot.cn/v1/chat/completions",
        models: &["moonshot-v1-8k", "moonshot-v1-32k", "kimi-latest"],
        key_hint: "sk-...",
        key_page: "platform.moonshot.cn",
        needs_key: true,
        editable_endpoint: true,
    },
    Provider {
        id: "siliconflow",
        name: "硅基流动",
        protocol: Protocol::OpenAi,
        endpoint: "https://api.siliconflow.cn/v1/chat/completions",
        models: &["Qwen/Qwen2.5-72B-Instruct", "deepseek-ai/DeepSeek-V3"],
        key_hint: "sk-...",
        key_page: "cloud.siliconflow.cn",
        needs_key: true,
        editable_endpoint: true,
    },
    Provider {
        id: "ollama",
        name: "Ollama 本地",
        protocol: Protocol::OpenAi,
        endpoint: "http://127.0.0.1:11434/v1/chat/completions",
        models: &["qwen2.5:7b", "llama3.2", "deepseek-r1:7b"],
        key_hint: "本地不需要",
        key_page: "ollama.com",
        needs_key: false,
        editable_endpoint: true,
    },
    Provider {
        id: "custom",
        name: "自定义",
        protocol: Protocol::OpenAi,
        endpoint: "",
        models: &[],
        key_hint: "按服务商要求",
        key_page: "",
        needs_key: false,
        editable_endpoint: true,
    },
];

pub fn find(id: &str) -> &'static Provider {
    PROVIDERS
        .iter()
        .find(|p| p.id == id)
        .unwrap_or(&PROVIDERS[0])
}
