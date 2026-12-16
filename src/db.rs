use sqlx::postgres::PgPoolOptions;
use sqlx::PgPool;

use crate::config::Config;

pub async fn connect(config: &Config) -> anyhow::Result<PgPool> {
    let pool = PgPoolOptions::new()
        .max_connections(10)
        .connect(&config.database_url)
        .await?;
    sqlx::migrate!("./migrations").run(&pool).await?;
    Ok(pool)
}

pub async fn prepare(pool: &PgPool, config: &Config) -> anyhow::Result<()> {
    if !config.deepseek_api_key.trim().is_empty() {
        sqlx::query(
            "UPDATE settings SET deepseek_api_key = $1, updated_at = now()
             WHERE id = 1 AND (deepseek_api_key IS NULL OR deepseek_api_key = '')",
        )
        .bind(config.deepseek_api_key.trim())
        .execute(pool)
        .await?;
    }
    if !config.gemini_api_key.trim().is_empty() {
        sqlx::query(
            "UPDATE settings SET gemini_api_key = $1, updated_at = now()
             WHERE id = 1 AND (gemini_api_key IS NULL OR gemini_api_key = '')",
        )
        .bind(config.gemini_api_key.trim())
        .execute(pool)
        .await?;
    }
    if !config.llama_base_url.trim().is_empty() {
        sqlx::query(
            "UPDATE settings SET llama_base_url = $1, updated_at = now()
             WHERE id = 1 AND llama_base_url IN ('http://127.0.0.1:8080/v1', 'http://127.0.0.1:8080')",
        )
        .bind(config.llama_base_url.trim().trim_end_matches('/'))
        .execute(pool)
        .await?;
    }
    if !config.llama_model.trim().is_empty() {
        sqlx::query(
            "UPDATE settings SET llama_model = $1, updated_at = now()
             WHERE id = 1 AND (llama_model IS NULL OR llama_model = '' OR llama_model = 'local')",
        )
        .bind(config.llama_model.trim())
        .execute(pool)
        .await?;
    }
    sqlx::query(
        "UPDATE providers
         SET base_url = 'http://127.0.0.1:8081/v1', model = 'lfm2.5-24b-a2b'
         WHERE id = 'llama' AND base_url IN ('http://127.0.0.1:8080/v1', 'http://127.0.0.1:8080')",
    )
    .execute(pool)
    .await?;

    sqlx::query(
        "UPDATE generations
         SET status = 'paused', phase = 'pausado',
             error = 'Serviço reiniciado. Retome para continuar a partir do último segmento salvo.'
         WHERE status IN ('pending', 'processing')",
    )
    .execute(pool)
    .await?;

    Ok(())
}
