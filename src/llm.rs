use std::time::Duration;

use anyhow::Context;
use reqwest::Client;
use serde_json::{json, Value};

#[derive(Debug, Clone)]
pub struct Completion {
    pub text: String,
    pub tokens_in: i32,
    pub tokens_out: i32,
    pub model: String,
    pub truncated: bool,
}

#[derive(Debug, Clone)]
pub struct LlmRequest {
    pub provider_id: String,
    pub model: String,
    pub base_url: String,
    pub api_key: String,
    pub system: String,
    pub user: String,
    pub json_mode: bool,
    pub json_schema: Option<Value>,
    pub gbnf_grammar: Option<String>,
    pub max_tokens: u32,
    pub timeout: Duration,
    pub allow_fallback: bool,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum JobControl {
    Run,
    Pause,
    Stop,
    Stall,
}

#[derive(Clone)]
pub struct Control {
    rx: tokio::sync::watch::Receiver<JobControl>,
}

impl Control {
    pub fn new(rx: tokio::sync::watch::Receiver<JobControl>) -> Self {
        Self { rx }
    }

    pub fn snapshot(&self) -> JobControl {
        *self.rx.borrow()
    }
}

#[derive(Debug)]
pub enum Halt {
    Pause,
    Stop,
    Stalled,
    Other(anyhow::Error),
}

impl std::fmt::Display for Halt {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Halt::Pause => write!(f, "pausado"),
            Halt::Stop => write!(f, "interrompido"),
            Halt::Stalled => write!(f, "o modelo local parou de avançar"),
            Halt::Other(err) => write!(f, "{err}"),
        }
    }
}

impl std::error::Error for Halt {
    fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
        match self {
            Halt::Other(err) => Some(err.as_ref()),
            Halt::Pause | Halt::Stop | Halt::Stalled => None,
        }
    }
}

impl From<anyhow::Error> for Halt {
    fn from(err: anyhow::Error) -> Self {
        Halt::Other(err)
    }
}

#[derive(Debug, Clone)]
pub struct ModelOption {
    pub id: String,
    pub label: String,
}

pub async fn complete(
    http: &Client,
    request: &LlmRequest,
    control: Option<&Control>,
) -> Result<Completion, Halt> {
    // One local inference at a time, including probes and refinements.
    static LOCAL_GATE: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(1);
    let _permit = if request.provider_id == "llama" {
        loop {
            if let Some(c) = control {
                match c.snapshot() {
                    JobControl::Pause => return Err(Halt::Pause),
                    JobControl::Stop => return Err(Halt::Stop),
                    JobControl::Stall => return Err(Halt::Stalled),
                    JobControl::Run => {}
                }
            }
            if let Ok(permit) = LOCAL_GATE.try_acquire() {
                break Some(permit);
            }
            tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        }
    } else {
        None
    };
    let mut compact = request.clone();
    let mut strict = true;
    let mut tokens = (0, 0);
    for regeneration in 0..=1 {
        let completion = match complete_once(http, &compact, strict, control).await {
            Err(Halt::Other(err)) if strict && request.json_mode && unsupported_mode(&err) => {
                strict = false;
                complete_once(http, &compact, strict, control).await?
            }
            other => other?,
        };
        tokens.0 += completion.tokens_in;
        tokens.1 += completion.tokens_out;
        if !completion.truncated {
            return Ok(Completion {
                tokens_in: tokens.0,
                tokens_out: tokens.1,
                ..completion
            });
        }
        if regeneration == 0 {
            compact.user.push_str("\nRESPOSTA ANTERIOR TRUNCADA: regenere integralmente de forma compacta, preservando todos os blocos, exemplos e critérios dentro do limite de tokens.");
        }
    }
    Err(Halt::Other(anyhow::anyhow!(
        "Resposta truncada após regeneração compacta; conteúdo parcial descartado."
    )))
}

fn unsupported_mode(err: &anyhow::Error) -> bool {
    let text = err.to_string();
    text.contains("HTTP 400") || text.contains("HTTP 404") || text.contains("HTTP 422")
}

async fn complete_once(
    http: &Client,
    request: &LlmRequest,
    strict: bool,
    control: Option<&Control>,
) -> Result<Completion, Halt> {
    if request.provider_id == "gemini" {
        gemini(http, request, strict, control).await
    } else if request.provider_id == "deepseek" {
        match openai_compat(http, request, strict, false, control).await {
            Err(Halt::Other(err)) if err.to_string().contains("HTTP 404") => {
                openai_compat(http, request, strict, true, control).await
            }
            other => other,
        }
    } else {
        openai_compat(http, request, strict, false, control).await
    }
}

async fn openai_compat(
    http: &Client,
    request: &LlmRequest,
    strict: bool,
    force_v1: bool,
    control: Option<&Control>,
) -> Result<Completion, Halt> {
    let url = chat_url(
        &request.base_url,
        force_v1 || request.provider_id == "llama",
    );
    let temperature = if request.json_mode { 0.3 } else { 0.45 };
    let mut body = json!({
        "model": request.model,
        "messages": [
            {"role": "system", "content": request.system},
            {"role": "user", "content": request.user}
        ],
        "temperature": temperature,
        "max_tokens": request.max_tokens
    });
    if request.provider_id == "llama" {
        body["chat_template_kwargs"] = json!({ "enable_thinking": false });
    }
    if strict && request.json_mode {
        if request.provider_id == "llama" {
            if let Some(grammar) = request
                .gbnf_grammar
                .as_deref()
                .filter(|g| !g.trim().is_empty())
            {
                body["grammar"] = json!(grammar);
            } else if let Some(schema) = &request.json_schema {
                body["response_format"] = json!({
                    "type": "json_schema",
                    "json_schema": {
                        "name": "sgpx_contract",
                        "strict": true,
                        "schema": schema
                    }
                });
            } else {
                body["response_format"] = json!({"type": "json_object"});
            }
        } else {
            body["response_format"] = json!({"type": "json_object"});
            if request.provider_id == "deepseek" {
                body["thinking"] = json!({"type": "disabled"});
            }
        }
    }

    let mut call = http.post(url).timeout(request.timeout).json(&body);
    if !request.api_key.trim().is_empty() {
        call = call.bearer_auth(request.api_key.trim());
    }
    let response = send_checked(call, control, &request.provider_id, &request.base_url).await?;
    let status = response.status();
    let payload: Value = read_payload(response, control).await?;
    if !status.is_success() {
        return Err(Halt::Other(anyhow::anyhow!(
            "HTTP {status} em {}: {}",
            request.provider_id,
            clip(&payload.to_string())
        )));
    }

    let choice = &payload["choices"][0];
    let finish = choice["finish_reason"].as_str().unwrap_or("");
    let message = &choice["message"];
    let content = message["content"]
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    let reasoning = message["reasoning_content"]
        .as_str()
        .map(str::trim)
        .filter(|text| !text.is_empty());
    if content.is_none() && finish == "length" {
        return Err(Halt::Other(anyhow::anyhow!(
            "o modelo {} gastou o limite só no raciocínio interno e não entregou o texto",
            request.provider_id
        )));
    }
    if finish == "length" && request.provider_id != "llama" {
        return Err(Halt::Other(anyhow::anyhow!(
            "a resposta de {} foi truncada",
            request.provider_id
        )));
    }
    let text = content
        .or(reasoning)
        .context("o modelo devolveu conteúdo vazio")?
        .to_string();

    Ok(Completion {
        text,
        tokens_in: payload["usage"]["prompt_tokens"].as_i64().unwrap_or(0) as i32,
        tokens_out: payload["usage"]["completion_tokens"].as_i64().unwrap_or(0) as i32,
        model: request.model.clone(),
        truncated: finish == "length",
    })
}

async fn gemini(
    http: &Client,
    request: &LlmRequest,
    strict: bool,
    control: Option<&Control>,
) -> Result<Completion, Halt> {
    let models = if request.allow_fallback {
        gemini_fallbacks(&request.model)
    } else {
        vec![request.model.clone()]
    };
    let mut last_error = None;
    for (index, model) in models.iter().enumerate() {
        let cap = if !request.allow_fallback {
            request.timeout.as_secs()
        } else {
            match index {
                0 => 15,
                1 => 90,
                _ => request.timeout.as_secs(),
            }
        };
        let timeout = request.timeout.min(Duration::from_secs(cap));
        match gemini_once(http, request, strict, model, timeout, control).await {
            Ok(completion) => return Ok(completion),
            Err(Halt::Pause) => return Err(Halt::Pause),
            Err(Halt::Stop) => return Err(Halt::Stop),
            Err(Halt::Other(err)) if index + 1 < models.len() && gemini_should_fallback(&err) => {
                tracing::warn!(%model, error = %err, "Gemini indisponível, tentando o próximo modelo");
                last_error = Some(err);
            }
            Err(err) => return Err(err),
        }
    }
    Err(Halt::Other(last_error.context("Gemini não respondeu")?))
}

fn gemini_fallbacks(preferred: &str) -> Vec<String> {
    let mut models = vec![preferred.to_string()];
    for name in ["gemini-3.8-flash", "gemini-3.5-flash", "gemini-2.5-flash"] {
        if !models.iter().any(|have| have == name) {
            models.push(name.to_string());
        }
    }
    models
}

fn gemini_should_fallback(err: &anyhow::Error) -> bool {
    let text = err.to_string();
    [
        "HTTP 408",
        "HTTP 429",
        "HTTP 500",
        "HTTP 502",
        "HTTP 503",
        "HTTP 504",
        "timed out",
        "timeout",
        "contactar",
        "indisponível",
    ]
    .iter()
    .any(|token| text.contains(token))
}

async fn gemini_once(
    http: &Client,
    request: &LlmRequest,
    strict: bool,
    model: &str,
    timeout: Duration,
    control: Option<&Control>,
) -> Result<Completion, Halt> {
    let url =
        format!("https://generativelanguage.googleapis.com/v1beta/models/{model}:generateContent");
    let mut generation = json!({
        "temperature": 0.4,
        "maxOutputTokens": request.max_tokens
    });
    if strict && request.json_mode {
        generation["responseMimeType"] = json!("application/json");
        generation["thinkingConfig"] = json!({"thinkingLevel": "LOW"});
    }
    let body = json!({
        "systemInstruction": {"parts": [{"text": request.system}]},
        "contents": [{"role": "user", "parts": [{"text": request.user}]}],
        "generationConfig": generation
    });

    let response = send_checked(
        http.post(url)
            .timeout(timeout)
            .header("x-goog-api-key", request.api_key.trim())
            .json(&body),
        control,
        "gemini",
        "generativelanguage.googleapis.com",
    )
    .await?;
    let status = response.status();
    let payload: Value = response
        .json()
        .await
        .context("resposta do Gemini sem JSON")?;
    if !status.is_success() {
        return Err(Halt::Other(anyhow::anyhow!(
            "HTTP {status} em gemini: {}",
            clip(&payload.to_string())
        )));
    }
    if payload["candidates"][0]["finishReason"]
        .as_str()
        .unwrap_or("")
        == "MAX_TOKENS"
    {
        return Err(Halt::Other(anyhow::anyhow!(
            "a resposta do Gemini foi truncada"
        )));
    }

    let parts = payload["candidates"][0]["content"]["parts"]
        .as_array()
        .context("Gemini não devolveu texto")?;
    let mut text = String::new();
    for part in parts {
        if part["thought"].as_bool().unwrap_or(false) {
            continue;
        }
        if let Some(piece) = part["text"].as_str() {
            text.push_str(piece);
        }
    }
    if text.trim().is_empty() {
        for part in parts {
            if let Some(piece) = part["text"].as_str() {
                text.push_str(piece);
            }
        }
    }
    if text.trim().is_empty() {
        return Err(Halt::Other(anyhow::anyhow!(
            "Gemini devolveu conteúdo vazio"
        )));
    }

    Ok(Completion {
        text,
        tokens_in: payload["usageMetadata"]["promptTokenCount"]
            .as_i64()
            .unwrap_or(0) as i32,
        tokens_out: payload["usageMetadata"]["candidatesTokenCount"]
            .as_i64()
            .unwrap_or(0) as i32,
        model: model.to_string(),
        truncated: false,
    })
}

pub fn chat_url(base: &str, ensure_v1: bool) -> String {
    let mut root = base.trim().trim_end_matches('/').to_string();
    if root.ends_with("/chat/completions") {
        return root;
    }
    if ensure_v1 && !root.ends_with("/v1") {
        root.push_str("/v1");
    }
    format!("{root}/chat/completions")
}

pub fn normalize_llama_base(raw: &str) -> String {
    let mut base = raw.trim().trim_end_matches('/').to_string();
    if let Some(stripped) = base.strip_suffix("/chat/completions") {
        base = stripped.trim_end_matches('/').to_string();
    }
    if !base.ends_with("/v1") {
        base.push_str("/v1");
    }
    base
}

pub fn llama_base_candidates(configured: &str) -> Vec<String> {
    let mut bases = Vec::new();
    for raw in [
        configured,
        "http://127.0.0.1:8081/v1",
        "http://127.0.0.1:8085/v1",
        "http://127.0.0.1:8090/v1",
        "http://127.0.0.1:8080/v1",
    ] {
        let base = normalize_llama_base(raw);
        if base == "/v1" || bases.iter().any(|have| have == &base) {
            continue;
        }
        bases.push(base);
    }
    bases
}

pub async fn find_llama(http: &Client, configured: &str) -> Option<(String, String)> {
    for base in llama_base_candidates(configured) {
        if let Some(model) = discover_llama_model(http, &base).await {
            return Some((base, model));
        }
    }
    None
}

pub async fn discover_llama_model(http: &Client, base: &str) -> Option<String> {
    let url = format!(
        "{}/models",
        chat_url(base, true).trim_end_matches("/chat/completions")
    );
    let payload: Value = http
        .get(url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    payload["data"]
        .as_array()
        .and_then(|items| items.first())
        .and_then(|item| item["id"].as_str())
        .map(str::to_string)
        .or_else(|| payload["models"][0]["name"].as_str().map(str::to_string))
}

async fn read_payload(
    response: reqwest::Response,
    control: Option<&Control>,
) -> Result<Value, Halt> {
    let Some(control) = control else {
        return response
            .json()
            .await
            .context("resposta sem JSON")
            .map_err(Halt::Other);
    };
    let mut rx = control.rx.clone();
    let pending = response.json::<Value>();
    tokio::pin!(pending);
    loop {
        match *rx.borrow_and_update() {
            JobControl::Pause => return Err(Halt::Pause),
            JobControl::Stop => return Err(Halt::Stop),
            JobControl::Stall => return Err(Halt::Stalled),
            JobControl::Run => {}
        }
        tokio::select! {
            result = &mut pending => return result.context("resposta sem JSON").map_err(Halt::Other),
            changed = rx.changed() => if changed.is_err() { return Err(Halt::Stop); },
        }
    }
}

async fn send_checked(
    builder: reqwest::RequestBuilder,
    control: Option<&Control>,
    provider: &str,
    target: &str,
) -> Result<reqwest::Response, Halt> {
    if let Some(control) = control {
        match control.snapshot() {
            JobControl::Pause => return Err(Halt::Pause),
            JobControl::Stop => return Err(Halt::Stop),
            JobControl::Stall => return Err(Halt::Stalled),
            JobControl::Run => {}
        }
    }

    let pending = builder.send();
    tokio::pin!(pending);
    let mut rx = control.map(|control| control.rx.clone());

    loop {
        if let Some(rx) = rx.as_mut() {
            tokio::select! {
                biased;
                result = &mut pending => {
                    return result.map_err(|err| {
                        Halt::Other(anyhow::anyhow!("{}: {err}", provider_down(provider, target)))
                    });
                }
                changed = rx.changed() => {
                    if changed.is_err() {
                        return Err(Halt::Stop);
                    }
                    match *rx.borrow_and_update() {
                        JobControl::Pause => return Err(Halt::Pause),
                        JobControl::Stop => return Err(Halt::Stop),
                        JobControl::Stall => return Err(Halt::Stalled),
                        JobControl::Run => {}
                    }
                }
            }
        } else {
            return pending.await.map_err(|err| {
                Halt::Other(anyhow::anyhow!(
                    "{}: {err}",
                    provider_down(provider, target)
                ))
            });
        }
    }
}

pub fn valid_model_id(name: &str) -> bool {
    let name = name.trim();
    (1..=80).contains(&name.len())
        && name
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, '.' | '-' | '_' | ':' | '/'))
}

pub fn provider_models(provider: &str) -> Vec<ModelOption> {
    match provider {
        "deepseek" => vec![
            ModelOption {
                id: "deepseek-flash".into(),
                label: "DeepSeek Flash (V4.1)".into(),
            },
            ModelOption {
                id: "deepseek-v4-pro".into(),
                label: "DeepSeek V4 Pro".into(),
            },
        ],
        "gemini" => vec![
            ModelOption {
                id: "gemini-3.8-flash".into(),
                label: "Gemini 3.8 Flash".into(),
            },
            ModelOption {
                id: "gemini-3.5-flash".into(),
                label: "Gemini 3.5 Flash".into(),
            },
            ModelOption {
                id: "gemini-2.5-flash".into(),
                label: "Gemini 2.5 Flash".into(),
            },
            ModelOption {
                id: "gemini-2.5-pro".into(),
                label: "Gemini 2.5 Pro".into(),
            },
        ],
        _ => Vec::new(),
    }
}

pub async fn llama_model_choices(http: &Client, configured: &str) -> Vec<ModelOption> {
    for base in llama_base_candidates(configured) {
        if let Some(models) = read_llama_models(http, &base).await {
            if !models.is_empty() {
                return models;
            }
        }
    }
    Vec::new()
}

async fn read_llama_models(http: &Client, base: &str) -> Option<Vec<ModelOption>> {
    let url = format!(
        "{}/models",
        chat_url(base, true).trim_end_matches("/chat/completions")
    );
    let payload: Value = http
        .get(url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let mut models = Vec::new();
    if let Some(items) = payload["data"].as_array() {
        for item in items {
            let Some(id) = item["id"].as_str() else {
                continue;
            };
            let loaded = item["status"]["value"].as_str() == Some("loaded");
            let label = if loaded {
                format!("{id} — carregado")
            } else {
                id.to_string()
            };
            push_model(&mut models, id, &label);
        }
    }
    if models.is_empty() {
        if let Some(name) = payload["models"][0]["name"].as_str() {
            push_model(&mut models, name, name);
        }
    }
    models.sort_by(|left, right| {
        let left_loaded = left.label.contains("carregado");
        let right_loaded = right.label.contains("carregado");
        right_loaded
            .cmp(&left_loaded)
            .then_with(|| left.id.cmp(&right.id))
    });
    Some(models)
}

#[derive(Debug, Clone)]
pub struct LlamaActivity {
    pub state: String,
    pub processing: bool,
    pub prompt_done: i64,
    pub prompt_total: i64,
    pub decoded: i64,
}

pub fn progress_line(model: &str, activity: &LlamaActivity) -> String {
    if activity.state != "loaded" {
        return format!("Carregando {model}…");
    }
    if activity.prompt_total > 0 && activity.prompt_done < activity.prompt_total {
        return format!(
            "Lendo o prompt {}/{} tokens",
            activity.prompt_done, activity.prompt_total
        );
    }
    if activity.decoded > 0 {
        return format!("Escrevendo a resposta, {} tokens", activity.decoded);
    }
    if activity.processing {
        return format!("{model} em execução");
    }
    format!("{model} pronto")
}

pub fn llama_router_root(base: &str) -> String {
    normalize_llama_base(base)
        .trim_end_matches("/v1")
        .trim_end_matches('/')
        .to_string()
}

pub async fn unload_llama(http: &Client, base: &str, model: &str) -> anyhow::Result<()> {
    let url = format!("{}/models/unload", llama_router_root(base));
    let response = http
        .post(url)
        .timeout(Duration::from_secs(15))
        .json(&json!({ "model": model }))
        .send()
        .await
        .context("não foi possível descarregar o modelo local")?;
    if !response.status().is_success() {
        let status = response.status();
        let body = response.text().await.unwrap_or_default();
        anyhow::bail!("não descarregou {model}: HTTP {status} {}", clip(&body));
    }
    Ok(())
}

pub async fn llama_activity(http: &Client, base: &str, model: &str) -> Option<LlamaActivity> {
    let url = format!(
        "{}/models",
        chat_url(base, true).trim_end_matches("/chat/completions")
    );
    let payload: Value = http
        .get(url)
        .timeout(Duration::from_secs(3))
        .send()
        .await
        .ok()?
        .json()
        .await
        .ok()?;
    let item = payload["data"]
        .as_array()
        .and_then(|items| items.iter().find(|item| item["id"].as_str() == Some(model)));
    let Some(item) = item else {
        return Some(LlamaActivity {
            state: "missing".into(),
            processing: false,
            prompt_done: 0,
            prompt_total: 0,
            decoded: 0,
        });
    };
    let state = item["status"]["value"]
        .as_str()
        .unwrap_or("unloaded")
        .to_string();
    if state != "loaded" {
        return Some(LlamaActivity {
            state,
            processing: false,
            prompt_done: 0,
            prompt_total: 0,
            decoded: 0,
        });
    }
    let Some(port) = child_port(item) else {
        return Some(LlamaActivity {
            state,
            processing: false,
            prompt_done: 0,
            prompt_total: 0,
            decoded: 0,
        });
    };
    let slots = match http
        .get(format!("http://127.0.0.1:{port}/slots"))
        .timeout(Duration::from_secs(3))
        .send()
        .await
    {
        Ok(response) if response.status().is_success() => response.json::<Value>().await.ok(),
        _ => None,
    };
    let slot = slots.as_ref().map(|value| &value[0]);
    Some(LlamaActivity {
        state,
        processing: slot
            .and_then(|slot| slot["is_processing"].as_bool())
            .unwrap_or(false),
        prompt_done: slot
            .and_then(|slot| slot["n_prompt_tokens_processed"].as_i64())
            .unwrap_or(0),
        prompt_total: slot
            .and_then(|slot| slot["n_prompt_tokens"].as_i64())
            .unwrap_or(0),
        decoded: slot
            .and_then(|slot| slot["n_decoded"].as_i64())
            .unwrap_or(0),
    })
}

fn child_port(item: &Value) -> Option<u16> {
    let args = item["status"]["args"].as_array()?;
    let mut previous = None;
    for arg in args {
        let text = arg.as_str()?;
        if previous == Some("--port") {
            return text.parse().ok();
        }
        previous = Some(text);
    }
    None
}

fn push_model(models: &mut Vec<ModelOption>, id: &str, label: &str) {
    let id = id.trim();
    if id.is_empty() || models.iter().any(|item| item.id == id) {
        return;
    }
    models.push(ModelOption {
        id: id.to_string(),
        label: label.to_string(),
    });
}

fn provider_down(provider: &str, target: &str) -> String {
    if provider == "llama" {
        format!("Llama.cpp local indisponível em {target}")
    } else {
        format!("não foi possível contactar {provider}")
    }
}

fn clip(text: &str) -> String {
    let compact = text.replace('\n', " ");
    compact.chars().take(400).collect()
}

#[cfg(test)]
mod tests {
    use super::chat_url;

    #[test]
    fn deepseek_usa_chat_completions() {
        assert_eq!(
            chat_url("https://api.deepseek.com", false),
            "https://api.deepseek.com/chat/completions"
        );
    }

    #[test]
    fn candidatos_llama_comecam_pela_url_configurada() {
        use super::{llama_base_candidates, normalize_llama_base};
        assert_eq!(
            normalize_llama_base("http://127.0.0.1:8081"),
            "http://127.0.0.1:8081/v1"
        );
        let bases = llama_base_candidates("http://127.0.0.1:8090/v1");
        assert_eq!(
            bases,
            vec![
                "http://127.0.0.1:8090/v1".to_string(),
                "http://127.0.0.1:8081/v1".to_string(),
                "http://127.0.0.1:8085/v1".to_string(),
                "http://127.0.0.1:8080/v1".to_string(),
            ]
        );
    }

    #[test]
    fn llama_ganha_prefixo_v1() {
        assert_eq!(
            chat_url("http://127.0.0.1:8080", true),
            "http://127.0.0.1:8080/v1/chat/completions"
        );
        assert_eq!(
            chat_url("http://127.0.0.1:8080/v1/", true),
            "http://127.0.0.1:8080/v1/chat/completions"
        );
    }
}
