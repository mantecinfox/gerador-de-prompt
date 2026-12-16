use anyhow::Context;

#[derive(Debug, Clone)]
pub struct Config {
    pub database_url: String,
    pub access_token: Option<String>,
    pub bind: String,
    pub deepseek_api_key: String,
    pub gemini_api_key: String,
    pub llama_base_url: String,
    pub llama_model: String,
}

impl Config {
    pub fn from_env() -> anyhow::Result<Self> {
        Ok(Self {
            access_token: std::env::var("SGPX_ACCESS_TOKEN")
                .ok()
                .filter(|t| !t.trim().is_empty()),
            database_url: std::env::var("DATABASE_URL")
                .context("DATABASE_URL é obrigatório no .env")?,
            bind: std::env::var("BIND").unwrap_or_else(|_| "127.0.0.1:8088".to_string()),
            deepseek_api_key: std::env::var("DEEPSEEK_API_KEY").unwrap_or_default(),
            gemini_api_key: std::env::var("GEMINI_API_KEY").unwrap_or_default(),
            llama_base_url: std::env::var("LLAMA_BASE_URL")
                .unwrap_or_else(|_| "http://127.0.0.1:8081/v1".to_string()),
            llama_model: std::env::var("LLAMA_MODEL").unwrap_or_default(),
        })
    }
}
