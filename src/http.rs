use std::path::PathBuf;

use axum::extract::{Path, Query, State};
use axum::http::{header, StatusCode};
use axum::response::{Html, IntoResponse};
use axum::routing::{get, post};
use axum::{Json, Router};
use chrono::{DateTime, Utc};
use serde::Deserialize;
use serde_json::{json, Value};
use sqlx::FromRow;
use tower_http::services::ServeDir;
use tower_http::trace::TraceLayer;
use uuid::Uuid;

use crate::error::AppError;
use crate::export::{self, ExportDoc, ExportSegment};
use crate::llm::{self, LlmRequest};
use crate::pipeline::{self, probe_and_record_llama, provider_ready};
use crate::rules;
use crate::state::AppState;

pub fn router(state: AppState) -> Router {
    let static_dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("static");
    Router::new()
        .route("/", get(page_index))
        .route("/dashboard", get(page_dashboard))
        .route("/historico", get(page_history))
        .route("/configuracoes", get(page_settings))
        .route("/g/:id", get(page_result))
        .route("/api/health", get(health))
        .route("/api/analytics", get(get_analytics))
        .route("/api/skills", get(list_skills))
        .route(
            "/api/sectors",
            get(|| async { Json(crate::sectors::catalog()) }),
        )
        .route("/api/diagnose", post(diagnose_input))
        .route("/api/providers", get(list_providers))
        .route("/api/providers/:id/models", get(list_models))
        .route("/api/providers/:id/test", post(test_provider))
        .route("/api/generate", post(generate))
        .route("/api/generations", get(list_generations))
        .route("/api/generations/:id", get(get_generation))
        .route("/api/generations/:id/retry", post(retry_generation))
        .route("/api/generations/:id/pause", post(pause_generation))
        .route("/api/generations/:id/resume", post(resume_generation))
        .route("/api/generations/:id/stop", post(stop_generation))
        .route("/api/generations/:id/refine", post(refine))
        .route("/api/generations/:id/export", get(export_generation))
        .route("/api/segments/:id/feedback", post(feedback))
        .route("/api/settings", get(get_settings).put(put_settings))
        .nest_service("/static", ServeDir::new(static_dir))
        .layer(TraceLayer::new_for_http())
        .with_state(state)
}

async fn page_index() -> Html<&'static str> {
    Html(include_str!("../static/index.html"))
}

async fn page_dashboard() -> Html<&'static str> {
    Html(include_str!("../static/dashboard.html"))
}

async fn page_history() -> Html<&'static str> {
    Html(include_str!("../static/historico.html"))
}

async fn page_settings() -> Html<&'static str> {
    Html(include_str!("../static/configuracoes.html"))
}

async fn page_result() -> Html<&'static str> {
    Html(include_str!("../static/resultado.html"))
}

async fn health(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    sqlx::query("SELECT 1").execute(&state.pool).await?;
    Ok(Json(json!({
        "ok": true,
        "service": "sgpx",
        "auth": "nenhum login obrigatório"
    })))
}

async fn get_analytics(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let settings = load_settings(&state).await?;

    // 1. KPIs globais
    let kpi_row: (i64, i64, i64, i64, Option<f64>, i64, i64, i64) = sqlx::query_as(
        "SELECT
            COUNT(*)::bigint AS total_gen,
            COUNT(*) FILTER (WHERE status = 'done')::bigint AS done_gen,
            COUNT(*) FILTER (WHERE status IN ('pending', 'processing', 'paused'))::bigint AS active_gen,
            COUNT(*) FILTER (WHERE provider_id = 'llama')::bigint AS llama_gen,
            ROUND(AVG(score_qualidade) FILTER (WHERE status = 'done' AND score_qualidade IS NOT NULL)::numeric, 1)::double precision AS avg_score,
            COALESCE(SUM(tokens_input), 0)::bigint AS tok_in,
            COALESCE(SUM(tokens_output), 0)::bigint AS tok_out,
            COUNT(*) FILTER (WHERE status IN ('failed', 'cancelled'))::bigint AS failed_gen
         FROM generations",
    )
    .fetch_one(&state.pool)
    .await?;

    let (total_gen, done_gen, active_gen, llama_gen, avg_score, tok_in, tok_out, failed_gen) =
        kpi_row;

    let seg_row: (i64, i64) = sqlx::query_as(
        "SELECT
            COUNT(*)::bigint,
            COUNT(*) FILTER (WHERE (score_detail->>'aprovado')::boolean IS TRUE)::bigint
         FROM segments",
    )
    .fetch_one(&state.pool)
    .await?;
    let (total_segments, approved_segments) = seg_row;

    let total_refinements: i64 = sqlx::query_scalar("SELECT COUNT(*)::bigint FROM refinements")
        .fetch_one(&state.pool)
        .await?;

    // 2. Série diária dos últimos 7 dias (sempre preenchida mesmo em dias sem uso)
    let daily_rows: Vec<(String, i64, Option<f64>, i64, i64)> = sqlx::query_as(
        "SELECT
            to_char(d.day, 'DD/MM') AS label,
            COUNT(g.id)::bigint AS cnt,
            ROUND(AVG(g.score_qualidade) FILTER (WHERE g.score_qualidade IS NOT NULL)::numeric, 1)::double precision AS avg_sc,
            COALESCE(SUM(g.tokens_input), 0)::bigint AS t_in,
            COALESCE(SUM(g.tokens_output), 0)::bigint AS t_out
         FROM generate_series(
            date_trunc('day', now() - interval '6 days'),
            date_trunc('day', now()),
            interval '1 day'
         ) AS d(day)
         LEFT JOIN generations g
            ON date_trunc('day', g.created_at) = d.day
         GROUP BY d.day
         ORDER BY d.day ASC",
    )
    .fetch_all(&state.pool)
    .await?;

    let daily_series: Vec<Value> = daily_rows
        .into_iter()
        .map(|(label, cnt, sc, t_in, t_out)| {
            json!({
                "label": label,
                "generations": cnt,
                "avg_score": sc.unwrap_or(0.0),
                "tokens_in": t_in,
                "tokens_out": t_out,
                "tokens_total": t_in + t_out
            })
        })
        .collect();

    // 3. Últimas 10 gerações (para gráfico evolutivo por geração e tabela ao vivo)
    #[allow(clippy::type_complexity)]
    let recent_rows: Vec<(
        Uuid,
        String,
        String,
        Option<String>,
        String,
        Option<f64>,
        i32,
        i32,
        String,
        DateTime<Utc>,
    )> = sqlx::query_as(
        "SELECT id, titulo, provider_id, COALESCE(model_used, requested_model), status,
                    score_qualidade, tokens_input, tokens_output, skill_id, created_at
             FROM generations
             ORDER BY created_at DESC
             LIMIT 10",
    )
    .fetch_all(&state.pool)
    .await?;

    let recent_generations: Vec<Value> = recent_rows
        .into_iter()
        .map(|(id, titulo, prov, model, st, sc, tin, tout, sk, dt)| {
            json!({
                "id": id,
                "titulo": titulo,
                "provider_id": prov,
                "model": model.unwrap_or_default(),
                "status": st,
                "score": sc,
                "tokens_in": tin,
                "tokens_out": tout,
                "tokens_total": tin + tout,
                "skill_id": sk,
                "created_at": dt.to_rfc3339()
            })
        })
        .collect();

    // 4. Uso por Provedor de IA (Llama.cpp vs Gemini vs DeepSeek)
    let prov_rows: Vec<(String, String, i64, i64, Option<f64>)> = sqlx::query_as(
        "SELECT
            p.id,
            p.name,
            COUNT(g.id)::bigint AS cnt,
            COALESCE(SUM(g.tokens_input + g.tokens_output), 0)::bigint AS toks,
            ROUND(AVG(g.score_qualidade) FILTER (WHERE g.score_qualidade IS NOT NULL)::numeric, 1)::double precision AS sc
         FROM providers p
         LEFT JOIN generations g ON g.provider_id = p.id
         GROUP BY p.id, p.name, p.sort_order
         ORDER BY cnt DESC, p.sort_order ASC",
    )
    .fetch_all(&state.pool)
    .await?;

    let denom_gen = total_gen.max(1) as f64;
    let top_provider_name = prov_rows
        .first()
        .filter(|r| r.2 > 0)
        .map(|r| r.1.clone())
        .unwrap_or_else(|| "Llama.cpp".to_string());

    let providers_usage: Vec<Value> = prov_rows
        .into_iter()
        .map(|(id, name, cnt, toks, sc)| {
            let pct = if total_gen == 0 {
                0.0
            } else {
                ((cnt as f64 / denom_gen) * 1000.0).round() / 10.0
            };
            json!({
                "id": id,
                "name": name,
                "count": cnt,
                "pct": pct,
                "tokens": toks,
                "avg_score": sc
            })
        })
        .collect();

    // 5. Ranking de Modelos específicos mais usados
    let model_rows: Vec<(String, String, i64, i64, Option<f64>)> = sqlx::query_as(
        "SELECT
            COALESCE(NULLIF(model_used, ''), NULLIF(requested_model, ''), provider_id) AS mdl,
            provider_id,
            COUNT(*)::bigint AS cnt,
            COALESCE(SUM(tokens_input + tokens_output), 0)::bigint AS toks,
            ROUND(AVG(score_qualidade) FILTER (WHERE score_qualidade IS NOT NULL)::numeric, 1)::double precision AS sc
         FROM generations
         GROUP BY mdl, provider_id
         ORDER BY cnt DESC, toks DESC
         LIMIT 6",
    )
    .fetch_all(&state.pool)
    .await?;

    let top_model_name = model_rows
        .first()
        .map(|r| r.0.clone())
        .unwrap_or_else(|| "Llama.cpp Local".to_string());

    let models_usage: Vec<Value> = model_rows
        .into_iter()
        .map(|(mdl, prov, cnt, toks, sc)| {
            let pct = if total_gen == 0 {
                0.0
            } else {
                ((cnt as f64 / denom_gen) * 1000.0).round() / 10.0
            };
            json!({
                "model": mdl,
                "provider_id": prov,
                "count": cnt,
                "pct": pct,
                "tokens": toks,
                "avg_score": sc
            })
        })
        .collect();

    // 6. Ranking de Skills mais utilizadas
    let skill_rows: Vec<(String, i64, Option<f64>)> = sqlx::query_as(
        "SELECT
            COALESCE(NULLIF(rules_report->>'active_skill_id', ''), NULLIF(skill_id, ''), 'auto') AS sk,
            COUNT(*)::bigint AS cnt,
            ROUND(AVG(score_qualidade) FILTER (WHERE score_qualidade IS NOT NULL)::numeric, 1)::double precision AS sc
         FROM generations
         GROUP BY sk
         ORDER BY cnt DESC
         LIMIT 6",
    )
    .fetch_all(&state.pool)
    .await?;

    let skills_usage: Vec<Value> = skill_rows
        .into_iter()
        .map(|(sk, cnt, sc)| {
            let label = rules::find_skill(&sk)
                .map(|s| format!("{} {}", s.emoji, s.name))
                .unwrap_or_else(|| format!("✨ {sk}"));
            let pct = if total_gen == 0 {
                0.0
            } else {
                ((cnt as f64 / denom_gen) * 1000.0).round() / 10.0
            };
            json!({
                "skill_id": sk,
                "label": label,
                "count": cnt,
                "pct": pct,
                "avg_score": sc
            })
        })
        .collect();

    // 7. Saúde de Qualidade (Donut 2)
    let quality_rows: (i64, i64) = sqlx::query_as(
        "SELECT
            COUNT(*) FILTER (WHERE status = 'done' AND (rules_report->>'all_approved')::boolean IS TRUE)::bigint,
            COUNT(*) FILTER (WHERE status = 'done' AND (rules_report->>'all_approved')::boolean IS NOT TRUE)::bigint
         FROM generations",
    )
    .fetch_one(&state.pool)
    .await?;

    // 8. Telemetria em Tempo Real (Jobs ativos + Estado ao vivo dos slots do Llama.cpp)
    #[allow(clippy::type_complexity)]
    let active_rows: Vec<(
        Uuid,
        String,
        String,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
        i64,
    )> = sqlx::query_as(
        "SELECT id, titulo, status, phase, progress, provider_id,
                    COALESCE(model_used, requested_model),
                    EXTRACT(EPOCH FROM (now() - created_at))::bigint
             FROM generations
             WHERE status IN ('pending', 'processing', 'paused')
             ORDER BY created_at DESC
             LIMIT 5",
    )
    .fetch_all(&state.pool)
    .await?;

    let active_jobs: Vec<Value> = active_rows
        .into_iter()
        .map(|(id, titulo, st, ph, prog, prov, mdl, secs)| {
            json!({
                "id": id,
                "titulo": titulo,
                "status": st,
                "phase": ph.unwrap_or_default(),
                "progress": prog.unwrap_or_default(),
                "provider_id": prov,
                "model": mdl.unwrap_or_default(),
                "elapsed_secs": secs.max(0)
            })
        })
        .collect();

    let found_llama = llm::find_llama(&state.http, &settings.llama_base_url).await;
    let mut llama_telemetry = json!({
        "online": found_llama.is_some(),
        "base_url": found_llama.as_ref().map(|(u, _)| u.clone()).unwrap_or_else(|| settings.llama_base_url.clone()),
        "model": "",
        "state": "offline",
        "processing": false,
        "prompt_done": 0,
        "prompt_total": 0,
        "decoded_tokens": 0
    });

    if let Some((base_url, default_discovered)) = found_llama {
        // Verifica qual modelo está carregado ou em execução agora
        let live_choices = llm::llama_model_choices(&state.http, &base_url).await;
        let target_model = active_jobs
            .iter()
            .find(|j| j["provider_id"] == "llama" && !j["model"].as_str().unwrap_or("").is_empty())
            .and_then(|j| j["model"].as_str().map(str::to_string))
            .or_else(|| {
                live_choices
                    .iter()
                    .find(|m| m.label.contains("carregado"))
                    .map(|m| m.id.clone())
            })
            .unwrap_or(default_discovered);

        if let Some(act) = llm::llama_activity(&state.http, &base_url, &target_model).await {
            llama_telemetry = json!({
                "online": true,
                "base_url": base_url,
                "model": target_model,
                "state": act.state,
                "processing": act.processing,
                "prompt_done": act.prompt_done,
                "prompt_total": act.prompt_total,
                "decoded_tokens": act.decoded
            });
        }
    }

    let approval_rate = if total_segments == 0 {
        100.0
    } else {
        ((approved_segments as f64 / total_segments as f64) * 1000.0).round() / 10.0
    };
    let local_free_pct = if total_gen == 0 {
        100.0
    } else {
        ((llama_gen as f64 / denom_gen) * 1000.0).round() / 10.0
    };

    Ok(Json(json!({
        "timestamp": Utc::now().to_rfc3339(),
        "kpis": {
            "total_generations": total_gen,
            "done_generations": done_gen,
            "active_generations": active_gen,
            "failed_generations": failed_gen,
            "total_segments": total_segments,
            "approved_segments": approved_segments,
            "approval_rate_pct": approval_rate,
            "total_refinements": total_refinements,
            "avg_score": avg_score.unwrap_or(0.0),
            "tokens_input": tok_in,
            "tokens_output": tok_out,
            "tokens_total": tok_in + tok_out,
            "top_provider": top_provider_name,
            "top_model": top_model_name,
            "local_free_pct": local_free_pct
        },
        "daily_series": daily_series,
        "recent_generations": recent_generations,
        "providers_usage": providers_usage,
        "models_usage": models_usage,
        "skills_usage": skills_usage,
        "quality_breakdown": {
            "approved": quality_rows.0,
            "below_cut": quality_rows.1,
            "in_progress": active_gen,
            "failed": failed_gen
        },
        "realtime": {
            "llama": llama_telemetry,
            "active_jobs": active_jobs
        }
    })))
}

async fn list_skills() -> Json<Value> {
    Json(rules::catalog_json())
}

#[derive(Deserialize)]
struct DiagnoseInput {
    #[serde(default)]
    titulo: String,
    #[serde(default)]
    contexto: String,
    #[serde(default)]
    tom: Option<String>,
    #[serde(default = "default_skill")]
    skill_id: String,
}

async fn diagnose_input(Json(input): Json<DiagnoseInput>) -> Json<Value> {
    let skill = if rules::valid_skill_id(input.skill_id.trim()) {
        input.skill_id.trim()
    } else {
        "auto"
    };
    let diag = rules::diagnose_context(&input.titulo, &input.contexto, input.tom.as_deref(), skill);
    Json(serde_json::to_value(diag).unwrap_or_else(|_| json!({})))
}

#[derive(FromRow)]
struct ProviderRow {
    id: String,
    name: String,
    model: String,
    base_url: String,
}

#[derive(FromRow)]
struct SettingsRow {
    deepseek_api_key: Option<String>,
    gemini_api_key: Option<String>,
    llama_base_url: String,
    llama_model: Option<String>,
    default_provider: String,
    custom_rules: String,
    strict_rules: bool,
}

async fn load_settings(state: &AppState) -> Result<SettingsRow, AppError> {
    sqlx::query_as::<_, SettingsRow>(
        "SELECT deepseek_api_key, gemini_api_key, llama_base_url, llama_model,
                default_provider, custom_rules, strict_rules
         FROM settings WHERE id = 1",
    )
    .fetch_optional(&state.pool)
    .await?
    .ok_or_else(|| AppError::Internal(anyhow::anyhow!("settings ausente")))
}

async fn list_providers(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let settings = load_settings(&state).await?;
    let providers = sqlx::query_as::<_, ProviderRow>(
        "SELECT id, name, model, base_url FROM providers ORDER BY sort_order",
    )
    .fetch_all(&state.pool)
    .await?;

    let llama = llm::find_llama(&state.http, &settings.llama_base_url).await;
    let mut items = Vec::new();
    for provider in providers {
        let (model, available, detail) = match provider.id.as_str() {
            "deepseek" => {
                let ready = settings
                    .deepseek_api_key
                    .as_deref()
                    .is_some_and(|key| !key.trim().is_empty());
                (
                    provider.model.clone(),
                    ready,
                    if ready {
                        "pronto".to_string()
                    } else {
                        "sem chave".to_string()
                    },
                )
            }
            "gemini" => {
                let ready = settings
                    .gemini_api_key
                    .as_deref()
                    .is_some_and(|key| !key.trim().is_empty());
                (
                    provider.model.clone(),
                    ready,
                    if ready {
                        "pronto".to_string()
                    } else {
                        "sem chave".to_string()
                    },
                )
            }
            _ => {
                let model = settings
                    .llama_model
                    .clone()
                    .filter(|model| !model.trim().is_empty() && model != "local")
                    .or_else(|| llama.as_ref().map(|(_, name)| name.clone()))
                    .unwrap_or_else(|| "lfm2.5-24b-a2b".to_string());
                let up = llama.is_some();
                let where_up = llama
                    .as_ref()
                    .map(|(url, _)| url.clone())
                    .unwrap_or_else(|| settings.llama_base_url.clone());
                (
                    model,
                    up,
                    if up {
                        format!("servidor local gratuito ativo em {where_up}")
                    } else {
                        "servidor local indisponível nas portas 8081, 8085, 8090 e 8080".to_string()
                    },
                )
            }
        };
        items.push(json!({
            "id": provider.id,
            "name": provider.name,
            "model": model,
            "base_url": if provider.id == "llama" {
                llama
                    .as_ref()
                    .map(|(url, _)| url.clone())
                    .unwrap_or_else(|| settings.llama_base_url.clone())
            } else {
                provider.base_url
            },
            "available": available,
            "detail": detail
        }));
    }

    Ok(Json(json!({
        "default_provider": settings.default_provider,
        "providers": items
    })))
}

fn estimate_param_billions(model_id: &str) -> Option<f64> {
    let lower = model_id.to_ascii_lowercase();
    for token in lower.split(|c: char| !c.is_ascii_alphanumeric() && c != '.') {
        if let Some(num_str) = token.strip_suffix('b') {
            if let Ok(val) = num_str.parse::<f64>() {
                if (0.3..=200.0).contains(&val) {
                    return Some(val);
                }
            }
        }
    }
    None
}

fn llama_quality_tier(model_id: &str, verified: bool, latency_ms: Option<i32>) -> i32 {
    if !verified {
        return 3;
    }
    let fast_enough = latency_ms.unwrap_or(15_000) <= 35_000;
    match estimate_param_billions(model_id) {
        // Sweet spot para engenharia de prompt local: 7B a 26B que respondem rápido
        Some(b) if (6.5..=26.0).contains(&b) && fast_enough => 0,
        // Modelos intermediários 4B..6.5B ou modelos sem sufixo explícito de tamanho
        Some(b) if (3.5..6.5).contains(&b) && fast_enough => 1,
        None if fast_enough => 1,
        // Modelos micro (< 3.5B, ex.: 1.7B) ou pesados demais (> 26B)
        _ => 2,
    }
}
async fn list_models(
    State(state): State<AppState>,
    Path(id): Path<String>,
) -> Result<Json<Value>, AppError> {
    if !matches!(id.as_str(), "deepseek" | "gemini" | "llama") {
        return Err(AppError::BadRequest(
            "O LLM precisa ser DeepSeek, Gemini ou Llama.cpp.".into(),
        ));
    }
    let settings = load_settings(&state).await?;
    let configured: String = sqlx::query_scalar("SELECT model FROM providers WHERE id = $1")
        .bind(&id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(AppError::NotFound)?;

    let models = if id == "llama" {
        let mut live = llm::llama_model_choices(&state.http, &settings.llama_base_url).await;
        if live.is_empty() {
            let fallback = settings
                .llama_model
                .clone()
                .filter(|model| !model.trim().is_empty() && model != "local")
                .unwrap_or_else(|| "lfm2.5-24b-a2b".into());
            live.push(llm::ModelOption {
                id: fallback.clone(),
                label: fallback,
            });
        }
        live
    } else {
        llm::provider_models(&id)
    };

    let checks = if id == "llama" {
        model_checks(&state, "llama").await?
    } else {
        Vec::new()
    };
    let mut models = models;
    if id == "llama" {
        models.sort_by(|left, right| {
            let left_check = checks.iter().find(|check| check.model_id == left.id);
            let right_check = checks.iter().find(|check| check.model_id == right.id);
            let left_ok = left_check.is_some_and(|check| check.ready);
            let right_ok = right_check.is_some_and(|check| check.ready);
            let left_tier =
                llama_quality_tier(&left.id, left_ok, left_check.and_then(|c| c.latency_ms));
            let right_tier =
                llama_quality_tier(&right.id, right_ok, right_check.and_then(|c| c.latency_ms));
            left_tier.cmp(&right_tier).then_with(|| {
                left_check
                    .and_then(|check| check.latency_ms)
                    .unwrap_or(i32::MAX)
                    .cmp(
                        &right_check
                            .and_then(|check| check.latency_ms)
                            .unwrap_or(i32::MAX),
                    )
            })
        });
    }
    let items: Vec<Value> = models
        .iter()
        .map(|model| {
            if id != "llama" {
                return json!({
                    "id": model.id,
                    "label": model.label,
                    "ready": true,
                    "detail": ""
                });
            }
            let check = checks.iter().find(|check| check.model_id == model.id);
            let verified = check.map(|check| check.ready).unwrap_or(false);
            let loaded = model.label.contains("carregado");
            let tier = llama_quality_tier(&model.id, verified, check.and_then(|c| c.latency_ms));
            let tier_tag = match (verified, tier, estimate_param_billions(&model.id)) {
                (true, 0, _) => "★ ideal p/ qualidade",
                (true, _, Some(b)) if b < 3.5 => "leve/rápido",
                (true, _, _) => "verificado",
                _ => "",
            };
            let detail = match check {
                Some(c) if c.ready => c.detail.clone(),
                Some(c) => format!(
                    "último teste falhou ({}) — será retestado ao usar",
                    c.detail
                ),
                None if loaded => "carregado na memória (validação automática ao gerar)".into(),
                None => "disponível no servidor local (validação automática ao gerar)".into(),
            };
            let label = if verified {
                match check.and_then(|check| check.latency_ms) {
                    Some(ms) if loaded => {
                        format!(
                            "{} — {} ({:.1} s) · carregado",
                            model.id,
                            tier_tag,
                            ms as f64 / 1000.0
                        )
                    }
                    Some(ms) => {
                        format!("{} — {} ({:.1} s)", model.id, tier_tag, ms as f64 / 1000.0)
                    }
                    None if loaded => format!("{} — {} · carregado", model.id, tier_tag),
                    None => model.id.clone(),
                }
            } else if loaded {
                format!("{} — carregado (não verificado)", model.id)
            } else {
                format!("{} — não verificado", model.id)
            };
            json!({
                "id": model.id,
                "label": label,
                "ready": true,
                "verified": verified,
                "detail": detail
            })
        })
        .collect();
    let selected = if id == "llama" {
        settings
            .llama_model
            .as_ref()
            .map(|m| m.trim())
            .filter(|m| !m.is_empty() && *m != "local" && models.iter().any(|item| item.id == *m))
            .map(str::to_string)
            .or_else(|| models.first().map(|m| m.id.clone()))
    } else {
        let preferred = configured;
        if models.iter().any(|model| model.id == preferred) {
            Some(preferred)
        } else {
            models.first().map(|model| model.id.clone())
        }
    };
    Ok(Json(json!({ "models": items, "selected": selected })))
}

#[derive(FromRow)]
struct ModelCheck {
    model_id: String,
    ready: bool,
    latency_ms: Option<i32>,
    detail: String,
}

async fn model_checks(state: &AppState, provider_id: &str) -> Result<Vec<ModelCheck>, AppError> {
    Ok(sqlx::query_as::<_, ModelCheck>(
        "SELECT model_id, ready, latency_ms, detail FROM model_checks WHERE provider_id = $1",
    )
    .bind(provider_id)
    .fetch_all(&state.pool)
    .await?)
}

async fn ensure_ready_llama_model(
    state: &AppState,
    requested: Option<&str>,
) -> Result<String, AppError> {
    if let Some(model) = requested.map(str::trim).filter(|m| !m.is_empty()) {
        let ready: Option<bool> = sqlx::query_scalar(
            "SELECT ready FROM model_checks WHERE provider_id = 'llama' AND model_id = $1",
        )
        .bind(model)
        .fetch_optional(&state.pool)
        .await?;
        if ready == Some(true) {
            return Ok(model.to_string());
        }
        let (final_model, _, _) = probe_and_record_llama(state, None, Some(model))
            .await
            .map_err(|err| {
                AppError::BadRequest(format!(
                    "O modelo local '{model}' não respondeu ao teste rápido: {err}"
                ))
            })?;
        return Ok(final_model);
    }

    let (final_model, _, _) = probe_and_record_llama(state, None, None)
        .await
        .map_err(|err| {
            AppError::BadRequest(format!(
                "O Llama.cpp local não respondeu ao teste rápido: {err}"
            ))
        })?;
    Ok(final_model)
}

#[derive(Deserialize)]
struct GenerateInput {
    titulo: String,
    contexto: String,
    #[serde(default = "default_lang")]
    idioma: String,
    #[serde(default)]
    tom: Option<String>,
    #[serde(default)]
    segmentos_esperados: Option<i32>,
    #[serde(default)]
    provider_id: Option<String>,
    #[serde(default)]
    model: Option<String>,
    #[serde(default = "default_skill")]
    skill_id: String,
    #[serde(default = "default_target_profile")]
    target_profile: String,
    #[serde(default)]
    custom_rules: Option<String>,
}

fn default_lang() -> String {
    "pt-BR".to_string()
}

fn default_skill() -> String {
    "auto".to_string()
}

fn default_target_profile() -> String {
    "universal".to_string()
}

async fn generate(
    State(state): State<AppState>,
    Json(input): Json<GenerateInput>,
) -> Result<(StatusCode, Json<Value>), AppError> {
    let titulo = input.titulo.trim();
    let contexto = input.contexto.trim();
    if titulo.chars().count() < 2 || titulo.chars().count() > 200 {
        return Err(AppError::BadRequest(
            "O título precisa ter entre 2 e 200 caracteres.".into(),
        ));
    }
    if contexto.chars().count() < 10 || contexto.chars().count() > 8000 {
        return Err(AppError::BadRequest(
            "O contexto precisa ter entre 10 e 8000 caracteres.".into(),
        ));
    }
    if !matches!(input.idioma.as_str(), "pt-BR" | "en-US" | "es-ES") {
        return Err(AppError::BadRequest(
            "Idioma aceito: pt-BR, en-US ou es-ES.".into(),
        ));
    }
    if let Some(count) = input.segmentos_esperados {
        if !(1..=8).contains(&count) {
            return Err(AppError::BadRequest(
                "A quantidade de segmentos fica entre 1 e 8.".into(),
            ));
        }
    }
    let tom = input
        .tom
        .map(|tom| tom.trim().to_string())
        .filter(|tom| !tom.is_empty());
    if tom.as_ref().is_some_and(|tom| tom.chars().count() > 80) {
        return Err(AppError::BadRequest(
            "O tom pode ter no máximo 80 caracteres.".into(),
        ));
    }

    let skill_id = input.skill_id.trim().to_string();
    if !rules::valid_skill_id(&skill_id) {
        return Err(AppError::BadRequest(
            "Escolha uma Skill de regras válida.".into(),
        ));
    }
    let target_profile = input.target_profile.trim().to_string();
    if !rules::valid_target_profile(&target_profile) {
        return Err(AppError::BadRequest(
            "Escolha um perfil de execução válido.".into(),
        ));
    }
    let custom_rules = input
        .custom_rules
        .map(|r| r.trim().to_string())
        .filter(|r| !r.is_empty());
    if custom_rules
        .as_ref()
        .is_some_and(|r| r.chars().count() > 2000)
    {
        return Err(AppError::BadRequest(
            "As regras extras do projeto podem ter no máximo 2000 caracteres.".into(),
        ));
    }

    let settings = load_settings(&state).await?;
    let provider_id = input
        .provider_id
        .filter(|id| !id.trim().is_empty())
        .unwrap_or(settings.default_provider);
    if !matches!(provider_id.as_str(), "deepseek" | "gemini" | "llama") {
        return Err(AppError::BadRequest(
            "O modelo precisa ser DeepSeek, Gemini ou Llama.cpp.".into(),
        ));
    }
    provider_ready(&state, &provider_id)
        .await
        .map_err(|err| AppError::BadRequest(err.to_string()))?;

    let mut requested_model = input
        .model
        .map(|model| model.trim().to_string())
        .filter(|model| !model.is_empty());
    if let Some(model) = &requested_model {
        if !llm::valid_model_id(model) {
            return Err(AppError::BadRequest("Escolha um modelo da lista.".into()));
        }
    }
    if provider_id == "llama" {
        let candidate = requested_model
            .as_deref()
            .or(settings.llama_model.as_deref());
        let verified_model = ensure_ready_llama_model(&state, candidate).await?;
        requested_model = Some(verified_model);
    }

    let id: Uuid = sqlx::query_scalar(
        "INSERT INTO generations (titulo, contexto, idioma, tom, segmentos_esperados, provider_id,
                                  requested_model, skill_id, target_profile, custom_rules, status, phase)
         VALUES ($1, $2, $3, $4, $5, $6, $7, $8, $9, $10, 'pending', 'analisando')
         RETURNING id",
    )
    .bind(titulo)
    .bind(contexto)
    .bind(&input.idioma)
    .bind(tom)
    .bind(input.segmentos_esperados)
    .bind(&provider_id)
    .bind(&requested_model)
    .bind(&skill_id)
    .bind(&target_profile)
    .bind(&custom_rules)
    .fetch_one(&state.pool)
    .await?;

    let job = state.clone();
    tokio::spawn(async move {
        if let Err(err) = pipeline::execute(job, id).await {
            tracing::error!(%id, error = %err, "geração falhou");
        }
    });

    Ok((
        StatusCode::ACCEPTED,
        Json(json!({ "id": id, "status": "pending" })),
    ))
}

#[derive(Deserialize)]
struct ListQuery {
    #[serde(default)]
    limit: Option<i64>,
    #[serde(default)]
    offset: Option<i64>,
    #[serde(default)]
    q: Option<String>,
}

#[derive(FromRow)]
struct GenerationListRow {
    id: Uuid,
    titulo: String,
    status: String,
    phase: Option<String>,
    score_qualidade: Option<f64>,
    provider_id: String,
    created_at: DateTime<Utc>,
}

async fn list_generations(
    State(state): State<AppState>,
    Query(query): Query<ListQuery>,
) -> Result<Json<Value>, AppError> {
    let limit = query.limit.unwrap_or(30).clamp(1, 100);
    let offset = query.offset.unwrap_or(0).max(0);
    let q = query
        .q
        .map(|q| q.trim().to_string())
        .filter(|q| !q.is_empty());
    let like = q.map(|q| format!("%{q}%"));

    let rows = sqlx::query_as::<_, GenerationListRow>(
        "SELECT id, titulo, status, phase, score_qualidade, provider_id, created_at
         FROM generations
         WHERE ($1::text IS NULL OR titulo ILIKE $1 OR contexto ILIKE $1)
         ORDER BY created_at DESC
         LIMIT $2 OFFSET $3",
    )
    .bind(like)
    .bind(limit)
    .bind(offset)
    .fetch_all(&state.pool)
    .await?;

    let items: Vec<Value> = rows
        .into_iter()
        .map(|row| {
            json!({
                "id": row.id,
                "titulo": row.titulo,
                "status": row.status,
                "phase": row.phase,
                "score_qualidade": row.score_qualidade,
                "provider_id": row.provider_id,
                "created_at": row.created_at.to_rfc3339()
            })
        })
        .collect();
    Ok(Json(json!({ "items": items })))
}

#[derive(FromRow)]
struct GenerationDetail {
    id: Uuid,
    titulo: String,
    contexto: String,
    idioma: String,
    tom: Option<String>,
    segmentos_esperados: Option<i32>,
    provider_id: String,
    model_used: Option<String>,
    requested_model: Option<String>,
    skill_id: String,
    target_profile: String,
    custom_rules: Option<String>,
    rules_report: Option<Value>,
    status: String,
    phase: Option<String>,
    resumo_analise: Option<String>,
    ordem_uso: Option<String>,
    checkpoint: Option<String>,
    score_qualidade: Option<f64>,
    tokens_input: i32,
    tokens_output: i32,
    error: Option<String>,
    progress: Option<String>,
    created_at: DateTime<Utc>,
    finished_at: Option<DateTime<Utc>>,
}

#[derive(FromRow)]
struct SegmentRow {
    id: Uuid,
    ordem: i32,
    nome: String,
    emoji: Option<String>,
    justificativa: Option<String>,
    prompt_md: String,
    score: Option<f64>,
    score_detail: Option<Value>,
    feedback: Option<i16>,
}

async fn get_generation(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    Ok(Json(generation_json(&state, id).await?))
}

async fn generation_json(state: &AppState, id: Uuid) -> Result<Value, AppError> {
    let row = sqlx::query_as::<_, GenerationDetail>(
        "SELECT id, titulo, contexto, idioma, tom, segmentos_esperados, provider_id, model_used,
                requested_model, skill_id, target_profile, custom_rules, rules_report,
                status, phase, resumo_analise, ordem_uso, checkpoint, score_qualidade,
                tokens_input, tokens_output, error, progress, created_at, finished_at
         FROM generations WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?
    .ok_or(AppError::NotFound)?;

    let segments = sqlx::query_as::<_, SegmentRow>(
        "SELECT id, ordem, nome, emoji, justificativa, prompt_md, score, score_detail, feedback
         FROM segments WHERE generation_id = $1 ORDER BY ordem",
    )
    .bind(id)
    .fetch_all(&state.pool)
    .await?;

    let segmentos: Vec<Value> = segments
        .into_iter()
        .map(|segment| {
            json!({
                "id": segment.id,
                "ordem": segment.ordem,
                "nome": segment.nome,
                "emoji": segment.emoji.unwrap_or_else(|| "•".into()),
                "justificativa": segment.justificativa.unwrap_or_default(),
                "prompt_md": segment.prompt_md,
                "score": segment.score,
                "score_detail": segment.score_detail,
                "feedback": segment.feedback
            })
        })
        .collect();

    Ok(json!({
        "id": row.id,
        "titulo": row.titulo,
        "contexto": row.contexto,
        "idioma": row.idioma,
        "tom": row.tom,
        "segmentos_esperados": row.segmentos_esperados,
        "provider_id": row.provider_id,
        "model_used": row.model_used,
        "requested_model": row.requested_model,
        "skill_id": row.skill_id,
        "target_profile": row.target_profile,
        "custom_rules": row.custom_rules,
        "rules_report": row.rules_report,
        "status": row.status,
        "phase": row.phase,
        "resumo_analise": row.resumo_analise,
        "ordem_uso": row.ordem_uso,
        "checkpoint": row.checkpoint,
        "score_qualidade": row.score_qualidade,
        "tokens_input": row.tokens_input,
        "tokens_output": row.tokens_output,
        "error": row.error,
        "progress": row.progress,
        "created_at": row.created_at.to_rfc3339(),
        "finished_at": row.finished_at.map(|value| value.to_rfc3339()),
        "segmentos": segmentos
    }))
}

async fn retry_generation(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let status: Option<String> = sqlx::query_scalar("SELECT status FROM generations WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?;
    let status = status.ok_or(AppError::NotFound)?;
    if status != "failed" && status != "cancelled" {
        return Err(AppError::BadRequest(
            "Só é possível tentar de novo uma geração que falhou ou foi interrompida.".into(),
        ));
    }
    let provider_id: String =
        sqlx::query_scalar("SELECT provider_id FROM generations WHERE id = $1")
            .bind(id)
            .fetch_one(&state.pool)
            .await?;
    provider_ready(&state, &provider_id)
        .await
        .map_err(|err| AppError::BadRequest(err.to_string()))?;

    sqlx::query(
        "UPDATE generations
         SET status = 'pending', phase = 'analisando', error = NULL, finished_at = NULL, checkpoint_state = NULL
         WHERE id = $1",
    )
    .bind(id)
    .execute(&state.pool)
    .await?;
    sqlx::query("DELETE FROM segments WHERE generation_id = $1")
        .bind(id)
        .execute(&state.pool)
        .await?;

    let job = state.clone();
    tokio::spawn(async move {
        if let Err(err) = pipeline::execute(job, id).await {
            tracing::error!(%id, error = %err, "nova tentativa falhou");
        }
    });
    Ok(Json(json!({ "id": id, "status": "pending" })))
}

async fn generation_status(state: &AppState, id: Uuid) -> Result<String, AppError> {
    sqlx::query_scalar("SELECT status FROM generations WHERE id = $1")
        .bind(id)
        .fetch_optional(&state.pool)
        .await?
        .ok_or(AppError::NotFound)
}

async fn pause_generation(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let updated: Option<Uuid> = sqlx::query_scalar(
        "UPDATE generations SET status = 'paused'
         WHERE id = $1 AND status IN ('pending', 'processing')
         RETURNING id",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    if updated.is_some() {
        return Ok(Json(json!({ "id": id, "status": "paused" })));
    }
    let status = generation_status(&state, id).await?;
    if status == "paused" {
        return Ok(Json(json!({ "id": id, "status": "paused" })));
    }
    Err(AppError::BadRequest(
        "Só dá para pausar uma geração em andamento.".into(),
    ))
}

async fn resume_generation(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let updated: Option<Uuid> = sqlx::query_scalar(
        "UPDATE generations
         SET status = 'processing', error = NULL, finished_at = NULL
         WHERE id = $1 AND status = 'paused'
         RETURNING id",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    if updated.is_none() {
        return Err(AppError::BadRequest(
            "Só dá para retomar uma geração pausada.".into(),
        ));
    }
    let job = state.clone();
    tokio::spawn(async move {
        tokio::time::sleep(std::time::Duration::from_millis(350)).await;
        let busy = job
            .jobs
            .lock()
            .unwrap_or_else(|err| err.into_inner())
            .contains(&id);
        if busy {
            return;
        }
        if let Err(err) = pipeline::execute(job, id).await {
            tracing::error!(%id, error = %err, "retomada falhou");
        }
    });
    Ok(Json(json!({ "id": id, "status": "processing" })))
}

async fn stop_generation(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
) -> Result<Json<Value>, AppError> {
    let updated: Option<Uuid> = sqlx::query_scalar(
        "UPDATE generations
         SET status = 'cancelled', phase = 'parado', error = 'Geração interrompida.', finished_at = now()
         WHERE id = $1 AND status IN ('pending', 'processing', 'paused')
         RETURNING id",
    )
    .bind(id)
    .fetch_optional(&state.pool)
    .await?;
    if updated.is_some() {
        return Ok(Json(json!({ "id": id, "status": "cancelled" })));
    }
    let status = generation_status(&state, id).await?;
    if status == "cancelled" {
        return Ok(Json(json!({ "id": id, "status": "cancelled" })));
    }
    Err(AppError::BadRequest("Essa geração já terminou.".into()))
}

#[derive(Deserialize)]
struct RefineInput {
    segment_id: Uuid,
    instruction: String,
}

async fn refine(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<RefineInput>,
) -> Result<Json<Value>, AppError> {
    let instruction = input.instruction.trim();
    if instruction.chars().count() < 3 || instruction.chars().count() > 1000 {
        return Err(AppError::BadRequest(
            "Descreva o ajuste em 3 a 1000 caracteres.".into(),
        ));
    }
    let result = pipeline::refine(&state, id, input.segment_id, instruction)
        .await
        .map_err(|err| {
            let text = err.to_string();
            if text.contains("não encontrado") {
                AppError::NotFound
            } else if text.contains("chave")
                || text.contains("indisponível")
                || text.contains("blocos")
            {
                AppError::BadRequest(text)
            } else {
                AppError::Internal(err)
            }
        })?;
    Ok(Json(json!({
        "interpretacao": result.interpretacao,
        "conflitos": result.conflitos,
        "changelog": result.changelog,
        "prompt_md": result.prompt_md,
        "score": result.score,
        "score_detail": result.score_detail
    })))
}

#[derive(Deserialize)]
struct FeedbackInput {
    feedback: i16,
}

async fn feedback(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Json(input): Json<FeedbackInput>,
) -> Result<Json<Value>, AppError> {
    if !matches!(input.feedback, -1 | 0 | 1) {
        return Err(AppError::BadRequest("O feedback é -1, 0 ou 1.".into()));
    }
    let updated = sqlx::query("UPDATE segments SET feedback = $2 WHERE id = $1")
        .bind(id)
        .bind(input.feedback)
        .execute(&state.pool)
        .await?;
    if updated.rows_affected() == 0 {
        return Err(AppError::NotFound);
    }
    Ok(Json(json!({ "id": id, "feedback": input.feedback })))
}

#[derive(Deserialize)]
struct ExportQuery {
    format: String,
}

async fn export_generation(
    State(state): State<AppState>,
    Path(id): Path<Uuid>,
    Query(query): Query<ExportQuery>,
) -> Result<axum::response::Response, AppError> {
    let data = generation_json(&state, id).await?;
    if data["status"] != "done" {
        return Err(AppError::BadRequest(
            "A exportação fica disponível quando a geração termina.".into(),
        ));
    }
    let doc = ExportDoc {
        titulo: data["titulo"].as_str().unwrap_or("projeto").to_string(),
        contexto: data["contexto"].as_str().unwrap_or("").to_string(),
        resumo: data["resumo_analise"].as_str().unwrap_or("").to_string(),
        ordem_uso: data["ordem_uso"].as_str().unwrap_or("").to_string(),
        checkpoint: data["checkpoint"].as_str().unwrap_or("").to_string(),
        score: data["score_qualidade"].as_f64(),
        segments: data["segmentos"]
            .as_array()
            .cloned()
            .unwrap_or_default()
            .into_iter()
            .map(|segment| ExportSegment {
                ordem: segment["ordem"].as_i64().unwrap_or(0) as i32,
                nome: segment["nome"].as_str().unwrap_or("").to_string(),
                emoji: segment["emoji"].as_str().unwrap_or("").to_string(),
                justificativa: segment["justificativa"].as_str().unwrap_or("").to_string(),
                prompt_md: segment["prompt_md"].as_str().unwrap_or("").to_string(),
                score: segment["score"].as_f64(),
            })
            .collect(),
    };
    let filename = export::slug(&doc.titulo);
    match query.format.as_str() {
        "md" => Ok(download(
            "text/markdown; charset=utf-8",
            &format!("{filename}.md"),
            export::markdown(&doc),
        )),
        "json" => {
            let bytes = serde_json::to_vec_pretty(&export::json_doc(&doc))
                .map_err(|err| AppError::Internal(err.into()))?;
            Ok(download(
                "application/json; charset=utf-8",
                &format!("{filename}.json"),
                bytes,
            ))
        }
        "pdf" => {
            let bytes = export::pdf(&doc)?;
            Ok(download(
                "application/pdf",
                &format!("{filename}.pdf"),
                bytes,
            ))
        }
        "kit" => {
            let bytes = export::architect_kit_zip(&doc);
            Ok(download(
                "application/zip",
                &format!("{filename}-ai-enterprise-architect.zip"),
                bytes,
            ))
        }
        _ => Err(AppError::BadRequest(
            "Formato aceito: md, json, pdf ou kit.".into(),
        )),
    }
}

fn download(
    content_type: &str,
    filename: &str,
    body: impl IntoResponse,
) -> axum::response::Response {
    let mut response = body.into_response();
    let headers = response.headers_mut();
    if let Ok(value) = content_type.parse() {
        headers.insert(header::CONTENT_TYPE, value);
    }
    if let Ok(value) = format!("attachment; filename=\"{filename}\"").parse() {
        headers.insert(header::CONTENT_DISPOSITION, value);
    }
    response
}

fn mask_key(value: &Option<String>) -> Value {
    match value
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
    {
        None => json!({ "configured": false, "hint": "" }),
        Some(key) => {
            let hint: String = key
                .chars()
                .rev()
                .take(4)
                .collect::<String>()
                .chars()
                .rev()
                .collect();
            json!({ "configured": true, "hint": hint })
        }
    }
}

async fn get_settings(State(state): State<AppState>) -> Result<Json<Value>, AppError> {
    let settings = load_settings(&state).await?;
    Ok(Json(json!({
        "deepseek": mask_key(&settings.deepseek_api_key),
        "gemini": mask_key(&settings.gemini_api_key),
        "llama_base_url": settings.llama_base_url,
        "llama_model": settings.llama_model.unwrap_or_default(),
        "default_provider": settings.default_provider,
        "custom_rules": settings.custom_rules,
        "strict_rules": settings.strict_rules
    })))
}

#[derive(Deserialize)]
struct SettingsUpdate {
    #[serde(default)]
    deepseek_api_key: Option<String>,
    #[serde(default)]
    gemini_api_key: Option<String>,
    #[serde(default)]
    llama_base_url: Option<String>,
    #[serde(default)]
    llama_model: Option<String>,
    #[serde(default)]
    default_provider: Option<String>,
    #[serde(default)]
    custom_rules: Option<String>,
    #[serde(default)]
    strict_rules: Option<bool>,
    #[serde(default)]
    clear_deepseek: bool,
    #[serde(default)]
    clear_gemini: bool,
}

async fn put_settings(
    State(state): State<AppState>,
    Json(input): Json<SettingsUpdate>,
) -> Result<Json<Value>, AppError> {
    if let Some(url) = input
        .llama_base_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(AppError::BadRequest(
                "A URL do Llama.cpp precisa começar com http:// ou https://.".into(),
            ));
        }
    }
    if input
        .custom_rules
        .as_ref()
        .is_some_and(|r| r.trim().chars().count() > 4000)
    {
        return Err(AppError::BadRequest(
            "As regras globais podem ter no máximo 4000 caracteres.".into(),
        ));
    }
    if let Some(model) = input
        .llama_model
        .as_deref()
        .filter(|m| !m.trim().is_empty())
    {
        if !llm::valid_model_id(model.trim()) {
            return Err(AppError::BadRequest("Modelo local inválido.".into()));
        }
    }
    let mut tx = state.pool.begin().await?;
    if let Some(provider) = input.default_provider.as_deref() {
        if !matches!(provider, "deepseek" | "gemini" | "llama") {
            return Err(AppError::BadRequest(
                "O modelo padrão precisa ser DeepSeek, Gemini ou Llama.cpp.".into(),
            ));
        }
        sqlx::query("UPDATE settings SET default_provider = $1, updated_at = now() WHERE id = 1")
            .bind(provider)
            .execute(&mut *tx)
            .await?;
    }
    if input.clear_deepseek {
        sqlx::query("UPDATE settings SET deepseek_api_key = NULL, updated_at = now() WHERE id = 1")
            .execute(&mut *tx)
            .await?;
    } else if let Some(key) = input
        .deepseek_api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
    {
        sqlx::query("UPDATE settings SET deepseek_api_key = $1, updated_at = now() WHERE id = 1")
            .bind(key)
            .execute(&mut *tx)
            .await?;
    }
    if input.clear_gemini {
        sqlx::query("UPDATE settings SET gemini_api_key = NULL, updated_at = now() WHERE id = 1")
            .execute(&mut *tx)
            .await?;
    } else if let Some(key) = input
        .gemini_api_key
        .as_deref()
        .map(str::trim)
        .filter(|key| !key.is_empty())
    {
        sqlx::query("UPDATE settings SET gemini_api_key = $1, updated_at = now() WHERE id = 1")
            .bind(key)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(url) = input
        .llama_base_url
        .as_deref()
        .map(str::trim)
        .filter(|url| !url.is_empty())
    {
        sqlx::query("UPDATE settings SET llama_base_url = $1, updated_at = now() WHERE id = 1")
            .bind(url.trim_end_matches('/'))
            .execute(&mut *tx)
            .await?;
    }
    if let Some(model) = input.llama_model.as_deref() {
        let model = model.trim();
        sqlx::query("UPDATE settings SET llama_model = $1, updated_at = now() WHERE id = 1")
            .bind(if model.is_empty() {
                None::<String>
            } else {
                Some(model.to_string())
            })
            .execute(&mut *tx)
            .await?;
    }
    if let Some(rules_text) = input.custom_rules.as_deref() {
        let trimmed = rules_text.trim();
        if trimmed.chars().count() > 4000 {
            return Err(AppError::BadRequest(
                "As regras globais podem ter no máximo 4000 caracteres.".into(),
            ));
        }
        sqlx::query("UPDATE settings SET custom_rules = $1, updated_at = now() WHERE id = 1")
            .bind(trimmed)
            .execute(&mut *tx)
            .await?;
    }
    if let Some(strict) = input.strict_rules {
        sqlx::query("UPDATE settings SET strict_rules = $1, updated_at = now() WHERE id = 1")
            .bind(strict)
            .execute(&mut *tx)
            .await?;
    }
    tx.commit().await?;
    get_settings(State(state)).await
}

#[derive(Deserialize, Default)]
struct TestBody {
    #[serde(default)]
    api_key: Option<String>,
    #[serde(default)]
    base_url: Option<String>,
    #[serde(default)]
    model: Option<String>,
}

async fn test_provider(
    State(state): State<AppState>,
    Path(id): Path<String>,
    Json(body): Json<TestBody>,
) -> Result<Json<Value>, AppError> {
    if !matches!(id.as_str(), "deepseek" | "gemini" | "llama") {
        return Err(AppError::BadRequest("Provedor desconhecido.".into()));
    }
    if id == "llama" {
        let (tested_model, latency_ms, sample) =
            probe_and_record_llama(&state, body.base_url.as_deref(), body.model.as_deref())
                .await
                .map_err(|err| AppError::BadRequest(err.to_string()))?;

        return Ok(Json(json!({
            "ok": true,
            "model": tested_model,
            "latency_ms": latency_ms,
            "amostra": sample.chars().take(180).collect::<String>()
        })));
    }
    let settings = load_settings(&state).await?;
    let model_row: (String, String) =
        sqlx::query_as("SELECT model, base_url FROM providers WHERE id = $1")
            .bind(&id)
            .fetch_optional(&state.pool)
            .await?
            .ok_or(AppError::NotFound)?;

    let (model, base_url, api_key) = match id.as_str() {
        "deepseek" => {
            let key = body
                .api_key
                .clone()
                .filter(|key| !key.trim().is_empty())
                .or(settings.deepseek_api_key)
                .unwrap_or_default();
            if key.trim().is_empty() {
                return Err(AppError::BadRequest(
                    "Informe a chave do DeepSeek antes de testar.".into(),
                ));
            }
            (body.model.unwrap_or(model_row.0), model_row.1, key)
        }
        "gemini" => {
            let key = body
                .api_key
                .clone()
                .filter(|key| !key.trim().is_empty())
                .or(settings.gemini_api_key)
                .unwrap_or_default();
            if key.trim().is_empty() {
                return Err(AppError::BadRequest(
                    "Informe a chave do Gemini antes de testar.".into(),
                ));
            }
            (body.model.unwrap_or(model_row.0), model_row.1, key)
        }
        _ => {
            let configured = body
                .base_url
                .clone()
                .filter(|url| !url.trim().is_empty())
                .unwrap_or(settings.llama_base_url);
            let found = llm::find_llama(&state.http, &configured).await;
            let base = found
                .as_ref()
                .map(|(url, _)| url.clone())
                .unwrap_or(configured);
            let model = body
                .model
                .clone()
                .filter(|model| !model.trim().is_empty() && model != "local")
                .or(settings
                    .llama_model
                    .filter(|model| !model.trim().is_empty() && model != "local"))
                .or_else(|| found.map(|(_, name)| name))
                .unwrap_or_else(|| "lfm2.5-24b-a2b".into());
            (model, base, String::new())
        }
    };

    let timeout = if id == "llama" {
        std::time::Duration::from_secs(60)
    } else {
        std::time::Duration::from_secs(90)
    };
    let completion = llm::complete(
        &state.http,
        &LlmRequest {
            provider_id: id.clone(),
            model: model.clone(),
            base_url,
            api_key,
            system: "Responda somente JSON válido.".into(),
            user: "Devolva exatamente {\"ok\":true}.".into(),
            json_mode: true,
            json_schema: None,
            gbnf_grammar: None,
            max_tokens: 64,
            timeout,
            allow_fallback: true,
        },
        None,
    )
    .await
    .map_err(|err| AppError::BadRequest(err.to_string()))?;

    Ok(Json(json!({
        "ok": completion.text.contains("ok") || completion.text.contains("true"),
        "model": completion.model,
        "amostra": completion.text.chars().take(180).collect::<String>()
    })))
}
