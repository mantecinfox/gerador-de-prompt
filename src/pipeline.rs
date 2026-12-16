use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

use anyhow::Context;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sqlx::PgPool;
use uuid::Uuid;

use crate::audit::{clamp_score, missing_blocks_for_lang, round1, weighted_average, Scores};
use crate::llm::{self, Completion, Control, Halt, JobControl, LlmRequest};
use crate::parse::extract_json;
use crate::prompts;
use crate::rules::{
    self, audit_segment_rules, build_skill_playbook, calibrate_scores, diagnose_context,
    find_skill, format_repair_instructions, normalize_prompt_markdown, ContextDiagnosis,
    DeterministicAudit,
};
use crate::state::AppState;

#[derive(Debug, sqlx::FromRow)]
struct GenerationRow {
    #[allow(dead_code)]
    id: Uuid,
    titulo: String,
    contexto: String,
    idioma: String,
    tom: Option<String>,
    segmentos_esperados: Option<i32>,
    provider_id: String,
    requested_model: Option<String>,
    skill_id: String,
    target_profile: String,
    custom_rules: Option<String>,
}

#[derive(Debug)]
struct RuntimeModel {
    provider_id: String,
    model: String,
    base_url: String,
    api_key: String,
    timeout: Duration,
    allow_fallback: bool,
    global_custom_rules: String,
    strict_rules: bool,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct PlanOutput {
    resumo_analise: String,
    segmentos: Vec<SegmentPlan>,
    #[serde(default)]
    ordem_uso: String,
    #[serde(default)]
    checkpoint: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SegmentPlan {
    nome: String,
    #[serde(default)]
    emoji: String,
    #[serde(default)]
    justificativa: String,
    #[serde(default)]
    escopo_exclusivo: String,
    #[serde(default)]
    nao_cobrir: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
struct SegmentDraft {
    nome: String,
    emoji: String,
    justificativa: String,
    escopo_exclusivo: String,
    nao_cobrir: String,
    prompt_md: String,
}

#[derive(Debug, Clone)]
struct ScoredSegment {
    draft: SegmentDraft,
    score: f64,
    approved: bool,
    det: DeterministicAudit,
    suggestions: Vec<String>,
    detail: Value,
}

#[derive(Debug, Deserialize)]
struct AuditBatch {
    segmentos: Vec<AuditItem>,
}

#[derive(Debug, Clone, Deserialize)]
struct AuditItem {
    #[serde(default)]
    nome: String,
    scores: Scores,
    #[serde(default)]
    pontos_fortes: Vec<String>,
    #[serde(default)]
    pontos_fracos: Vec<String>,
    #[serde(default)]
    sugestoes_melhoria: Vec<String>,
    #[serde(default)]
    blocos_faltando: Vec<String>,
}

pub async fn execute(state: AppState, id: Uuid) -> anyhow::Result<()> {
    {
        let mut jobs = state.jobs.lock().unwrap_or_else(|err| err.into_inner());
        if !jobs.insert(id) {
            return Ok(());
        }
    }
    let result = execute_inner(&state, id).await;
    state
        .jobs
        .lock()
        .unwrap_or_else(|err| err.into_inner())
        .remove(&id);
    if let Err(err) = result {
        mark_failed(&state.pool, id, &err.to_string()).await.ok();
        return Err(err);
    }
    Ok(())
}

struct AbortOnDrop(tokio::task::JoinHandle<()>);

impl Drop for AbortOnDrop {
    fn drop(&mut self) {
        self.0.abort();
    }
}

#[derive(PartialEq, Eq)]
enum Hold {
    Run,
    Leave,
}

async fn execute_inner(state: &AppState, id: Uuid) -> anyhow::Result<()> {
    let row = load_generation(&state.pool, id).await?;
    let runtime = resolve_model(state, &row.provider_id, row.requested_model.as_deref()).await?;
    let diagnosis = diagnose_context(
        &row.titulo,
        &row.contexto,
        row.tom.as_deref(),
        &row.skill_id,
    );
    let mut playbook = build_skill_playbook(
        &diagnosis,
        &row.target_profile,
        &runtime.global_custom_rules,
        row.custom_rules.as_deref(),
    );

    playbook.push_str(&crate::sectors::guidance(&format!(
        "{} {}",
        row.titulo, row.contexto
    )));

    let stage_label = Arc::new(Mutex::new("Analisando projeto e regras".to_string()));
    let watcher_stage = stage_label.clone();

    let (tx, rx) = tokio::sync::watch::channel(JobControl::Run);
    let pool = state.pool.clone();
    let http = state.http.clone();
    let watch_base = runtime.base_url.clone();
    let watch_model = runtime.model.clone();
    let watch_llama = runtime.provider_id == "llama";
    let watcher = tokio::spawn(async move {
        loop {
            tokio::time::sleep(Duration::from_secs(1)).await;
            let status: Option<String> =
                sqlx::query_scalar("SELECT status FROM generations WHERE id = $1")
                    .bind(id)
                    .fetch_optional(&pool)
                    .await
                    .ok()
                    .flatten();
            let signal = match status.as_deref() {
                Some("paused") => JobControl::Pause,
                Some("cancelled") => JobControl::Stop,
                _ => JobControl::Run,
            };
            if signal == JobControl::Run {
                let prefix = watcher_stage
                    .lock()
                    .unwrap_or_else(|e| e.into_inner())
                    .clone();
                if watch_llama {
                    if let Some(activity) =
                        llm::llama_activity(&http, &watch_base, &watch_model).await
                    {
                        let llama_line = llm::progress_line(&watch_model, &activity);
                        let full_line = if prefix.is_empty() {
                            llama_line
                        } else {
                            format!("{prefix} · {llama_line}")
                        };
                        sqlx::query(
                            "UPDATE generations SET progress = $2 WHERE id = $1 AND status = 'processing'",
                        )
                        .bind(id)
                        .bind(&full_line)
                        .execute(&pool)
                        .await
                        .ok();
                    }
                }
            }
            if tx.send(signal).is_err() {
                break;
            }
        }
    });
    let _watcher = AbortOnDrop(watcher);
    let control = Control::new(rx);

    if hold(&state.pool, id).await? == Hold::Leave {
        return Ok(());
    }

    let saved: Option<Value> =
        sqlx::query_scalar("SELECT checkpoint_state FROM generations WHERE id = $1")
            .bind(id)
            .fetch_one(&state.pool)
            .await?;
    let restored: Option<PipelineCheckpoint> = saved
        .map(serde_json::from_value)
        .transpose()
        .context("Checkpoint inválido; progresso preservado para análise")?;
    if let Some(ref c) = restored {
        anyhow::ensure!(
            !c.plan.segmentos.is_empty()
                && c.plan.segmentos.len() <= 8
                && c.drafts.len() <= c.plan.segmentos.len(),
            "Checkpoint com contagem inconsistente"
        );
        anyhow::ensure!(
            c.tokens_in >= 0 && c.tokens_out >= 0,
            "Checkpoint com contadores inválidos"
        );
        for (draft, plan) in c.drafts.iter().zip(&c.plan.segmentos) {
            anyhow::ensure!(
                draft.nome == plan.nome && !draft.prompt_md.trim().is_empty(),
                "Checkpoint com fronteiras inconsistentes"
            );
        }
    }
    let mut tokens_in = restored.as_ref().map_or(0, |c| c.tokens_in);
    let mut tokens_out = restored.as_ref().map_or(0, |c| c.tokens_out);
    let mut used_model = runtime.model.clone();
    let mut healed_segments = 0_usize;

    // =========================================================================
    // ESTÁGIO 1: PLANEJAMENTO ARQUITETURAL (JSON curto, zero markdown aninhado)
    // =========================================================================
    update_stage(
        &state.pool,
        id,
        &stage_label,
        "analisando",
        &format!(
            "Planejando arquitetura com skill {}",
            diagnosis.active_skill_name
        ),
    )
    .await?;

    let plan = if let Some(ref checkpoint) = restored {
        checkpoint.plan.clone()
    } else {
        loop {
            if hold(&state.pool, id).await? == Hold::Leave {
                return Ok(());
            }
            match plan_architecture(state, &runtime, &row, &diagnosis, &playbook, Some(&control))
                .await
            {
                Ok((p, comp)) => {
                    tokens_in += comp.tokens_in;
                    tokens_out += comp.tokens_out;
                    if !comp.model.is_empty() {
                        used_model = comp.model;
                    }
                    break p;
                }
                Err(Halt::Pause) | Err(Halt::Stop) => continue,
                Err(Halt::Stalled) => {
                    return Err(anyhow::anyhow!(
                        "O modelo local parou de avançar durante o planejamento."
                    ));
                }
                Err(Halt::Other(err)) if is_transport(&err) => {
                    if control.snapshot() == JobControl::Stall {
                        return Err(anyhow::anyhow!(
                            "O modelo local parou de avançar. A chamada foi encerrada."
                        ));
                    }
                    return interrupted_or_fail(&state.pool, id, err).await;
                }
                Err(Halt::Other(err)) => {
                    tracing::warn!(error = %err, "planejamento JSON falhou; ativando plano determinístico da skill");
                    break fallback_plan(&row, &diagnosis);
                }
            }
        }
    };

    // =========================================================================
    // ESTÁGIO 2: CONSTRUÇÃO PROFUNDA POR SEGMENTO (Markdown puro, foco 100%)
    // =========================================================================
    let total_segments = plan.segmentos.len();
    let mut drafts: Vec<SegmentDraft> = restored.map_or_else(Vec::new, |c| c.drafts);
    persist_checkpoint(state, id, &plan, &drafts, tokens_in, tokens_out).await?;

    for (idx, seg_plan) in plan.segmentos.iter().enumerate().skip(drafts.len()) {
        loop {
            if hold(&state.pool, id).await? == Hold::Leave {
                return Ok(());
            }
            update_stage(
                &state.pool,
                id,
                &stage_label,
                "gerando",
                &format!(
                    "Construindo segmento {}/{}: {}",
                    idx + 1,
                    total_segments,
                    seg_plan.nome
                ),
            )
            .await?;

            match build_single_segment(state, &runtime, &row, &plan, idx, &playbook, Some(&control))
                .await
            {
                Ok((draft, comp)) => {
                    tokens_in += comp.tokens_in;
                    tokens_out += comp.tokens_out;
                    if !comp.model.is_empty() {
                        used_model = comp.model;
                    }
                    drafts.push(draft);
                    persist_checkpoint(state, id, &plan, &drafts, tokens_in, tokens_out).await?;
                    break;
                }
                Err(Halt::Pause) | Err(Halt::Stop) => continue,
                Err(Halt::Stalled) => {
                    return Err(anyhow::anyhow!(
                        "O modelo local parou de avançar ao gerar o segmento '{}'.",
                        seg_plan.nome
                    ));
                }
                Err(Halt::Other(err)) if is_transport(&err) => {
                    if control.snapshot() == JobControl::Stall {
                        return Err(anyhow::anyhow!(
                            "O modelo local parou de avançar. A chamada foi encerrada."
                        ));
                    }
                    return interrupted_or_fail(&state.pool, id, err).await;
                }
                Err(Halt::Other(err)) => {
                    return Err(err);
                }
            }
        }
    }

    // =========================================================================
    // ESTÁGIO 3: AUDITORIA HÍBRIDA (Regras R01..R12 + LLM) E AUTO-CURA CIRÚRGICA
    // =========================================================================
    if hold(&state.pool, id).await? == Hold::Leave {
        return Ok(());
    }
    update_stage(
        &state.pool,
        id,
        &stage_label,
        "auditando",
        "Auditando 12 regras de engenharia e consistência semântica",
    )
    .await?;

    let mut scored = loop {
        if hold(&state.pool, id).await? == Hold::Leave {
            return Ok(());
        }
        match evaluate_all_segments(state, &runtime, &row, &diagnosis, &drafts, Some(&control))
            .await
        {
            Ok((list, audit_tok)) => {
                tokens_in += audit_tok.0;
                tokens_out += audit_tok.1;
                break list;
            }
            Err(Halt::Pause) | Err(Halt::Stop) => continue,
            Err(Halt::Stalled) => {
                tracing::warn!("auditoria semântica travou no modelo local; prosseguindo com auditoria determinística de regras");
                break evaluate_deterministic_only(
                    &row,
                    &diagnosis,
                    &drafts,
                    &runtime.global_custom_rules,
                    runtime.strict_rules,
                );
            }
            Err(Halt::Other(_)) => {
                break evaluate_deterministic_only(
                    &row,
                    &diagnosis,
                    &drafts,
                    &runtime.global_custom_rules,
                    runtime.strict_rules,
                );
            }
        }
    };

    // Auto-Cura Cirúrgica: repara APENAS os segmentos que violaram regras críticas ou ficaram abaixo da nota de corte
    let min_target_score = rules::approval_threshold(runtime.strict_rules);
    let max_heal_passes = if runtime.strict_rules { 2 } else { 1 };

    for pass in 1..=max_heal_passes {
        let failing_indices: Vec<usize> = scored
            .iter()
            .enumerate()
            .filter(|(_, seg)| !seg.approved || !seg.det.passed || seg.score < min_target_score)
            .map(|(i, _)| i)
            .collect();

        if failing_indices.is_empty() {
            break;
        }

        for seg_idx in failing_indices {
            if hold(&state.pool, id).await? == Hold::Leave {
                return Ok(());
            }
            let current_seg = &scored[seg_idx];
            update_stage(
                &state.pool,
                id,
                &stage_label,
                "auditando",
                &format!(
                    "Auto-cura cirúrgica ({}/{}) em '{}'",
                    pass, max_heal_passes, current_seg.draft.nome
                ),
            )
            .await?;

            let repair_notes =
                format_repair_instructions(&current_seg.det, &current_seg.suggestions);
            if repair_notes.trim().is_empty() {
                continue;
            }

            match repair_single_segment(
                state,
                &runtime,
                &row,
                &current_seg.draft,
                &playbook,
                &repair_notes,
                Some(&control),
            )
            .await
            {
                Ok((repaired_md, comp)) => {
                    tokens_in += comp.tokens_in;
                    tokens_out += comp.tokens_out;

                    let others: Vec<String> = drafts
                        .iter()
                        .enumerate()
                        .filter(|(i, _)| *i != seg_idx)
                        .map(|(_, d)| d.prompt_md.clone())
                        .collect();
                    let combined_custom = merge_custom_rules(
                        &runtime.global_custom_rules,
                        row.custom_rules.as_deref(),
                    );
                    let new_det = audit_segment_rules(
                        &repaired_md,
                        &row.idioma,
                        &diagnosis,
                        &others,
                        combined_custom.as_deref(),
                    );
                    let new_score = weighted_average(&new_det.baseline_scores);
                    let old_crit = current_seg
                        .det
                        .violations
                        .iter()
                        .filter(|v| v.severity == "critical")
                        .count();
                    let new_crit = new_det
                        .violations
                        .iter()
                        .filter(|v| v.severity == "critical")
                        .count();

                    // Aceita o reparo se reduziu violações críticas ou subiu a qualidade
                    if new_crit < old_crit
                        || (new_crit == old_crit && new_score >= current_seg.score)
                    {
                        drafts[seg_idx].prompt_md = repaired_md;
                        healed_segments += 1;
                        persist_checkpoint(state, id, &plan, &drafts, tokens_in, tokens_out)
                            .await?;
                    }
                }
                Err(Halt::Pause) | Err(Halt::Stop) => {
                    if hold(&state.pool, id).await? == Hold::Leave {
                        return Ok(());
                    }
                }
                Err(err) => {
                    tracing::warn!(
                        segment = %current_seg.draft.nome,
                        error = %err,
                        "reparo cirúrgico não concluído; mantendo versão anterior"
                    );
                }
            }
        }

        // Reavalia após a rodada de auto-cura
        if healed_segments > 0 {
            scored = match evaluate_all_segments(
                state,
                &runtime,
                &row,
                &diagnosis,
                &drafts,
                Some(&control),
            )
            .await
            {
                Ok((list, audit_tok)) => {
                    tokens_in += audit_tok.0;
                    tokens_out += audit_tok.1;
                    list
                }
                Err(_) => evaluate_deterministic_only(
                    &row,
                    &diagnosis,
                    &drafts,
                    &runtime.global_custom_rules,
                    runtime.strict_rules,
                ),
            };
        }
    }

    if hold(&state.pool, id).await? == Hold::Leave {
        return Ok(());
    }

    let rules_report = json!({
        "active_skill_id": diagnosis.active_skill_id,
        "active_skill_name": diagnosis.active_skill_name,
        "secondary_skill_id": diagnosis.secondary_skill_id,
        "target_profile": row.target_profile,
        "regulated_domain": diagnosis.regulated_domain,
        "context_completeness_pct": diagnosis.completeness_pct,
        "present_pillars": diagnosis.present_pillars,
        "missing_pillars_handled": diagnosis.missing_pillars,
        "healed_segments_count": healed_segments,
        "strict_rules": runtime.strict_rules,
        "all_approved": scored.iter().all(|s| s.approved),
        "needs_review": scored.iter().any(|s| !s.approved),
        "semantic_audit_complete": scored.iter().all(|s| s.detail["audit_mode"] == "hybrid"),
    });

    save(
        state,
        id,
        &used_model,
        &plan,
        &scored,
        &rules_report,
        tokens_in,
        tokens_out,
    )
    .await?;
    Ok(())
}

async fn update_stage(
    pool: &PgPool,
    id: Uuid,
    stage_holder: &Arc<Mutex<String>>,
    phase: &str,
    progress_msg: &str,
) -> anyhow::Result<()> {
    {
        let mut guard = stage_holder.lock().unwrap_or_else(|e| e.into_inner());
        *guard = progress_msg.to_string();
    }
    sqlx::query(
        "UPDATE generations
         SET status = 'processing', phase = $2, progress = $3, error = NULL
         WHERE id = $1 AND status IN ('pending', 'processing')",
    )
    .bind(id)
    .bind(phase)
    .bind(progress_msg)
    .execute(pool)
    .await?;
    Ok(())
}

async fn plan_architecture(
    state: &AppState,
    runtime: &RuntimeModel,
    row: &GenerationRow,
    diagnosis: &ContextDiagnosis,
    playbook: &str,
    control: Option<&Control>,
) -> Result<(PlanOutput, Completion), Halt> {
    let tom = row
        .tom
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("inferir o tom ideal para o público e domínio");
    let expected = row
        .segmentos_esperados
        .map(|n| format!("EXATAMENTE {n} segmento(s) — obrigatório produzir {n}"))
        .unwrap_or_else(|| {
            "automático (1 a 2 se tarefa única/simples; 3 a 4 se média; 4 a 6 se projeto amplo)"
                .to_string()
        });

    let recommended = find_skill(&diagnosis.active_skill_id)
        .map(|s| s.recommended_segments.join(" | "))
        .unwrap_or_default();

    let mut last_feedback = String::new();
    let mut acc_in = 0;
    let mut acc_out = 0;

    for attempt in 1..=2 {
        let mut user = format!(
            "TÍTULO: {titulo}\nCONTEXTO: {contexto}\nIDIOMA: {idioma}\nTOM: {tom}\nSEGMENTOS_ESPERADOS: {expected}\nSUGESTÃO DE ARQUITETURA DO DOMÍNIO (adapte ao projeto, não copie cegamente): {recommended}\n\n{playbook}",
            titulo = row.titulo,
            contexto = row.contexto,
            idioma = row.idioma,
        );
        if !last_feedback.is_empty() {
            user.push_str(&format!("\n\nCORRIJA O ERRO ANTERIOR: {last_feedback}"));
        }

        let comp = llm::complete(
            &state.http,
            &LlmRequest {
                provider_id: runtime.provider_id.clone(),
                model: runtime.model.clone(),
                base_url: runtime.base_url.clone(),
                api_key: runtime.api_key.clone(),
                system: prompts::planejador().to_string(),
                user,
                json_mode: true,
                json_schema: Some(prompts::plan_json_schema()),
                gbnf_grammar: None,
                max_tokens: if runtime.provider_id == "llama" {
                    2200
                } else {
                    3200
                },
                timeout: runtime.timeout,
                allow_fallback: runtime.allow_fallback,
            },
            control,
        )
        .await?;

        acc_in += comp.tokens_in;
        acc_out += comp.tokens_out;

        let parsed = extract_json(&comp.text).and_then(|v| {
            serde_json::from_value::<PlanOutput>(v).context("JSON fora do contrato de planejamento")
        });

        match parsed {
            Ok(mut plan) if !plan.segmentos.is_empty() => {
                // Ajusta contagem exata caso o usuário tenha fixado `segmentos_esperados`
                if let Some(exp) = row.segmentos_esperados {
                    let exp_usize = (exp.clamp(1, 8)) as usize;
                    if plan.segmentos.len() > exp_usize {
                        plan.segmentos.truncate(exp_usize);
                    } else if plan.segmentos.len() < exp_usize {
                        last_feedback = format!(
                            "Você retornou {} segmento(s), mas SEGMENTOS_ESPERADOS exige exatamente {}.",
                            plan.segmentos.len(),
                            exp_usize
                        );
                        continue;
                    }
                } else if plan.segmentos.len() > 8 {
                    plan.segmentos.truncate(8);
                }

                // Garante nomes e defaults limpos
                for (i, seg) in plan.segmentos.iter_mut().enumerate() {
                    if seg.nome.trim().is_empty() {
                        seg.nome = format!("Segmento {}", i + 1);
                    }
                    if seg.emoji.trim().is_empty() {
                        seg.emoji = "🎯".into();
                    }
                    if seg.escopo_exclusivo.trim().is_empty() {
                        seg.escopo_exclusivo = seg.justificativa.clone();
                    }
                }
                if plan.resumo_analise.trim().is_empty() {
                    plan.resumo_analise = format!(
                        "Projeto '{}' estruturado em {} segmento(s) com a skill {}.",
                        row.titulo,
                        plan.segmentos.len(),
                        diagnosis.active_skill_name
                    );
                }
                if plan.ordem_uso.trim().is_empty() {
                    plan.ordem_uso = default_execution_order(&plan.segmentos);
                }
                if plan.checkpoint.trim().is_empty() {
                    plan.checkpoint = "Quer refinar algum segmento, preencher variáveis personalizadas ou adicionar uma restrição específica?".into();
                }

                return Ok((
                    plan,
                    Completion {
                        tokens_in: acc_in,
                        tokens_out: acc_out,
                        ..comp
                    },
                ));
            }
            Ok(_) => {
                last_feedback =
                    "A lista `segmentos` veio vazia. Inclua pelo menos 1 segmento válido.".into();
            }
            Err(err) => {
                if attempt == 2 {
                    return Err(Halt::Other(err));
                }
                last_feedback =
                    format!("JSON inválido ({err}). Responda SOMENTE um objeto JSON puro e curto.");
            }
        }
    }

    Ok((
        fallback_plan(row, diagnosis),
        Completion {
            text: String::new(),
            tokens_in: acc_in,
            tokens_out: acc_out,
            model: runtime.model.clone(),
            truncated: false,
        },
    ))
}

fn fallback_plan(row: &GenerationRow, diagnosis: &ContextDiagnosis) -> PlanOutput {
    let skill = find_skill(&diagnosis.active_skill_id);
    let emoji = skill.map(|s| s.emoji).unwrap_or("🎯");
    let templates: Vec<&str> = skill
        .map(|s| s.recommended_segments.to_vec())
        .unwrap_or_else(|| vec!["Estratégia e Estrutura Principal", "Execução e Validação"]);

    let target_count = row
        .segmentos_esperados
        .map(|n| n.clamp(1, 8) as usize)
        .unwrap_or_else(|| {
            if row.contexto.split_whitespace().count() < 25 {
                2
            } else {
                templates.len().min(3)
            }
        });

    let mut segmentos = Vec::new();
    for i in 0..target_count {
        let base_name = templates.get(i).copied().unwrap_or_else(|| match i {
            0 => "Estratégia e Arquitetura",
            1 => "Execução Principal",
            2 => "Revisão, Testes e Qualidade",
            3 => "Operação e Atendimento",
            4 => "Métricas e Experimentos",
            5 => "Distribuição e Comunicação",
            6 => "Governança e Riscos",
            _ => "Evolução e Escalabilidade",
        });
        segmentos.push(SegmentPlan {
            nome: format!("{} — Frente {}", base_name.trim(), i + 1),
            emoji: emoji.to_string(),
            justificativa: format!(
                "Cobre de forma exclusiva a frente '{base_name}' para {}.",
                row.titulo
            ),
            escopo_exclusivo: format!(
                "Entregável completo de {base_name} adaptado a {}.",
                row.titulo
            ),
            nao_cobrir: "Não repetir os entregáveis dos demais segmentos do pacote.".into(),
        });
    }

    if diagnosis.regulated_domain
        && row.segmentos_esperados.is_none()
        && !segmentos
            .iter()
            .any(|s| s.nome.to_lowercase().contains("compliance"))
    {
        segmentos.push(SegmentPlan {
            nome: "Compliance, Ética e Salvaguardas".into(),
            emoji: "⚖️".into(),
            justificativa:
                "Obrigatório para blindagem ética, legal e regulatória em domínio sensível.".into(),
            escopo_exclusivo:
                "Checklist regulatório, limites éticos, LGPD e pontos que exigem validação humana."
                    .into(),
            nao_cobrir: "Não refazer a execução operacional principal dos segmentos anteriores."
                .into(),
        });
    }

    let names: Vec<String> = segmentos.iter().map(|s| s.nome.clone()).collect();
    for (i, segment) in segmentos.iter_mut().enumerate() {
        segment.nao_cobrir = format!(
            "Não repetir as entregas das frentes: {}",
            names
                .iter()
                .enumerate()
                .filter(|(j, _)| *j != i)
                .map(|(_, n)| n.as_str())
                .collect::<Vec<_>>()
                .join("; ")
        );
    }
    let ordem_uso = default_execution_order(&segmentos);
    PlanOutput {
        resumo_analise: format!(
            "Análise estruturada com a skill '{}'. Lacunas detectadas na entrada foram convertidas em premissas conservadoras e variáveis editáveis [ENTRE_COLCHETES] para facilitar o uso imediato.",
            diagnosis.active_skill_name
        ),
        segmentos,
        ordem_uso,
        checkpoint: "Revise as variáveis [ENTRE_COLCHETES] ou clique em Refinar para ajustar qualquer detalhe.".into(),
    }
}

fn default_execution_order(segmentos: &[SegmentPlan]) -> String {
    segmentos
        .iter()
        .enumerate()
        .map(|(i, s)| format!("{}. {}", i + 1, s.nome))
        .collect::<Vec<_>>()
        .join(" → ")
}

async fn build_single_segment(
    state: &AppState,
    runtime: &RuntimeModel,
    row: &GenerationRow,
    plan: &PlanOutput,
    index: usize,
    playbook: &str,
    control: Option<&Control>,
) -> Result<(SegmentDraft, Completion), Halt> {
    let seg = &plan.segmentos[index];
    let tom = row
        .tom
        .as_deref()
        .filter(|t| !t.trim().is_empty())
        .unwrap_or("adequado ao público e especialidade");

    let siblings = plan
        .segmentos
        .iter()
        .enumerate()
        .filter(|(i, _)| *i != index)
        .map(|(i, other)| {
            format!(
                "- Segmento {} ({}): {}",
                i + 1,
                other.nome,
                other.escopo_exclusivo
            )
        })
        .collect::<Vec<_>>()
        .join("\n");

    let siblings_note = if siblings.is_empty() {
        "Este é um projeto de segmento único (cubra o objetivo ponta a ponta sem lacunas)."
            .to_string()
    } else {
        format!(
            "OUTROS SEGMENTOS DO PACOTE (PROIBIDO INVADIR OU REPETIR ESTES ESCOPOS):\n{siblings}"
        )
    };

    let user = format!(
        r#"PROJETO DO USUÁRIO
TÍTULO: {titulo}
CONTEXTO ORIGINAL: {contexto}
IDIOMA OBRIGATÓRIO: {idioma}
TOM DE VOZ: {tom}
RESUMO ARQUITETURAL: {resumo}

SEGMENTO ATUAL A CONSTRUIR ({atual}/{total})
NOME DO SEGMENTO: {nome}
JUSTIFICATIVA: {justificativa}
ESCOPO EXCLUSIVO (O QUE ESTE PROMPT DEVE PRODUZIR): {escopo}
FRONTEIRA NEGATIVA (NÃO COBRIR AQUI): {nao_cobrir}

{siblings_note}

{playbook}

Construa agora o prompt completo em Markdown puro para o segmento "{nome}", iniciando diretamente no primeiro título `#` obrigatório."#,
        titulo = row.titulo,
        contexto = row.contexto,
        idioma = row.idioma,
        resumo = plan.resumo_analise,
        atual = index + 1,
        total = plan.segmentos.len(),
        nome = seg.nome,
        justificativa = seg.justificativa,
        escopo = seg.escopo_exclusivo,
        nao_cobrir = seg.nao_cobrir,
    );

    let comp = llm::complete(
        &state.http,
        &LlmRequest {
            provider_id: runtime.provider_id.clone(),
            model: runtime.model.clone(),
            base_url: runtime.base_url.clone(),
            api_key: runtime.api_key.clone(),
            system: prompts::construtor_segmento(&row.idioma),
            user,
            json_mode: false,
            json_schema: None,
            gbnf_grammar: None,
            max_tokens: if runtime.provider_id == "llama" {
                4200
            } else {
                6000
            },
            timeout: runtime.timeout,
            allow_fallback: runtime.allow_fallback,
        },
        control,
    )
    .await?;

    let cleaned_md = extract_or_normalize_markdown(&comp.text, &row.idioma);
    if cleaned_md.trim().is_empty() {
        return Err(Halt::Other(anyhow::anyhow!(
            "o modelo retornou prompt vazio no segmento '{}'",
            seg.nome
        )));
    }

    Ok((
        SegmentDraft {
            nome: seg.nome.clone(),
            emoji: if seg.emoji.trim().is_empty() {
                "🎯".into()
            } else {
                seg.emoji.clone()
            },
            justificativa: seg.justificativa.clone(),
            escopo_exclusivo: seg.escopo_exclusivo.clone(),
            nao_cobrir: seg.nao_cobrir.clone(),
            prompt_md: cleaned_md,
        },
        comp,
    ))
}

async fn repair_single_segment(
    state: &AppState,
    runtime: &RuntimeModel,
    row: &GenerationRow,
    draft: &SegmentDraft,
    playbook: &str,
    repair_notes: &str,
    control: Option<&Control>,
) -> Result<(String, Completion), Halt> {
    let user = format!(
        r#"PROJETO ORIGINAL
TÍTULO: {titulo}
CONTEXTO: {contexto}
IDIOMA: {idioma}
SEGMENTO: {nome}
ESCOPO EXCLUSIVO: {escopo}
NÃO COBRIR: {nao_cobrir}

{playbook}

VIOLAÇÕES DE REGRAS A CORRIGIR OBRIGATORIAMENTE:
{repair_notes}

PROMPT ATUAL PARA REPARAR:
{prompt_md}"#,
        titulo = row.titulo,
        contexto = row.contexto,
        idioma = row.idioma,
        nome = draft.nome,
        escopo = draft.escopo_exclusivo,
        nao_cobrir = draft.nao_cobrir,
        prompt_md = draft.prompt_md,
    );

    let comp = llm::complete(
        &state.http,
        &LlmRequest {
            provider_id: runtime.provider_id.clone(),
            model: runtime.model.clone(),
            base_url: runtime.base_url.clone(),
            api_key: runtime.api_key.clone(),
            system: prompts::reparador_cirurgico(&row.idioma),
            user,
            json_mode: false,
            json_schema: None,
            gbnf_grammar: None,
            max_tokens: if runtime.provider_id == "llama" {
                4500
            } else {
                6000
            },
            timeout: runtime.timeout,
            allow_fallback: runtime.allow_fallback,
        },
        control,
    )
    .await?;

    let cleaned = extract_or_normalize_markdown(&comp.text, &row.idioma);
    Ok((cleaned, comp))
}

fn extract_or_normalize_markdown(raw: &str, idioma: &str) -> String {
    // Caso algum modelo devolva JSON `{"prompt_md": "..."}` mesmo em modo markdown, extrai com segurança
    if raw.trim_start().starts_with('{') {
        if let Ok(val) = extract_json(raw) {
            if let Some(md) = val["prompt_md"].as_str() {
                return normalize_prompt_markdown(md, idioma);
            }
        }
    }
    normalize_prompt_markdown(raw, idioma)
}

fn merge_custom_rules(global: &str, project: Option<&str>) -> Option<String> {
    let g = global.trim();
    let p = project.unwrap_or("").trim();
    match (g.is_empty(), p.is_empty()) {
        (true, true) => None,
        (false, true) => Some(g.to_string()),
        (true, false) => Some(p.to_string()),
        (false, false) => Some(format!("{g}\n{p}")),
    }
}

async fn evaluate_all_segments(
    state: &AppState,
    runtime: &RuntimeModel,
    row: &GenerationRow,
    diagnosis: &ContextDiagnosis,
    drafts: &[SegmentDraft],
    control: Option<&Control>,
) -> Result<(Vec<ScoredSegment>, (i32, i32)), Halt> {
    let mut items = Vec::new();
    let mut tokens = (0, 0);
    for draft in drafts {
        let user = format!("CONTEXTO_ORIGINAL\nTÍTULO: {}\nCONTEXTO: {}\nIDIOMA: {}\nAudite somente este segmento, mantendo seu nome exato: {}\nESCOPO EXCLUSIVO: {}\n{}", row.titulo, row.contexto, row.idioma, draft.nome, draft.escopo_exclusivo, draft.prompt_md);
        let result = llm::complete(
            &state.http,
            &LlmRequest {
                provider_id: runtime.provider_id.clone(),
                model: runtime.model.clone(),
                base_url: runtime.base_url.clone(),
                api_key: runtime.api_key.clone(),
                system: prompts::auditor().to_string(),
                user,
                json_mode: true,
                json_schema: Some(prompts::audit_json_schema()),
                gbnf_grammar: None,
                max_tokens: 2600,
                timeout: runtime.timeout,
                allow_fallback: runtime.allow_fallback,
            },
            control,
        )
        .await;
        match result {
            Ok(c) => {
                tokens.0 += c.tokens_in;
                tokens.1 += c.tokens_out;
                if let Ok(value) = extract_json(&c.text) {
                    if let Ok(batch) = serde_json::from_value::<AuditBatch>(value) {
                        if let Some(item) = batch
                            .segmentos
                            .into_iter()
                            .find(|i| i.nome.eq_ignore_ascii_case(&draft.nome))
                        {
                            items.push(item);
                        }
                    }
                }
            }
            Err(Halt::Pause) => return Err(Halt::Pause),
            Err(Halt::Stop) => return Err(Halt::Stop),
            Err(Halt::Stalled) => return Err(Halt::Stalled),
            Err(err) => {
                tracing::warn!(segment = %draft.nome, error = %err, "Auditoria semântica indisponível; avaliação determinística registrada")
            }
        }
    }
    let custom = merge_custom_rules(&runtime.global_custom_rules, row.custom_rules.as_deref());
    Ok((
        build_scored_segments(
            drafts,
            &row.idioma,
            diagnosis,
            custom.as_deref(),
            Some(&items),
            runtime.strict_rules,
        ),
        tokens,
    ))
}

fn evaluate_deterministic_only(
    row: &GenerationRow,
    diagnosis: &ContextDiagnosis,
    drafts: &[SegmentDraft],
    global_custom_rules: &str,
    strict_rules: bool,
) -> Vec<ScoredSegment> {
    let combined_custom = merge_custom_rules(global_custom_rules, row.custom_rules.as_deref());
    build_scored_segments(
        drafts,
        &row.idioma,
        diagnosis,
        combined_custom.as_deref(),
        None,
        strict_rules,
    )
}

fn build_scored_segments(
    drafts: &[SegmentDraft],
    idioma: &str,
    diagnosis: &ContextDiagnosis,
    custom_rules: Option<&str>,
    llm_items: Option<&[AuditItem]>,
    strict_rules: bool,
) -> Vec<ScoredSegment> {
    drafts
        .iter()
        .enumerate()
        .map(|(index, draft)| {
            let others: Vec<String> = drafts
                .iter()
                .enumerate()
                .filter(|(i, _)| *i != index)
                .map(|(_, d)| d.prompt_md.clone())
                .collect();

            let det =
                audit_segment_rules(&draft.prompt_md, idioma, diagnosis, &others, custom_rules);
            let missing = missing_blocks_for_lang(&draft.prompt_md, idioma)
                .into_iter()
                .map(str::to_string)
                .collect::<Vec<_>>();

            let llm_item = llm_items.and_then(|list| {
                list.iter()
                    .find(|item| item.nome.eq_ignore_ascii_case(&draft.nome))
            });

            let mut calibrated = calibrate_scores(&det, llm_item.map(|item| &item.scores));
            if !missing.is_empty() {
                calibrated.completude = calibrated.completude.min(4.0);
            }
            calibrated.especificidade = clamp_score(calibrated.especificidade);
            calibrated.completude = clamp_score(calibrated.completude);
            calibrated.acionabilidade = clamp_score(calibrated.acionabilidade);
            calibrated.redundancia = clamp_score(calibrated.redundancia);
            calibrated.independencia = clamp_score(calibrated.independencia);
            calibrated.verificabilidade = clamp_score(calibrated.verificabilidade);

            let mut fortes = llm_item
                .map(|i| i.pontos_fortes.clone())
                .unwrap_or_default();
            if fortes.is_empty() {
                fortes.extend(det.passed_rules.iter().take(4).cloned());
            }

            let mut fracos = llm_item
                .map(|i| i.pontos_fracos.clone())
                .unwrap_or_default();
            for v in &det.violations {
                let msg = format!("[{}] {}", v.code, v.message);
                if !fracos.iter().any(|f| f.contains(&v.code)) {
                    fracos.push(msg);
                }
            }

            let mut melhorias = llm_item
                .map(|i| i.sugestoes_melhoria.clone())
                .unwrap_or_default();
            for v in &det.violations {
                if !melhorias.iter().any(|m| m == &v.fix_hint) {
                    melhorias.push(v.fix_hint.clone());
                }
            }

            let mut blocos = llm_item
                .map(|i| i.blocos_faltando.clone())
                .unwrap_or_default();
            for b in &missing {
                if !blocos.iter().any(|have| have.eq_ignore_ascii_case(b)) {
                    blocos.push(b.clone());
                }
            }

            let media = weighted_average(&calibrated);
            let aprovado = rules::is_approved(&det, media, strict_rules) && blocos.is_empty();

            let detail = json!({
                "audit_mode": if llm_item.is_some() { "hybrid" } else { "deterministic_only" },
                "approval_threshold": rules::approval_threshold(strict_rules),
                "scores": calibrated,
                "media_ponderada": media,
                "aprovado": aprovado,
                "skill_id": diagnosis.active_skill_id,
                "skill_name": diagnosis.active_skill_name,
                "pontos_fortes": fortes,
                "pontos_fracos": fracos,
                "sugestoes_melhoria": melhorias,
                "blocos_faltando": blocos,
                "regras_aprovadas": det.passed_rules,
                "violacoes_regras": det.violations,
                "variaveis": det.variables,
                "termos_ancorados": det.anchored_terms,
            });

            ScoredSegment {
                draft: draft.clone(),
                score: media,
                approved: aprovado,
                det,
                suggestions: melhorias,
                detail,
            }
        })
        .collect()
}

async fn interrupted_or_fail(pool: &PgPool, id: Uuid, err: anyhow::Error) -> anyhow::Result<()> {
    let status: Option<String> = sqlx::query_scalar("SELECT status FROM generations WHERE id = $1")
        .bind(id)
        .fetch_optional(pool)
        .await?;
    match status.as_deref() {
        Some("paused") | Some("cancelled") => Ok(()),
        _ => Err(err),
    }
}

async fn hold(pool: &PgPool, id: Uuid) -> anyhow::Result<Hold> {
    loop {
        let status: Option<String> =
            sqlx::query_scalar("SELECT status FROM generations WHERE id = $1")
                .bind(id)
                .fetch_optional(pool)
                .await?;
        match status.as_deref() {
            Some("paused") => tokio::time::sleep(Duration::from_millis(400)).await,
            Some("pending") | Some("processing") => return Ok(Hold::Run),
            _ => return Ok(Hold::Leave),
        }
    }
}

fn is_transport(err: &anyhow::Error) -> bool {
    let text = format!("{err:#}").to_lowercase();
    text.contains("indisponível")
        || text.contains("não foi possível contactar")
        || text.contains("nao foi possivel contactar")
        || text.contains("timed out")
        || text.contains("error sending request")
        || text.contains("connection")
        || text.contains("dns")
}

#[allow(clippy::too_many_arguments)]
async fn save(
    state: &AppState,
    id: Uuid,
    model_used: &str,
    plan: &PlanOutput,
    scored: &[ScoredSegment],
    rules_report: &Value,
    tokens_in: i32,
    tokens_out: i32,
) -> anyhow::Result<()> {
    let score = if scored.is_empty() {
        None
    } else {
        Some(round1(
            scored.iter().map(|segment| segment.score).sum::<f64>() / scored.len() as f64,
        ))
    };
    let checkpoint = if plan.checkpoint.trim().is_empty() {
        "Quer refinar algum segmento, preencher variáveis ou endurecer alguma restrição?"
            .to_string()
    } else {
        plan.checkpoint.clone()
    };

    let mut tx = state.pool.begin().await?;
    let updated = sqlx::query(
        "UPDATE generations
         SET status = 'done',
             phase = 'pronto',
             resumo_analise = $2,
             ordem_uso = $3,
             checkpoint = $4,
             score_qualidade = $5,
             model_used = $6,
             tokens_input = $7,
             tokens_output = $8,
             rules_report = $9,
             error = NULL,
             progress = NULL,
             checkpoint_state = NULL,
             finished_at = now()
         WHERE id = $1 AND status IN ('pending', 'processing')",
    )
    .bind(id)
    .bind(&plan.resumo_analise)
    .bind(&plan.ordem_uso)
    .bind(&checkpoint)
    .bind(score)
    .bind(model_used)
    .bind(tokens_in)
    .bind(tokens_out)
    .bind(rules_report)
    .execute(&mut *tx)
    .await?;
    if updated.rows_affected() == 0 {
        tx.rollback().await?;
        return Ok(());
    }

    sqlx::query("DELETE FROM segments WHERE generation_id = $1")
        .bind(id)
        .execute(&mut *tx)
        .await?;
    for (index, segment) in scored.iter().enumerate() {
        let emoji = if segment.draft.emoji.trim().is_empty() {
            "🎯".to_string()
        } else {
            segment.draft.emoji.clone()
        };
        sqlx::query(
            "INSERT INTO segments (generation_id, ordem, nome, emoji, justificativa, prompt_md, score, score_detail)
             VALUES ($1, $2, $3, $4, $5, $6, $7, $8)",
        )
        .bind(id)
        .bind((index as i32) + 1)
        .bind(&segment.draft.nome)
        .bind(emoji)
        .bind(&segment.draft.justificativa)
        .bind(&segment.draft.prompt_md)
        .bind(segment.score)
        .bind(&segment.detail)
        .execute(&mut *tx)
        .await?;
    }
    tx.commit().await?;
    Ok(())
}

async fn resolve_model(
    state: &AppState,
    provider_id: &str,
    requested: Option<&str>,
) -> anyhow::Result<RuntimeModel> {
    #[allow(clippy::type_complexity)]
    let row: (
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        String,
        Option<String>,
        String,
        bool,
    ) = sqlx::query_as(
        "SELECT p.id, p.model, p.base_url, s.deepseek_api_key, s.gemini_api_key,
                s.llama_base_url, s.llama_model, s.custom_rules, s.strict_rules
         FROM providers p
         CROSS JOIN settings s
         WHERE p.id = $1 AND s.id = 1",
    )
    .bind(provider_id)
    .fetch_optional(&state.pool)
    .await?
    .context("provedor desconhecido")?;

    let (
        id,
        model,
        base_url,
        deepseek_key,
        gemini_key,
        llama_url,
        llama_model,
        global_custom_rules,
        strict_rules,
    ) = row;
    let timeout = if id == "llama" {
        Duration::from_secs(600)
    } else {
        Duration::from_secs(180)
    };

    let (model, base_url, api_key) = if id == "deepseek" {
        let key = deepseek_key.unwrap_or_default();
        if key.trim().is_empty() {
            anyhow::bail!("Configure a chave do DeepSeek em Configurações (ou use o Llama.cpp local gratuito).");
        }
        (model, base_url, key)
    } else if id == "gemini" {
        let key = gemini_key.unwrap_or_default();
        if key.trim().is_empty() {
            anyhow::bail!(
                "Configure a chave do Gemini em Configurações (ou use o Llama.cpp local gratuito)."
            );
        }
        (model, base_url, key)
    } else {
        let configured = if llama_url.trim().is_empty() {
            base_url
        } else {
            llama_url
        };
        let found = llm::find_llama(&state.http, &configured).await;
        let base = found
            .as_ref()
            .map(|(url, _)| url.clone())
            .unwrap_or_else(|| llm::normalize_llama_base(&configured));
        let model = if let Some(name) =
            llama_model.filter(|name| !name.trim().is_empty() && name != "local")
        {
            name
        } else if let Some((_, name)) = found {
            name
        } else if model != "local" {
            model
        } else {
            "lfm2.5-24b-a2b".to_string()
        };
        (model, base, String::new())
    };

    let requested = requested.map(str::trim).filter(|name| !name.is_empty());
    let allow_fallback = requested.is_none();
    let model = requested.map(str::to_string).unwrap_or(model);

    Ok(RuntimeModel {
        provider_id: id,
        model,
        base_url,
        api_key,
        timeout,
        allow_fallback,
        global_custom_rules,
        strict_rules,
    })
}

async fn load_generation(pool: &PgPool, id: Uuid) -> anyhow::Result<GenerationRow> {
    sqlx::query_as::<_, GenerationRow>(
        "SELECT id, titulo, contexto, idioma, tom, segmentos_esperados, provider_id,
                requested_model, skill_id, target_profile, custom_rules
         FROM generations WHERE id = $1",
    )
    .bind(id)
    .fetch_optional(pool)
    .await?
    .context("geração não encontrada")
}

async fn mark_failed(pool: &PgPool, id: Uuid, error: &str) -> anyhow::Result<()> {
    sqlx::query(
        "UPDATE generations
         SET status = 'failed', phase = 'erro', error = $2, finished_at = now()
         WHERE id = $1 AND status IN ('pending', 'processing')",
    )
    .bind(id)
    .bind(error)
    .execute(pool)
    .await?;
    Ok(())
}

#[derive(Debug, Deserialize)]
struct RefineOutput {
    #[serde(default)]
    interpretacao: String,
    #[serde(default)]
    conflitos: Vec<String>,
    prompt_md: String,
    #[serde(default)]
    changelog: Vec<String>,
}

pub struct RefineResult {
    pub interpretacao: String,
    pub conflitos: Vec<String>,
    pub changelog: Vec<String>,
    pub prompt_md: String,
    pub score: f64,
    pub score_detail: Value,
}

pub async fn refine(
    state: &AppState,
    generation_id: Uuid,
    segment_id: Uuid,
    instruction: &str,
) -> anyhow::Result<RefineResult> {
    #[allow(clippy::type_complexity)]
    let current: (
        String,
        String,
        String,
        String,
        String,
        Option<String>,
        Option<String>,
        Option<String>,
        String,
        String,
        Option<String>,
    ) = sqlx::query_as(
        "SELECT s.prompt_md, s.nome, g.titulo, g.contexto, g.provider_id, g.idioma,
                g.model_used, g.requested_model, g.skill_id, g.target_profile, g.custom_rules
         FROM segments s
         JOIN generations g ON g.id = s.generation_id
         WHERE s.id = $1 AND g.id = $2",
    )
    .bind(segment_id)
    .bind(generation_id)
    .fetch_optional(&state.pool)
    .await?
    .context("segmento não encontrado")?;

    let (
        prompt_md,
        nome,
        titulo,
        contexto,
        provider_id,
        idioma,
        model_used,
        requested_model,
        skill_id,
        target_profile,
        project_custom_rules,
    ) = current;
    let idioma = idioma.unwrap_or_else(|| "pt-BR".to_string());
    let chosen = model_used.as_deref().or(requested_model.as_deref());
    let runtime = resolve_model(state, &provider_id, chosen).await?;

    let diagnosis = diagnose_context(&titulo, &contexto, None, &skill_id);
    let playbook = build_skill_playbook(
        &diagnosis,
        &target_profile,
        &runtime.global_custom_rules,
        project_custom_rules.as_deref(),
    );

    let playbook = format!(
        "{}{}",
        playbook,
        crate::sectors::guidance(&format!("{titulo} {contexto}"))
    );

    let user = format!(
        "CONTEXTO_ORIGINAL\nTÍTULO: {titulo}\nCONTEXTO: {contexto}\nIDIOMA: {idioma}\nSEGMENTO: {nome}\n\n{playbook}\n\nINSTRUCAO:\n{instruction}\n\nPROMPT_ATUAL:\n{prompt_md}"
    );
    let completion = llm::complete(
        &state.http,
        &LlmRequest {
            provider_id: runtime.provider_id.clone(),
            model: runtime.model.clone(),
            base_url: runtime.base_url.clone(),
            api_key: runtime.api_key.clone(),
            system: if runtime.provider_id == "llama" {
                prompts::reparador_cirurgico(&idioma)
            } else {
                prompts::refinador(&idioma)
            },
            user,
            json_mode: runtime.provider_id != "llama",
            json_schema: None,
            gbnf_grammar: None,
            max_tokens: if runtime.provider_id == "llama" {
                5000
            } else {
                8000
            },
            timeout: runtime.timeout,
            allow_fallback: runtime.allow_fallback,
        },
        None,
    )
    .await
    .map_err(|err| anyhow::anyhow!("{err}"))?;

    // Fallback resiliente: se o modelo local quebrar escape JSON mas entregar Markdown completo, ou se precisar de modo Markdown puro
    let refined: RefineOutput = match extract_json(&completion.text)
        .and_then(|v| serde_json::from_value::<RefineOutput>(v).context("formato JSON inesperado"))
    {
        Ok(mut out) => {
            out.prompt_md = normalize_prompt_markdown(&out.prompt_md, &idioma);
            out
        }
        Err(_) => {
            let direct_md = normalize_prompt_markdown(&completion.text, &idioma);
            if missing_blocks_for_lang(&direct_md, &idioma).is_empty() {
                RefineOutput {
                    interpretacao: "Ajuste aplicado diretamente sobre os blocos do prompt.".into(),
                    conflitos: Vec::new(),
                    prompt_md: direct_md,
                    changelog: vec!["Prompt atualizado conforme instrução solicitada.".into()],
                }
            } else {
                // Reexecuta em Markdown puro sem risco de escape JSON
                let fallback_draft = SegmentDraft {
                    nome: nome.clone(),
                    emoji: "🎯".into(),
                    justificativa: String::new(),
                    escopo_exclusivo: nome.clone(),
                    nao_cobrir: String::new(),
                    prompt_md: prompt_md.clone(),
                };
                let (repaired_md, _) = repair_single_segment(
                    state,
                    &runtime,
                    &GenerationRow {
                        id: generation_id,
                        titulo: titulo.clone(),
                        contexto: contexto.clone(),
                        idioma: idioma.clone(),
                        tom: None,
                        segmentos_esperados: None,
                        provider_id: provider_id.clone(),
                        requested_model: requested_model.clone(),
                        skill_id: skill_id.clone(),
                        target_profile: target_profile.clone(),
                        custom_rules: project_custom_rules.clone(),
                    },
                    &fallback_draft,
                    &playbook,
                    instruction,
                    None,
                )
                .await
                .map_err(|err| anyhow::anyhow!("{err}"))?;
                RefineOutput {
                    interpretacao: "Refinamento cirúrgico aplicado em modo Markdown puro.".into(),
                    conflitos: Vec::new(),
                    prompt_md: repaired_md,
                    changelog: vec!["Ajuste solicitado aplicado preservando os 9 blocos.".into()],
                }
            }
        }
    };

    let missing = missing_blocks_for_lang(&refined.prompt_md, &idioma);
    if !missing.is_empty() {
        anyhow::bail!(
            "o refinamento removeu blocos obrigatórios ({}) e foi descartado",
            missing.join(", ")
        );
    }

    // Reavalia regras e atualiza score real do segmento e da geração!
    let other_prompts: Vec<String> =
        sqlx::query_scalar("SELECT prompt_md FROM segments WHERE generation_id = $1 AND id <> $2")
            .bind(generation_id)
            .bind(segment_id)
            .fetch_all(&state.pool)
            .await?;

    let combined_custom = merge_custom_rules(
        &runtime.global_custom_rules,
        project_custom_rules.as_deref(),
    );
    let det = audit_segment_rules(
        &refined.prompt_md,
        &idioma,
        &diagnosis,
        &other_prompts,
        combined_custom.as_deref(),
    );
    let new_score = weighted_average(&det.baseline_scores);
    let new_detail = json!({
        "audit_mode": "deterministic_only",
        "approval_threshold": rules::approval_threshold(runtime.strict_rules),
        "scores": det.baseline_scores,
        "media_ponderada": new_score,
        "aprovado": rules::is_approved(&det, new_score, runtime.strict_rules),
        "skill_id": diagnosis.active_skill_id,
        "skill_name": diagnosis.active_skill_name,
        "pontos_fortes": det.passed_rules.iter().take(5).cloned().collect::<Vec<_>>(),
        "pontos_fracos": det.violations.iter().map(|v| format!("[{}] {}", v.code, v.message)).collect::<Vec<_>>(),
        "sugestoes_melhoria": det.violations.iter().map(|v| v.fix_hint.clone()).collect::<Vec<_>>(),
        "blocos_faltando": Vec::<String>::new(),
        "regras_aprovadas": det.passed_rules,
        "violacoes_regras": det.violations,
        "variaveis": rules::extract_variables(&refined.prompt_md),
        "termos_ancorados": det.anchored_terms,
    });

    let changelog = refined.changelog.join("\n");
    let conflitos = refined.conflitos.join("\n");
    let mut tx = state.pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext($1))")
        .bind(generation_id.to_string())
        .execute(&mut *tx)
        .await?;
    let latest: String =
        sqlx::query_scalar("SELECT prompt_md FROM segments WHERE id=$1 FOR UPDATE")
            .bind(segment_id)
            .fetch_one(&mut *tx)
            .await?;
    anyhow::ensure!(
        latest == prompt_md,
        "O segmento mudou durante o refinamento; recarregue antes de tentar novamente."
    );
    sqlx::query(
        "INSERT INTO refinements (segment_id, instruction, prompt_md_before, prompt_md_after, interpretacao, conflitos, changelog)
         VALUES ($1, $2, $3, $4, $5, $6, $7)",
    )
    .bind(segment_id)
    .bind(instruction)
    .bind(&prompt_md)
    .bind(&refined.prompt_md)
    .bind(&refined.interpretacao)
    .bind(&conflitos)
    .bind(&changelog)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE segments SET prompt_md = $2, score = $3, score_detail = $4 WHERE id = $1")
        .bind(segment_id)
        .bind(&refined.prompt_md)
        .bind(new_score)
        .bind(&new_detail)
        .execute(&mut *tx)
        .await?;

    // Recalcula média geral da geração
    sqlx::query(
        "UPDATE generations
         SET score_qualidade = ROUND((SELECT AVG(score) FROM segments WHERE generation_id = $1)::numeric, 1)::double precision
         WHERE id = $1",
    )
    .bind(generation_id)
    .execute(&mut *tx)
    .await?;

    sqlx::query("UPDATE generations SET rules_report = COALESCE(rules_report, '{}'::jsonb) || jsonb_build_object('all_approved', (SELECT bool_and(COALESCE((score_detail->>'aprovado')::boolean,false)) FROM segments WHERE generation_id=$1), 'needs_review', (SELECT NOT bool_and(COALESCE((score_detail->>'aprovado')::boolean,false)) FROM segments WHERE generation_id=$1), 'semantic_audit_complete', false) WHERE id=$1")
        .bind(generation_id).execute(&mut *tx).await?;
    tx.commit().await?;
    Ok(RefineResult {
        interpretacao: refined.interpretacao,
        conflitos: refined.conflitos,
        changelog: refined.changelog,
        prompt_md: refined.prompt_md,
        score: new_score,
        score_detail: new_detail,
    })
}

pub async fn provider_ready(state: &AppState, provider_id: &str) -> anyhow::Result<()> {
    let _: RuntimeModel = resolve_model(state, provider_id, None).await?;
    if provider_id == "llama" {
        let url: String = sqlx::query_scalar("SELECT llama_base_url FROM settings WHERE id = 1")
            .fetch_one(&state.pool)
            .await?;
        if llm::find_llama(&state.http, &url).await.is_none() {
            anyhow::bail!(
                "Llama.cpp local indisponível nas portas 8081, 8085, 8090 e 8080. Suba o llama-server ou ajuste a URL em Configurações."
            );
        }
    }
    Ok(())
}

/// Executa um micro-teste real contra o modelo local do Llama.cpp e grava o resultado em `model_checks`,
/// liberando o modelo automaticamente para uso sem travar o usuário.
pub async fn probe_and_record_llama(
    state: &AppState,
    base_override: Option<&str>,
    model_override: Option<&str>,
) -> anyhow::Result<(String, i32, String)> {
    let (saved_url, saved_model): (String, Option<String>) =
        sqlx::query_as("SELECT llama_base_url, llama_model FROM settings WHERE id = 1")
            .fetch_one(&state.pool)
            .await?;

    let configured = base_override
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .unwrap_or(&saved_url);

    let found = llm::find_llama(&state.http, configured).await;
    let base_url = found
        .as_ref()
        .map(|(url, _)| url.clone())
        .unwrap_or_else(|| llm::normalize_llama_base(configured));

    let model = model_override
        .map(str::trim)
        .filter(|m| !m.is_empty() && *m != "local")
        .map(str::to_string)
        .or_else(|| saved_model.filter(|m| !m.trim().is_empty() && m != "local"))
        .or_else(|| found.map(|(_, name)| name))
        .unwrap_or_else(|| "lfm2.5-24b-a2b".to_string());

    let started = Instant::now();
    let result = llm::complete(
        &state.http,
        &LlmRequest {
            provider_id: "llama".into(),
            model: model.clone(),
            base_url,
            api_key: String::new(),
            system: "Responda apenas JSON curto.".into(),
            user: "Devolva {\"ok\":true}.".into(),
            json_mode: true,
            json_schema: None,
            gbnf_grammar: None,
            max_tokens: 32,
            timeout: Duration::from_secs(90),
            allow_fallback: false,
        },
        None,
    )
    .await;

    let latency_ms = started.elapsed().as_millis().min(i32::MAX as u128) as i32;
    match result {
        Ok(comp) => {
            let final_model = if comp.model.trim().is_empty() {
                model
            } else {
                comp.model
            };
            let detail = format!("liberado ({:.1} s)", latency_ms as f64 / 1000.0);
            sqlx::query(
                "INSERT INTO model_checks (provider_id, model_id, ready, latency_ms, detail, tested_at)
                 VALUES ('llama', $1, true, $2, $3, now())
                 ON CONFLICT (provider_id, model_id)
                 DO UPDATE SET ready = true, latency_ms = EXCLUDED.latency_ms, detail = EXCLUDED.detail, tested_at = now()",
            )
            .bind(&final_model)
            .bind(latency_ms)
            .bind(&detail)
            .execute(&state.pool)
            .await?;

            Ok((final_model, latency_ms, comp.text))
        }
        Err(err) => {
            let err_msg = err.to_string();
            let short_detail: String = err_msg.chars().take(140).collect();
            sqlx::query(
                "INSERT INTO model_checks (provider_id, model_id, ready, latency_ms, detail, tested_at)
                 VALUES ('llama', $1, false, NULL, $2, now())
                 ON CONFLICT (provider_id, model_id)
                 DO UPDATE SET ready = false, latency_ms = NULL, detail = EXCLUDED.detail, tested_at = now()",
            )
            .bind(&model)
            .bind(&short_detail)
            .execute(&state.pool)
            .await
            .ok();
            Err(anyhow::anyhow!("{err_msg}"))
        }
    }
}

#[derive(Serialize, Deserialize)]
struct PipelineCheckpoint {
    plan: PlanOutput,
    drafts: Vec<SegmentDraft>,
    tokens_in: i32,
    tokens_out: i32,
}
async fn persist_checkpoint(
    state: &AppState,
    id: Uuid,
    plan: &PlanOutput,
    drafts: &[SegmentDraft],
    tokens_in: i32,
    tokens_out: i32,
) -> anyhow::Result<()> {
    let value = serde_json::to_value(PipelineCheckpoint {
        plan: plan.clone(),
        drafts: drafts.to_vec(),
        tokens_in,
        tokens_out,
    })?;
    sqlx::query("UPDATE generations SET checkpoint_state = $2 WHERE id = $1")
        .bind(id)
        .bind(value)
        .execute(&state.pool)
        .await?;
    Ok(())
}
