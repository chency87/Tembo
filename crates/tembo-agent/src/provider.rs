use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use tembo_core::{Result, TemboConfig, TemboError};

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct ProviderRequest {
    pub source_document_path: String,
    pub target_path: String,
    pub source_title: String,
    pub source_summary: String,
    pub target_title: String,
    pub target_summary: String,
    pub message_text: String,
    pub shared_entities: Vec<String>,
    pub shared_events: Vec<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ProviderResponse {
    pub summary: String,
}

#[async_trait]
pub trait RefinementProvider: Send + Sync {
    async fn synthesize(&self, request: &ProviderRequest) -> Result<ProviderResponse>;
}

pub struct ProviderFactory;

impl ProviderFactory {
    pub fn from_config(config: &TemboConfig) -> Result<Box<dyn RefinementProvider>> {
        match config.agent.provider.kind.trim().to_ascii_lowercase().as_str() {
            "deterministic" => Ok(Box::new(DeterministicProvider)),
            "openai-compatible" => Ok(Box::new(OpenAiCompatibleProvider::from_config(config)?)),
            other => Err(TemboError::InvalidConfig {
                path: ".tembo/config.toml".to_string(),
                message: format!("unsupported agent provider '{other}'"),
            }),
        }
    }
}

pub struct DeterministicProvider;

#[async_trait]
impl RefinementProvider for DeterministicProvider {
    async fn synthesize(&self, request: &ProviderRequest) -> Result<ProviderResponse> {
        let mut parts = Vec::new();
        parts.push(format!(
            "Refine '{}' with session evidence from '{}'.",
            request.target_title, request.source_title
        ));
        if !request.shared_entities.is_empty() {
            parts.push(format!(
                "Shared entities: {}.",
                request.shared_entities.join(", ")
            ));
        }
        if !request.shared_events.is_empty() {
            parts.push(format!("Shared events: {}.", request.shared_events.join(", ")));
        }
        let evidence = first_sentence(if request.message_text.trim().is_empty() {
            &request.source_summary
        } else {
            &request.message_text
        });
        if !evidence.is_empty() {
            parts.push(format!("Evidence: {evidence}"));
        }
        if !request.target_summary.trim().is_empty() {
            parts.push(format!(
                "Target summary: {}",
                first_sentence(&request.target_summary)
            ));
        }
        Ok(ProviderResponse {
            summary: parts.join(" "),
        })
    }
}

pub struct OpenAiCompatibleProvider {
    client: reqwest::Client,
    base_url: String,
    model: String,
    api_key_env: Option<String>,
    system_prompt: String,
}

impl OpenAiCompatibleProvider {
    pub fn from_config(config: &TemboConfig) -> Result<Self> {
        let provider = &config.agent.provider;
        let base_url = provider.base_url.clone().ok_or_else(|| TemboError::InvalidConfig {
            path: ".tembo/config.toml".to_string(),
            message: "agent.provider.base_url is required for openai-compatible provider"
                .to_string(),
        })?;
        let model = provider.model.clone().ok_or_else(|| TemboError::InvalidConfig {
            path: ".tembo/config.toml".to_string(),
            message: "agent.provider.model is required for openai-compatible provider".to_string(),
        })?;
        Ok(Self {
            client: reqwest::Client::new(),
            base_url,
            model,
            api_key_env: provider.api_key_env.clone(),
            system_prompt: provider.system_prompt.clone(),
        })
    }

    fn completions_url(&self) -> String {
        format!("{}/chat/completions", self.base_url.trim_end_matches('/'))
    }
}

#[async_trait]
impl RefinementProvider for OpenAiCompatibleProvider {
    async fn synthesize(&self, request: &ProviderRequest) -> Result<ProviderResponse> {
        let api_key = self
            .api_key_env
            .as_deref()
            .and_then(|name| std::env::var(name).ok());
        let prompt = build_openai_prompt(request);
        let mut http = self.client.post(self.completions_url()).json(&serde_json::json!({
            "model": self.model,
            "temperature": 0.2,
            "messages": [
                {"role": "system", "content": self.system_prompt},
                {"role": "user", "content": prompt}
            ],
            "response_format": {"type": "json_object"}
        }));
        if let Some(api_key) = api_key {
            http = http.bearer_auth(api_key);
        }
        let response = http.send().await.map_err(|error| {
            TemboError::InvalidVaultOperation(format!(
                "openai-compatible provider request failed: {error}"
            ))
        })?;
        let status = response.status();
        let body = response.text().await.map_err(|error| {
            TemboError::InvalidVaultOperation(format!(
                "failed to read openai-compatible provider response: {error}"
            ))
        })?;
        if !status.is_success() {
            return Err(TemboError::InvalidVaultOperation(format!(
                "openai-compatible provider returned {}: {}",
                status, body
            )));
        }
        let parsed = serde_json::from_str::<OpenAiCompatibleResponse>(&body).map_err(|error| {
            TemboError::InvalidVaultOperation(format!(
                "failed to parse openai-compatible provider response: {error}"
            ))
        })?;
        let content = parsed
            .choices
            .into_iter()
            .next()
            .and_then(|choice| choice.message.content)
            .ok_or_else(|| {
                TemboError::InvalidVaultOperation(
                    "openai-compatible provider returned no message content".to_string(),
                )
            })?;
        let payload = parse_json_object_from_text(&content)?;
        let summary = payload
            .get("summary")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .ok_or_else(|| {
                TemboError::InvalidVaultOperation(
                    "openai-compatible provider response did not contain a non-empty summary"
                        .to_string(),
                )
            })?;
        Ok(ProviderResponse {
            summary: summary.to_string(),
        })
    }
}

#[derive(Debug, Deserialize)]
struct OpenAiCompatibleResponse {
    choices: Vec<OpenAiChoice>,
}

#[derive(Debug, Deserialize)]
struct OpenAiChoice {
    message: OpenAiMessage,
}

#[derive(Debug, Deserialize)]
struct OpenAiMessage {
    content: Option<String>,
}

fn build_openai_prompt(request: &ProviderRequest) -> String {
    serde_json::json!({
        "task": "Write a concise refinement-proposal summary for a knowledge compaction draft. Return JSON only with the shape {\"summary\": \"...\"}.",
        "source_document_path": request.source_document_path,
        "target_path": request.target_path,
        "source_title": request.source_title,
        "source_summary": request.source_summary,
        "target_title": request.target_title,
        "target_summary": request.target_summary,
        "message_text": request.message_text,
        "shared_entities": request.shared_entities,
        "shared_events": request.shared_events
    })
    .to_string()
}

fn parse_json_object_from_text(text: &str) -> Result<Value> {
    if let Ok(value) = serde_json::from_str::<Value>(text) {
        return Ok(value);
    }
    let start = text.find('{').ok_or_else(|| {
        TemboError::InvalidVaultOperation(
            "provider response did not contain a JSON object".to_string(),
        )
    })?;
    let end = text.rfind('}').ok_or_else(|| {
        TemboError::InvalidVaultOperation(
            "provider response did not contain a closing JSON object".to_string(),
        )
    })?;
    serde_json::from_str::<Value>(&text[start..=end]).map_err(|error| {
        TemboError::InvalidVaultOperation(format!(
            "failed to parse JSON object from provider response: {error}"
        ))
    })
}

fn first_sentence(text: &str) -> String {
    let trimmed = text.trim();
    if trimmed.is_empty() {
        return String::new();
    }
    let snippet = trimmed
        .split_terminator(['.', '!', '?'])
        .next()
        .unwrap_or(trimmed)
        .trim();
    if snippet.len() <= 180 {
        snippet.to_string()
    } else {
        format!("{}...", &snippet[..177])
    }
}

#[cfg(test)]
mod tests {
    use super::{DeterministicProvider, ProviderRequest, RefinementProvider, parse_json_object_from_text};

    #[tokio::test]
    async fn deterministic_provider_synthesizes_summary() {
        let provider = DeterministicProvider;
        let response = provider
            .synthesize(&ProviderRequest {
                source_document_path: "sessions/demo/messages/001.md".to_string(),
                target_path: "wiki/lsm-tree.md".to_string(),
                source_title: "Message".to_string(),
                source_summary: "Session message.".to_string(),
                target_title: "LSM Tree".to_string(),
                target_summary: "Existing wiki note.".to_string(),
                message_text: "LSM-Tree came up again after the board dinner.".to_string(),
                shared_entities: vec!["LSM-Tree".to_string()],
                shared_events: vec!["board dinner".to_string()],
            })
            .await
            .expect("synthesize");
        assert!(response.summary.contains("LSM Tree"));
        assert!(response.summary.contains("LSM-Tree"));
    }

    #[test]
    fn parses_json_from_fenced_or_wrapped_text() {
        let value = parse_json_object_from_text("```json\n{\"summary\":\"hello\"}\n```")
            .expect("parse json");
        assert_eq!(value.get("summary").and_then(serde_json::Value::as_str), Some("hello"));
    }
}
