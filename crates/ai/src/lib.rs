// AI 接入层对外接口
// Copyright © 2026 attahalo (光明环星). All rights reserved.

pub mod client;
pub mod hotkey;
pub mod provider;
pub mod skill;
pub mod store;

pub use client::{ChatReply, ChatRequest, Msg};
pub use hotkey::Hotkey;
pub use provider::{Protocol, Provider, PROVIDERS};
pub use skill::{Skill, SkillBook};
pub use store::AiSettings;

use anyhow::{anyhow, Result};

/// 一次会话：设置 + 技能书 + 上下文。上下文只保留最近 6 轮，避免 token 失控。
pub struct Session {
    pub settings: AiSettings,
    pub book: SkillBook,
    history: Vec<Msg>,
}

impl Session {
    pub fn new(settings: AiSettings, book: SkillBook) -> Self {
        Self { settings, book, history: Vec::new() }
    }

    pub fn history(&self) -> &[Msg] {
        &self.history
    }

    pub fn clear(&mut self) {
        self.history.clear();
    }

    pub fn current_skill(&self) -> Option<&Skill> {
        self.book.get(&self.settings.skill)
    }

    /// 组装请求。这里把所有校验集中做，UI 只负责显示错误。
    pub fn build_request(&self, input: &str, skill_id: &str) -> Result<ChatRequest> {
        let skill = self
            .book
            .get(skill_id)
            .ok_or_else(|| anyhow!("技能不存在：{skill_id}"))?;

        let p = provider::find(&self.settings.provider);
        let key = self.settings.key_of(&self.settings.provider);
        if p.needs_key && key.trim().is_empty() {
            return Err(anyhow!("{} 需要 API Key，请先在下方填入", p.name));
        }

        let endpoint = if self.settings.endpoint.trim().is_empty() {
            p.endpoint.to_string()
        } else {
            self.settings.endpoint.trim().to_string()
        };
        if endpoint.is_empty() {
            return Err(anyhow!("「自定义」厂商需要填端点，例如 https://your-gateway/v1/chat/completions"));
        }

        let model = if self.settings.model.trim().is_empty() {
            p.models.first().copied().unwrap_or("").to_string()
        } else {
            self.settings.model.trim().to_string()
        };
        if model.is_empty() {
            return Err(anyhow!("请填模型名"));
        }

        let mut messages = self.history.clone();
        messages.push(Msg::user(input));

        Ok(ChatRequest {
            provider_id: p.id.to_string(),
            endpoint,
            model,
            key: if p.needs_key { key } else { String::new() },
            system: self.book.system_prompt(skill),
            messages,
            temperature: skill.temperature,
            max_tokens: self.settings.max_tokens,
        })
    }

    /// 发送并记住这一轮
    pub fn ask(&mut self, input: &str) -> Result<String> {
        let skill_id = self.settings.skill.clone();
        let skill = self
            .book
            .get(&skill_id)
            .ok_or_else(|| anyhow!("技能不存在：{skill_id}"))?;

        if skill.local {
            let out = skill::run_local(&skill_id, input)?;
            self.history.push(Msg::user(input));
            self.history.push(Msg::assistant(out.clone()));
            self.trim();
            return Ok(out);
        }

        let req = self.build_request(input, &skill_id)?;
        let p = provider::find(&req.provider_id);
        let reply = client::send(p, &req)?;
        self.history.push(Msg::user(input));
        self.history.push(Msg::assistant(reply.text.clone()));
        self.trim();
        Ok(reply.text)
    }

    fn trim(&mut self) {
        const MAX_TURNS: usize = 6;
        if self.history.len() > MAX_TURNS * 2 {
            let cut = self.history.len() - MAX_TURNS * 2;
            self.history.drain(0..cut);
        }
    }
}

/// 连通性测试：不污染会话历史
pub fn test_connection(settings: &AiSettings) -> Result<String> {
    let book = SkillBook::builtin();
    let mut s = Session::new(settings.clone(), book);
    let p = provider::find(&settings.provider);
    let key = settings.key_of(&settings.provider);
    if p.needs_key && key.trim().is_empty() {
        return Err(anyhow!("{} 需要 API Key", p.name));
    }
    let endpoint = if settings.endpoint.trim().is_empty() {
        p.endpoint.to_string()
    } else {
        settings.endpoint.trim().to_string()
    };
    let model = if settings.model.trim().is_empty() {
        p.models.first().copied().unwrap_or("").to_string()
    } else {
        settings.model.clone()
    };
    if endpoint.is_empty() || model.is_empty() {
        return Err(anyhow!("端点和模型都要填"));
    }
    s.settings.endpoint = endpoint;
    s.settings.model = model;
    let probe = ChatRequest {
        provider_id: p.id.to_string(),
        endpoint: s.settings.endpoint.clone(),
        model: s.settings.model.clone(),
        key: if p.needs_key { key } else { String::new() },
        system: "你是连通性测试。只回复两个字：通了。".into(),
        messages: vec![Msg::user("测试")],
        temperature: 0.0,
        max_tokens: 48,
    };
    let r = client::send(p, &probe)?;
    Ok(format!("{} · {} · {}", p.name, r.model.if_empty(&s.settings.model), r.text.trim()))
}

trait IfEmpty {
    fn if_empty(&self, alt: &str) -> String;
}

impl IfEmpty for String {
    fn if_empty(&self, alt: &str) -> String {
        if self.trim().is_empty() { alt.to_string() } else { self.clone() }
    }
}
