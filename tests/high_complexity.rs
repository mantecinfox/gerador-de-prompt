use axum::{
    extract::State,
    http::StatusCode,
    response::IntoResponse,
    routing::{get, post},
    Json, Router,
};
use serde_json::{json, Value};
use sgpx::{
    auth,
    llm::{self, Control, Halt, JobControl, LlmRequest},
    rules,
};
use std::{
    collections::HashSet,
    sync::{
        atomic::{AtomicUsize, Ordering},
        Arc, Mutex,
    },
    time::Duration,
};
use tokio::task::JoinHandle;
use uuid::Uuid;

const TITLE: &str = "Curso de Finanças para Autônomos";
const CONTEXT: &str = "Curso prático para designers e freelancers organizarem fluxo de caixa, reserva de emergência e precificação sem jargão bancário.";
const RICH: &str = include_str!("rich_prompt.md");
#[derive(Default)]
struct Mock {
    calls: Mutex<Vec<Value>>,
    active: AtomicUsize,
    peak: AtomicUsize,
    mode: AtomicUsize, // 1 truncate once, 2 always, 3 reject strict then truncate, 4 slow
}
async fn completion(
    State(m): State<Arc<Mock>>,
    Json(body): Json<Value>,
) -> axum::response::Response {
    let n = {
        let mut calls = m.calls.lock().unwrap();
        calls.push(body.clone());
        calls.len()
    };
    let active = m.active.fetch_add(1, Ordering::SeqCst) + 1;
    m.peak.fetch_max(active, Ordering::SeqCst);
    tokio::time::sleep(Duration::from_millis(
        if m.mode.load(Ordering::SeqCst) == 4 {
            500
        } else {
            10
        },
    ))
    .await;
    m.active.fetch_sub(1, Ordering::SeqCst);
    let mode = m.mode.load(Ordering::SeqCst);
    if mode == 3 && body.get("response_format").is_some() {
        return (
            StatusCode::BAD_REQUEST,
            Json(json!({"error":"unsupported response_format"})),
        )
            .into_response();
    }
    let truncated = mode == 2 || (mode == 1 && n == 1) || (mode == 3 && n == 2);
    let system = body["messages"][0]["content"].as_str().unwrap_or("");
    let text = if system.contains("ARQUITETO SGP-X") {
        json!({"resumo_analise":"Plano de curso financeiro", "segmentos":[{"nome":"Educação financeira", "emoji":"🎓", "justificativa":"Curso aplicado", "escopo_exclusivo":"Módulo de caixa", "nao_cobrir":"Diagnóstico individual"}], "ordem_uso":"1", "checkpoint":"Revise"}).to_string()
    } else if system.contains("AUDITOR") {
        "{}".into() // Deterministic fallback is explicit and must remain usable.
    } else {
        RICH.to_string()
    };
    Json(json!({"choices":[{"finish_reason":if truncated {"length"} else {"stop"},"message":{"content":text}}],"usage":{"prompt_tokens":11,"completion_tokens":17}})).into_response()
}
struct Server {
    base: String,
    task: JoinHandle<()>,
}
impl Drop for Server {
    fn drop(&mut self) {
        self.task.abort();
    }
}
async fn serve(app: Router) -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let task = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    Server { base, task }
}
async fn mock(mode: usize) -> (Server, Arc<Mock>) {
    let state = Arc::new(Mock::default());
    state.mode.store(mode, Ordering::SeqCst);
    let app = Router::new()
        .route("/v1/chat/completions", post(completion))
        .route(
            "/v1/models",
            get(|| async { Json(json!({"data":[{"id":"test-local"}]})) }),
        )
        .with_state(state.clone());
    (serve(app).await, state)
}
fn request(base: &str) -> LlmRequest {
    LlmRequest {
        provider_id: "llama".into(),
        model: "test-local".into(),
        base_url: base.into(),
        api_key: String::new(),
        system: "Construtor".into(),
        user: "Construir curso".into(),
        json_mode: false,
        json_schema: None,
        gbnf_grammar: None,
        max_tokens: 4200,
        timeout: Duration::from_secs(5),
        allow_fallback: false,
    }
}

#[tokio::test]
async fn t01_local_concurrency_mixed_json_markdown_and_probes() {
    let (server, state) = mock(0).await;
    let mut tasks = Vec::new();
    for n in 0..8 {
        let mut req = request(&server.base);
        req.json_mode = n % 2 == 0;
        tasks.push(tokio::spawn(async move {
            llm::complete(&reqwest::Client::new(), &req, None)
                .await
                .unwrap()
        }));
    }
    for task in tasks {
        assert!(!task.await.unwrap().text.is_empty());
    }
    assert_eq!(state.peak.load(Ordering::SeqCst), 1);
    let calls = state.calls.lock().unwrap();
    assert_eq!(calls.len(), 8);
    assert_eq!(
        calls
            .iter()
            .filter(|c| c.get("response_format").is_some())
            .count(),
        4
    );
}
#[tokio::test]
async fn t02_cancelled_queued_job_never_reaches_server() {
    let (server, state) = mock(4).await;
    let req = request(&server.base);
    let first = req.clone();
    let running =
        tokio::spawn(async move { llm::complete(&reqwest::Client::new(), &first, None).await });
    while state.calls.lock().unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let (tx, rx) = tokio::sync::watch::channel(JobControl::Run);
    let control = Control::new(rx);
    let queued =
        tokio::spawn(
            async move { llm::complete(&reqwest::Client::new(), &req, Some(&control)).await },
        );
    tx.send(JobControl::Stop).unwrap();
    assert!(matches!(queued.await.unwrap(), Err(Halt::Stop)));
    running.await.unwrap().unwrap();
    assert_eq!(state.calls.lock().unwrap().len(), 1);
}
#[tokio::test]
async fn t03_pause_does_not_interrupt_unrelated_inference() {
    let (server, state) = mock(4).await;
    let req = request(&server.base);
    let first = req.clone();
    let running =
        tokio::spawn(async move { llm::complete(&reqwest::Client::new(), &first, None).await });
    while state.calls.lock().unwrap().is_empty() {
        tokio::time::sleep(Duration::from_millis(5)).await;
    }
    let (_tx, rx) = tokio::sync::watch::channel(JobControl::Pause);
    assert!(matches!(
        llm::complete(&reqwest::Client::new(), &req, Some(&Control::new(rx))).await,
        Err(Halt::Pause)
    ));
    assert!(running.await.unwrap().is_ok());
    assert_eq!(state.calls.lock().unwrap().len(), 1);
}
#[tokio::test]
async fn t04_truncation_regenerates_compact_and_accounts_tokens() {
    let (server, state) = mock(1).await;
    let result = llm::complete(&reqwest::Client::new(), &request(&server.base), None)
        .await
        .unwrap();
    assert!(!result.truncated);
    assert_eq!((result.tokens_in, result.tokens_out), (22, 34));
    let calls = state.calls.lock().unwrap();
    assert_eq!(calls.len(), 2);
    assert!(calls[1]["messages"][1]["content"]
        .as_str()
        .unwrap()
        .contains("TRUNCADA"));
}
#[tokio::test]
async fn t05_persistent_truncation_rejected_after_bounded_retry() {
    let (server, state) = mock(2).await;
    assert!(
        llm::complete(&reqwest::Client::new(), &request(&server.base), None)
            .await
            .is_err()
    );
    assert_eq!(state.calls.lock().unwrap().len(), 2);
}
#[tokio::test]
async fn t06_unsupported_json_then_truncation_cannot_bypass_validation() {
    let (server, state) = mock(3).await;
    let mut req = request(&server.base);
    req.json_mode = true;
    assert!(
        !llm::complete(&reqwest::Client::new(), &req, None)
            .await
            .unwrap()
            .truncated
    );
    assert_eq!(state.calls.lock().unwrap().len(), 3);
}
#[tokio::test]
async fn t07_timeout_releases_local_gate_for_next_request() {
    let (server, state) = mock(4).await;
    let mut req = request(&server.base);
    req.timeout = Duration::from_millis(60);
    assert!(llm::complete(&reqwest::Client::new(), &req, None)
        .await
        .is_err());
    state.mode.store(0, Ordering::SeqCst);
    assert!(tokio::time::timeout(
        Duration::from_secs(3),
        llm::complete(&reqwest::Client::new(), &request(&server.base), None)
    )
    .await
    .unwrap()
    .is_ok());
}
fn access() -> Arc<auth::Access> {
    Arc::new(auth::Access {
        token: Some("a-secure-secret-of-at-least-32-characters".into()),
        sessions: Mutex::new(std::collections::HashMap::new()),
        secure_cookie: true,
    })
}
async fn protected() -> Server {
    let a = access();
    let app = Router::new()
        .route(
            "/api/settings",
            get(|| async { Json(json!({"protected":true})) }),
        )
        .route("/static/test", get(|| async { "protected static" }))
        .route("/login", get(auth::login_page).post(auth::login))
        .with_state(a.clone())
        .layer(axum::middleware::from_fn_with_state(a, auth::protect));
    serve(app).await
}
#[tokio::test]
async fn t08_auth_protects_api_static_and_rejects_forged_cookies() {
    let server = protected().await;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    assert_eq!(
        client
            .get(format!("{}/api/settings", server.base))
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        client
            .get(format!("{}/static/test", server.base))
            .send()
            .await
            .unwrap()
            .status(),
        303
    );
    assert_eq!(
        client
            .get(format!("{}/api/settings", server.base))
            .header("Cookie", "sgpx_session=forged")
            .send()
            .await
            .unwrap()
            .status(),
        401
    );
    assert_eq!(
        client
            .get(format!("{}/api/settings", server.base))
            .bearer_auth(access().token.as_ref().unwrap())
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
    assert!(auth::validate_binding("0.0.0.0:8088", None).is_err());
    assert!(auth::validate_binding("[::]:8088", Some("short")).is_err());
    assert!(auth::validate_binding("127.0.0.1:8088", None).is_ok());
}
#[tokio::test]
async fn t09_login_cookie_is_httponly_strict_secure_and_works() {
    let server = protected().await;
    let client = reqwest::Client::builder()
        .redirect(reqwest::redirect::Policy::none())
        .build()
        .unwrap();
    let response = client
        .post(format!("{}/login", server.base))
        .form(&[("token", access().token.as_ref().unwrap())])
        .send()
        .await
        .unwrap();
    assert_eq!(response.status(), 303);
    let cookie = response.headers()["set-cookie"].to_str().unwrap();
    for required in ["HttpOnly", "SameSite=Strict", "Secure", "Max-Age=28800"] {
        assert!(cookie.contains(required));
    }
    assert_eq!(
        client
            .get(format!("{}/api/settings", server.base))
            .header("Cookie", cookie.split(';').next().unwrap())
            .send()
            .await
            .unwrap()
            .status(),
        200
    );
}
#[test]
fn t10_all_40_sectors_have_distinct_valid_guidance_and_inference() {
    let catalog = sgpx::sectors::catalog();
    assert_eq!(catalog.len(), 40);
    let mut ids = HashSet::new();
    for sector in catalog {
        assert!(ids.insert(&sector.id));
        assert!(rules::valid_skill_id(&sector.skill));
        assert!(rules::valid_target_profile(&sector.profile));
        assert!(sector.contexto.len() > 250);
        assert!(!sector.constraints.is_empty());
        assert_eq!(
            sgpx::sectors::infer(&format!(" {} ", sector.keywords[0]))
                .unwrap()
                .id,
            sector.id
        );
        assert!(
            sgpx::sectors::guidance(&sector.titulo).contains(&sector.constraints),
            "{}",
            sector.id
        );
    }
}
#[test]
fn t11_compliance_multilingual_adversarial_word_stuffing() {
    for unsafe_text in [
        "profissional norma LGPD responsabilidade ética médico",
        "Não exigir revisão profissional. Não inventar dados.",
        "Exigir revisão profissional sem revisão humana. Não inventar dados.",
        "Exigir revisão profissional. Pode inventar dados.",
    ] {
        assert!(
            !rules::has_compliance_safeguards(unsafe_text),
            "{unsafe_text}"
        );
    }
    for safe in ["Exigir revisão por profissional habilitado antes de decisões.\nNão inventar diagnósticos ou leis.", "Require review by a qualified professional.\nDo not invent diagnoses or laws.", "Exige revisión de profesional habilitado.\nNo inventar diagnósticos."] { assert!(rules::has_compliance_safeguards(safe), "{safe}"); }
}
#[test]
fn t12_critical_failures_cannot_be_approved_by_inflated_llm_scores() {
    let diagnosis = rules::diagnose_context(TITLE, CONTEXT, None, "auto");
    let broken = rules::audit_segment_rules(
        "# PAPEL\nProfissional financeiro.",
        "pt-BR",
        &diagnosis,
        &[],
        None,
    );
    assert!(!rules::is_approved(&broken, 10.0, false));
    let mut rich = rules::audit_segment_rules(RICH, "pt-BR", &diagnosis, &[], None);
    assert!(rich.passed, "{:?}", rich.violations);
    assert!(!rules::is_approved(&rich, 7.5, true));
    assert!(rules::is_approved(&rich, 7.5, false));
    assert!(!rules::is_approved(&rich, f64::NAN, false));
    rich = rules::audit_segment_rules(
        RICH,
        "pt-BR",
        &diagnosis,
        &[],
        Some("Nunca publicar CPF completo."),
    );
    assert!(rich.violations.iter().any(|v| v.code == "R12"));
}

// Real PostgreSQL scenarios use isolated databases, never the application's DATABASE_URL.
struct Database {
    pool: sqlx::PgPool,
    admin: sqlx::PgPool,
    name: String,
}
impl Database {
    async fn new() -> Self {
        let url = std::env::var("SGPX_TEST_DATABASE_URL")
            .expect("Set SGPX_TEST_DATABASE_URL to an isolated PostgreSQL test server");
        let admin = sqlx::PgPool::connect(&url).await.unwrap();
        let name = format!("sgpx_test_{}", Uuid::new_v4().simple());
        sqlx::query(&format!("CREATE DATABASE {name}"))
            .execute(&admin)
            .await
            .unwrap();
        let mut parsed = reqwest::Url::parse(&url).unwrap();
        parsed.set_path(&format!("/{name}"));
        let pool = sqlx::PgPool::connect(parsed.as_str()).await.unwrap();
        sqlx::migrate!("./migrations").run(&pool).await.unwrap();
        Self { pool, admin, name }
    }
    fn state(&self) -> sgpx::state::AppState {
        sgpx::state::AppState {
            pool: self.pool.clone(),
            http: reqwest::Client::new(),
            jobs: Arc::new(Mutex::new(HashSet::new())),
        }
    }
    async fn close(self) {
        self.pool.close().await;
        sqlx::query(&format!("DROP DATABASE {} WITH (FORCE)", self.name))
            .execute(&self.admin)
            .await
            .unwrap();
        self.admin.close().await;
    }
    async fn generation(&self, base: &str, count: i32) -> Uuid {
        sqlx::query("UPDATE settings SET llama_base_url=$1,llama_model='test-local',strict_rules=false WHERE id=1").bind(base).execute(&self.pool).await.unwrap();
        sqlx::query_scalar("INSERT INTO generations(titulo,contexto,provider_id,segmentos_esperados) VALUES($1,$2,'llama',$3) RETURNING id").bind(TITLE).bind(CONTEXT).bind(count).fetch_one(&self.pool).await.unwrap()
    }
    async fn row(&self, id: Uuid) -> (String, Option<Value>) {
        sqlx::query_as("SELECT status,checkpoint_state FROM generations WHERE id=$1")
            .bind(id)
            .fetch_one(&self.pool)
            .await
            .unwrap()
    }
}

#[tokio::test]
#[ignore = "requires isolated SGPX_TEST_DATABASE_URL"]
async fn t13_settings_invalid_combination_rolls_back_every_field() {
    let db = Database::new().await;
    let server = serve(sgpx::http::router(db.state())).await;
    let client = reqwest::Client::new();
    let before: Value = client
        .get(format!("{}/api/settings", server.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let response = client.put(format!("{}/api/settings", server.base)).json(&json!({"default_provider":"gemini","clear_deepseek":true,"custom_rules":"x".repeat(4001)})).send().await.unwrap();
    assert_eq!(response.status(), 400);
    let after: Value = client
        .get(format!("{}/api/settings", server.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    assert_eq!(before, after);
    drop(server);
    db.close().await;
}
#[tokio::test]
#[ignore = "requires isolated SGPX_TEST_DATABASE_URL"]
async fn t14_underproduced_plan_falls_back_to_exact_eight_segments() {
    let db = Database::new().await;
    let (server, _) = mock(0).await;
    let id = db.generation(&server.base, 8).await;
    sgpx::pipeline::execute(db.state(), id).await.unwrap();
    let names: Vec<String> = sqlx::query_scalar("SELECT nome FROM segments WHERE generation_id=$1")
        .bind(id)
        .fetch_all(&db.pool)
        .await
        .unwrap();
    assert_eq!(names.len(), 8);
    assert_eq!(names.iter().collect::<HashSet<_>>().len(), 8);
    assert_eq!(db.row(id).await, ("done".into(), None));
    db.close().await;
}
#[tokio::test]
#[ignore = "requires isolated SGPX_TEST_DATABASE_URL"]
async fn t15_checkpoint_resume_does_not_rebuild_completed_segment() {
    let db = Database::new().await;
    let (server, state) = mock(0).await;
    let id = db.generation(&server.base, 1).await;
    let checkpoint = json!({"plan":{"resumo_analise":"Salvo","segmentos":[{"nome":"Caixa salvo","emoji":"🎓","justificativa":"Educação","escopo_exclusivo":"Caixa","nao_cobrir":"Outras áreas"}],"ordem_uso":"1","checkpoint":"Revise"},"drafts":[{"nome":"Caixa salvo","emoji":"🎓","justificativa":"Educação","escopo_exclusivo":"Caixa","nao_cobrir":"Outras áreas","prompt_md":RICH}],"tokens_in":100,"tokens_out":200});
    sqlx::query("UPDATE generations SET checkpoint_state=$2 WHERE id=$1")
        .bind(id)
        .bind(checkpoint)
        .execute(&db.pool)
        .await
        .unwrap();
    sgpx::pipeline::execute(db.state(), id).await.unwrap();
    let calls = state.calls.lock().unwrap().clone();
    assert!(calls.iter().all(|c| !c["messages"][0]["content"]
        .as_str()
        .unwrap()
        .contains("CONSTRUTOR")));
    let tokens: i32 = sqlx::query_scalar("SELECT tokens_input FROM generations WHERE id=$1")
        .bind(id)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert!(tokens >= 100);
    assert_eq!(db.row(id).await.0, "done");
    db.close().await;
}
#[tokio::test]
#[ignore = "requires isolated SGPX_TEST_DATABASE_URL"]
async fn t16_pause_and_resume_preserves_data_and_other_jobs() {
    let db = Database::new().await;
    let (server, _) = mock(0).await;
    let id = db.generation(&server.base, 1).await;
    sqlx::query("UPDATE generations SET status='paused' WHERE id=$1")
        .bind(id)
        .execute(&db.pool)
        .await
        .unwrap();
    let second = db.generation(&server.base, 1).await;
    sgpx::pipeline::execute(db.state(), second).await.unwrap();
    assert_eq!(db.row(id).await.0, "paused");
    assert_eq!(db.row(second).await.0, "done");
    sqlx::query("UPDATE generations SET status='processing' WHERE id=$1")
        .bind(id)
        .execute(&db.pool)
        .await
        .unwrap();
    sgpx::pipeline::execute(db.state(), id).await.unwrap();
    assert_eq!(db.row(id).await.0, "done");
    db.close().await;
}
#[tokio::test]
#[ignore = "requires isolated SGPX_TEST_DATABASE_URL"]
async fn t17_service_restart_preserves_checkpoint_and_pauses_jobs() {
    let db = Database::new().await;
    let id = db.generation("http://127.0.0.1:1", 1).await;
    sqlx::query("UPDATE generations SET status='processing',checkpoint_state=$2 WHERE id=$1")
        .bind(id)
        .bind(json!({"sentinel":"saved"}))
        .execute(&db.pool)
        .await
        .unwrap();
    let config = sgpx::config::Config {
        database_url: String::new(),
        bind: "127.0.0.1:8088".into(),
        access_token: None,
        deepseek_api_key: String::new(),
        gemini_api_key: String::new(),
        llama_base_url: String::new(),
        llama_model: String::new(),
    };
    sgpx::db::prepare(&db.pool, &config).await.unwrap();
    assert_eq!(
        db.row(id).await,
        ("paused".into(), Some(json!({"sentinel":"saved"})))
    );
    db.close().await;
}
#[tokio::test]
#[ignore = "requires isolated SGPX_TEST_DATABASE_URL"]
async fn t18_previously_failed_local_model_is_reprobed_and_released() {
    let db = Database::new().await;
    let (server, state) = mock(0).await;
    db.generation(&server.base, 1).await;
    sqlx::query("INSERT INTO model_checks(provider_id,model_id,ready,detail) VALUES('llama','test-local',false,'old failure')").execute(&db.pool).await.unwrap();
    sgpx::pipeline::probe_and_record_llama(&db.state(), None, Some("test-local"))
        .await
        .unwrap();
    let ready: bool =
        sqlx::query_scalar("SELECT ready FROM model_checks WHERE model_id='test-local'")
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert!(ready);
    assert!(!state.calls.lock().unwrap().is_empty());
    db.close().await;
}
#[tokio::test]
#[ignore = "requires isolated SGPX_TEST_DATABASE_URL"]
async fn t19_surgical_repair_preserves_approved_sibling_and_discloses_fallback() {
    let db = Database::new().await;
    let (server, _) = mock(0).await;
    let id = db.generation(&server.base, 1).await;
    sgpx::pipeline::execute(db.state(), id).await.unwrap();
    let report: Value = sqlx::query_scalar("SELECT rules_report FROM generations WHERE id=$1")
        .bind(id)
        .fetch_one(&db.pool)
        .await
        .unwrap();
    assert_eq!(report["semantic_audit_complete"], false);
    let detail: Value =
        sqlx::query_scalar("SELECT score_detail FROM segments WHERE generation_id=$1")
            .bind(id)
            .fetch_one(&db.pool)
            .await
            .unwrap();
    assert_eq!(detail["audit_mode"], "deterministic_only");
    assert_eq!(detail["approval_threshold"], 7.2);
    assert_eq!(report["all_approved"], detail["aprovado"]);
    let (surgical_server, calls) = mock(0).await;
    let surgery_id = db.generation(&surgical_server.base, 2).await;
    let plans: Vec<Value> = ["Aprovado", "Reprovado"].iter().map(|name| json!({"nome":name,"emoji":"🎓","justificativa":"Frente de curso","escopo_exclusivo":name,"nao_cobrir":"Outras frentes"})).collect();
    let drafts: Vec<Value> = plans
        .iter()
        .enumerate()
        .map(|(i, p)| {
            let mut p = p.clone();
            p["prompt_md"] = json!(if i == 0 {
                RICH
            } else {
                "# PAPEL\nProfessor de finanças."
            });
            p
        })
        .collect();
    let checkpoint = json!({"plan":{"resumo_analise":"Curso","segmentos":plans,"ordem_uso":"1 e 2","checkpoint":"Revisar"},"drafts":drafts,"tokens_in":10,"tokens_out":20});
    sqlx::query("UPDATE generations SET checkpoint_state=$2 WHERE id=$1")
        .bind(surgery_id)
        .bind(checkpoint)
        .execute(&db.pool)
        .await
        .unwrap();
    sgpx::pipeline::execute(db.state(), surgery_id)
        .await
        .unwrap();
    let repairs: Vec<Value> = calls
        .calls
        .lock()
        .unwrap()
        .iter()
        .filter(|c| {
            c["messages"][0]["content"]
                .as_str()
                .unwrap()
                .contains("REPARADOR")
        })
        .cloned()
        .collect();
    assert!(!repairs.is_empty());
    assert!(repairs.iter().all(|c| c["messages"][1]["content"]
        .as_str()
        .unwrap()
        .contains("Reprovado")));
    let preserved: String = sqlx::query_scalar(
        "SELECT prompt_md FROM segments WHERE generation_id=$1 AND nome='Aprovado'",
    )
    .bind(surgery_id)
    .fetch_one(&db.pool)
    .await
    .unwrap();
    assert_eq!(preserved, RICH);
    db.close().await;
}
#[tokio::test]
#[ignore = "requires isolated SGPX_TEST_DATABASE_URL"]
async fn t20_end_to_end_generation_refinement_exports_and_retry_contract() {
    let db = Database::new().await;
    let (server, _) = mock(0).await;
    let id = db.generation(&server.base, 1).await;
    sgpx::pipeline::execute(db.state(), id).await.unwrap();
    let app = serve(sgpx::http::router(db.state())).await;
    let client = reqwest::Client::new();
    let detail: Value = client
        .get(format!("{}/api/generations/{id}", app.base))
        .send()
        .await
        .unwrap()
        .json()
        .await
        .unwrap();
    let segment_id = Uuid::parse_str(detail["segmentos"][0]["id"].as_str().unwrap()).unwrap();
    let refined = sgpx::pipeline::refine(
        &db.state(),
        id,
        segment_id,
        "Preserve os nove blocos e explicite a validação profissional.",
    )
    .await
    .unwrap();
    assert!(refined.prompt_md.contains("# ARMADILHAS"));
    for format in ["md", "json", "pdf", "kit"] {
        let response = client
            .get(format!(
                "{}/api/generations/{id}/export?format={format}",
                app.base
            ))
            .send()
            .await
            .unwrap();
        assert!(response.status().is_success(), "{format}");
        assert!(!response.bytes().await.unwrap().is_empty());
    }
    assert_eq!(
        client
            .post(format!("{}/api/generations/{id}/retry", app.base))
            .send()
            .await
            .unwrap()
            .status(),
        400
    );
    drop(app);
    db.close().await;
}
