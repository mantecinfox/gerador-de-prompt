use std::path::PathBuf;

use anyhow::Context;
use genpdf::elements;
use serde_json::{json, Value};

pub struct ExportDoc {
    pub titulo: String,
    pub contexto: String,
    pub resumo: String,
    pub ordem_uso: String,
    pub checkpoint: String,
    pub score: Option<f64>,
    pub segments: Vec<ExportSegment>,
}

pub struct ExportSegment {
    pub ordem: i32,
    pub nome: String,
    pub emoji: String,
    pub justificativa: String,
    pub prompt_md: String,
    pub score: Option<f64>,
}

pub fn markdown(doc: &ExportDoc) -> String {
    let mut out = String::new();
    out.push_str(&format!("# {}\n\n", doc.titulo));
    if let Some(score) = doc.score {
        out.push_str(&format!("Score geral: {score}/10\n\n"));
    }
    out.push_str("## Resumo da análise\n\n");
    out.push_str(doc.resumo.trim());
    out.push_str("\n\n## Contexto\n\n");
    out.push_str(doc.contexto.trim());
    out.push_str("\n\n## Ordem de uso\n\n");
    out.push_str(doc.ordem_uso.trim());
    out.push_str("\n\n## Segmentos\n");
    for segment in &doc.segments {
        out.push_str(&format!(
            "\n### {} {} {}\n\n",
            segment.ordem, segment.emoji, segment.nome
        ));
        if let Some(score) = segment.score {
            out.push_str(&format!("Score: {score}/10\n\n"));
        }
        if !segment.justificativa.trim().is_empty() {
            out.push_str(&format!("{}\n\n", segment.justificativa.trim()));
        }
        let vars = crate::rules::extract_variables(&segment.prompt_md);
        if !vars.is_empty() {
            out.push_str("**Variáveis personalizáveis deste prompt:** ");
            out.push_str(
                &vars
                    .iter()
                    .map(|v| format!("`[{v}]`"))
                    .collect::<Vec<_>>()
                    .join(", "),
            );
            out.push_str("\n\n");
        }
        out.push_str("````markdown\n");
        out.push_str(segment.prompt_md.trim());
        out.push_str("\n````\n");
    }
    if !doc.checkpoint.trim().is_empty() {
        out.push_str("\n## Checkpoint\n\n");
        out.push_str(doc.checkpoint.trim());
        out.push('\n');
    }
    out
}

pub fn json_doc(doc: &ExportDoc) -> Value {
    json!({
        "titulo": doc.titulo,
        "contexto": doc.contexto,
        "resumo_analise": doc.resumo,
        "ordem_uso": doc.ordem_uso,
        "checkpoint": doc.checkpoint,
        "score_qualidade": doc.score,
        "segmentos": doc.segments.iter().map(|segment| json!({
            "ordem": segment.ordem,
            "nome": segment.nome,
            "emoji": segment.emoji,
            "justificativa": segment.justificativa,
            "prompt_md": segment.prompt_md,
            "score": segment.score
        })).collect::<Vec<_>>()
    })
}

pub fn pdf(doc: &ExportDoc) -> anyhow::Result<Vec<u8>> {
    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("assets")
        .join("fonts");
    let fonts = genpdf::fonts::from_files(&dir, "DejaVuSans", None)
        .with_context(|| format!("fonte DejaVu em {}", dir.display()))?;
    let mut document = genpdf::Document::new(fonts);
    document.set_title(pdf_safe(&doc.titulo));
    let mut decorator = genpdf::SimplePageDecorator::new();
    decorator.set_margins(12);
    document.set_page_decorator(decorator);
    document.set_font_size(11);

    push_lines(&mut document, &format!("SGP-X — {}", pdf_safe(&doc.titulo)));
    if let Some(score) = doc.score {
        push_lines(&mut document, &format!("Score geral: {score}/10"));
    }
    push_lines(&mut document, "");
    push_lines(&mut document, "Resumo da análise");
    push_lines(&mut document, &pdf_safe(&doc.resumo));
    push_lines(&mut document, "");
    push_lines(&mut document, "Ordem de uso");
    push_lines(&mut document, &pdf_safe(&doc.ordem_uso));

    for segment in &doc.segments {
        push_lines(&mut document, "");
        let score = segment
            .score
            .map(|value| format!(" ({value}/10)"))
            .unwrap_or_default();
        push_lines(
            &mut document,
            &pdf_safe(&format!(
                "{}. {} {}{score}",
                segment.ordem, segment.emoji, segment.nome
            )),
        );
        if !segment.justificativa.trim().is_empty() {
            push_lines(&mut document, &pdf_safe(&segment.justificativa));
        }
        push_lines(&mut document, &pdf_safe(&segment.prompt_md));
    }

    let mut buffer = Vec::new();
    document
        .render(&mut buffer)
        .context("falha ao montar o PDF")?;
    Ok(buffer)
}

fn push_lines(document: &mut genpdf::Document, text: &str) {
    if text.is_empty() {
        document.push(elements::Break::new(1));
        return;
    }
    for line in text.lines() {
        if line.trim().is_empty() {
            document.push(elements::Break::new(0.6));
        } else {
            document.push(elements::Paragraph::new(line.to_string()));
        }
    }
}

fn pdf_safe(text: &str) -> String {
    text.chars()
        .map(|ch| match ch {
            '\n' | '\t' | '\r' => ch,
            ch if !ch.is_control() && (ch as u32) < 0x2500 => ch,
            _ => ' ',
        })
        .collect()
}

pub fn slug(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        if ch.is_ascii_alphanumeric() {
            out.push(ch.to_ascii_lowercase());
        } else if ch.is_whitespace() || ch == '-' {
            if !out.ends_with('-') {
                out.push('-');
            }
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "projeto".to_string()
    } else {
        trimmed.to_string()
    }
}

/// Monta um arquivo `.zip` completo contendo a estrutura `ai-enterprise-architect/`
/// pré-configurada com o mapa mestre `AGENT_INDEX.md`, estado vivo `memory/`, scripts,
/// skills modulares `00` a `05`, schemas GBNF/JSON e todos os prompts gerados para o projeto.
pub fn architect_kit_zip(doc: &ExportDoc) -> Vec<u8> {
    let root = "ai-enterprise-architect";
    let mut entries: Vec<(String, Vec<u8>)> = Vec::new();

    // 1. AGENT_INDEX.md customizado para o projeto (< 1.500 tokens)
    let mut index_md = String::new();
    index_md.push_str(&format!(
        "# AGENT_INDEX — Mapa Mestre: {}\n\n",
        doc.titulo.trim()
    ));
    index_md.push_str("> **Boot Llama.cpp (< 1.500 tokens)**: Carregue apenas este índice no boot. Leia `memory/CURRENT_SPRINT.json` e carregue sob demanda **no máximo 1 a 2 skills** e o prompt da etapa atual em `prompts/`.\n\n");
    index_md.push_str("## 1. Resumo Arquitetural & Premissas\n");
    index_md.push_str(doc.resumo.trim());
    index_md.push_str("\n\n## 2. Sequência de Execução dos Prompts deste Projeto (`prompts/`)\n");
    index_md.push_str(&format!("Ordem recomendada: {}\n\n", doc.ordem_uso.trim()));
    for seg in &doc.segments {
        let seg_file = format!("{:02}-{}.md", seg.ordem, slug(&seg.nome));
        index_md.push_str(&format!(
            "- `{}/prompts/{}` — **{} {}** ({})\n",
            root,
            seg_file,
            seg.emoji,
            seg.nome,
            seg.justificativa.trim()
        ));
    }
    index_md.push_str("\n---\n\n");
    index_md.push_str(include_str!("../ai-enterprise-architect/AGENT_INDEX.md"));

    entries.push((format!("{root}/AGENT_INDEX.md"), index_md.into_bytes()));
    entries.push((
        format!("{root}/.env.example"),
        include_bytes!("../ai-enterprise-architect/.env.example").to_vec(),
    ));

    // 2. Scripts operacionais
    entries.push((
        format!("{root}/scripts/boot_llama.sh"),
        include_bytes!("../ai-enterprise-architect/scripts/boot_llama.sh").to_vec(),
    ));
    entries.push((
        format!("{root}/scripts/boot_llama.ps1"),
        include_bytes!("../ai-enterprise-architect/scripts/boot_llama.ps1").to_vec(),
    ));
    entries.push((
        format!("{root}/scripts/validate_security.py"),
        include_bytes!("../ai-enterprise-architect/scripts/validate_security.py").to_vec(),
    ));
    entries.push((
        format!("{root}/scripts/context_compactor.py"),
        include_bytes!("../ai-enterprise-architect/scripts/context_compactor.py").to_vec(),
    ));

    // 3. Memória viva (ADRs, Sprint pré-populada com os segmentos do projeto e Schema SQL)
    entries.push((
        format!("{root}/memory/ARCHITECTURE_DECISIONS.md"),
        include_bytes!("../ai-enterprise-architect/memory/ARCHITECTURE_DECISIONS.md").to_vec(),
    ));
    let first_seg = doc.segments.first();
    let sprint_json = json!({
        "sprint_id": "SPRINT-001",
        "project_name": doc.titulo,
        "status": "ready",
        "execution_order": doc.ordem_uso,
        "active_task": {
            "id": "TASK-001",
            "title": first_seg.map(|s| s.nome.clone()).unwrap_or_else(|| doc.titulo.clone()),
            "prompt_file": first_seg.map(|s| format!("prompts/{:02}-{}.md", s.ordem, slug(&s.nome))),
            "assigned_skills": ["00-core-orchestrator", "01-software-architecture", "02-military-crypto-sec"],
            "acceptance_criteria": [
                "Executar todos os itens do checklist de qualidade do prompt ativo",
                "Zero violações críticas em python scripts/validate_security.py workspace/"
            ]
        },
        "backlog": doc.segments.iter().map(|s| json!({
            "id": format!("TASK-{:03}", s.ordem),
            "title": s.nome,
            "prompt_file": format!("prompts/{:02}-{}.md", s.ordem, slug(&s.nome)),
            "score_sgpx": s.score
        })).collect::<Vec<_>>(),
        "locked_files": [],
        "completed_tasks": [],
        "security_gate": { "last_run": null, "verdict": "PENDING", "critical_findings": 0 },
        "next_step": "Ler o prompt de TASK-001 em prompts/, carregar as skills indicadas e implementar em workspace/."
    });
    entries.push((
        format!("{root}/memory/CURRENT_SPRINT.json"),
        serde_json::to_vec_pretty(&sprint_json).unwrap_or_default(),
    ));
    entries.push((
        format!("{root}/memory/SCHEMA_SNAPSHOT.sql"),
        include_bytes!("../ai-enterprise-architect/memory/SCHEMA_SNAPSHOT.sql").to_vec(),
    ));

    // 4. Skills modulares 00 a 05
    entries.push((
        format!("{root}/skills/00-core-orchestrator/SKILL.md"),
        include_bytes!("../ai-enterprise-architect/skills/00-core-orchestrator/SKILL.md").to_vec(),
    ));
    entries.push((
        format!("{root}/skills/01-software-architecture/SKILL.md"),
        include_bytes!("../ai-enterprise-architect/skills/01-software-architecture/SKILL.md")
            .to_vec(),
    ));
    entries.push((
        format!("{root}/skills/02-military-crypto-sec/SKILL.md"),
        include_bytes!("../ai-enterprise-architect/skills/02-military-crypto-sec/SKILL.md")
            .to_vec(),
    ));
    entries.push((
        format!("{root}/skills/03-database-engineering/SKILL.md"),
        include_bytes!("../ai-enterprise-architect/skills/03-database-engineering/SKILL.md")
            .to_vec(),
    ));
    entries.push((
        format!("{root}/skills/04-saas-multi-tenant/SKILL.md"),
        include_bytes!("../ai-enterprise-architect/skills/04-saas-multi-tenant/SKILL.md").to_vec(),
    ));
    entries.push((
        format!("{root}/skills/05-apps-and-web-frontend/SKILL.md"),
        include_bytes!("../ai-enterprise-architect/skills/05-apps-and-web-frontend/SKILL.md")
            .to_vec(),
    ));

    // 5. Schemas JSON / GBNF para llama.cpp
    entries.push((
        format!("{root}/schemas/task_plan.schema.json"),
        include_bytes!("../ai-enterprise-architect/schemas/task_plan.schema.json").to_vec(),
    ));
    entries.push((
        format!("{root}/schemas/crypto_audit.gbnf"),
        include_bytes!("../ai-enterprise-architect/schemas/crypto_audit.gbnf").to_vec(),
    ));

    // 6. Prompts gerados pelo SGP-X prontos para uso modular + documento consolidado
    entries.push((
        format!("{root}/prompts/00-PACOTE-COMPLETO.md"),
        markdown(doc).into_bytes(),
    ));
    for seg in &doc.segments {
        let path = format!("{root}/prompts/{:02}-{}.md", seg.ordem, slug(&seg.nome));
        entries.push((path, seg.prompt_md.as_bytes().to_vec()));
    }

    // 7. Workspace
    entries.push((
        format!("{root}/workspace/README.md"),
        include_bytes!("../ai-enterprise-architect/workspace/README.md").to_vec(),
    ));

    build_store_zip(&entries)
}

fn crc32_ieee(data: &[u8]) -> u32 {
    let mut crc: u32 = 0xFFFF_FFFF;
    for &byte in data {
        crc ^= byte as u32;
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn build_store_zip(entries: &[(String, Vec<u8>)]) -> Vec<u8> {
    let mut buf: Vec<u8> = Vec::new();
    let mut central: Vec<u8> = Vec::new();
    let utf8_flag: u16 = 0x0800;

    for (name, content) in entries {
        let name_bytes = name.as_bytes();
        let crc = crc32_ieee(content);
        let size = content.len() as u32;
        let offset = buf.len() as u32;

        // Local File Header (0x04034b50)
        buf.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        buf.extend_from_slice(&20u16.to_le_bytes()); // version needed (2.0)
        buf.extend_from_slice(&utf8_flag.to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Store
        buf.extend_from_slice(&0u16.to_le_bytes()); // mod time
        buf.extend_from_slice(&0x5990u16.to_le_bytes()); // mod date
        buf.extend_from_slice(&crc.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&size.to_le_bytes());
        buf.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        buf.extend_from_slice(&0u16.to_le_bytes()); // extra len
        buf.extend_from_slice(name_bytes);
        buf.extend_from_slice(content);

        // Central Directory File Header (0x02014b50)
        central.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        central.extend_from_slice(&20u16.to_le_bytes()); // version made by
        central.extend_from_slice(&20u16.to_le_bytes()); // version needed
        central.extend_from_slice(&utf8_flag.to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // method 0 = Store
        central.extend_from_slice(&0u16.to_le_bytes());
        central.extend_from_slice(&0x5990u16.to_le_bytes());
        central.extend_from_slice(&crc.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&size.to_le_bytes());
        central.extend_from_slice(&(name_bytes.len() as u16).to_le_bytes());
        central.extend_from_slice(&0u16.to_le_bytes()); // extra
        central.extend_from_slice(&0u16.to_le_bytes()); // comment
        central.extend_from_slice(&0u16.to_le_bytes()); // disk start
        central.extend_from_slice(&0u16.to_le_bytes()); // internal attrs
        central.extend_from_slice(&0u32.to_le_bytes()); // external attrs
        central.extend_from_slice(&offset.to_le_bytes());
        central.extend_from_slice(name_bytes);
    }

    let cd_offset = buf.len() as u32;
    let cd_size = central.len() as u32;
    let count = entries.len() as u16;
    buf.extend_from_slice(&central);

    // End of Central Directory Record (0x06054b50)
    buf.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&count.to_le_bytes());
    buf.extend_from_slice(&count.to_le_bytes());
    buf.extend_from_slice(&cd_size.to_le_bytes());
    buf.extend_from_slice(&cd_offset.to_le_bytes());
    buf.extend_from_slice(&0u16.to_le_bytes());

    buf
}

#[cfg(test)]
mod tests {
    use super::{architect_kit_zip, pdf, slug, ExportDoc, ExportSegment};

    #[test]
    fn slug_remove_acentos_e_espacos() {
        assert_eq!(slug("Curso de IA"), "curso-de-ia");
    }

    #[test]
    fn kit_zip_contem_assinatura_pk_e_estrutura_architect() {
        let doc = ExportDoc {
            titulo: "SaaS Financeiro Multi-Tenant".into(),
            contexto: "Plataforma B2B com RLS e criptografia.".into(),
            resumo: "Isolamento por tenant e AEAD.".into(),
            ordem_uso: "1. Arquitetura".into(),
            checkpoint: "Validar RLS.".into(),
            score: Some(9.1),
            segments: vec![ExportSegment {
                ordem: 1,
                nome: "Segurança e RLS".into(),
                emoji: "🛡️".into(),
                justificativa: "Define políticas Zero-Trust.".into(),
                prompt_md: "# PAPEL\nArquiteto.\n".into(),
                score: Some(9.1),
            }],
        };
        let zip_bytes = architect_kit_zip(&doc);
        assert!(zip_bytes.starts_with(b"PK\x03\x04"));
        let as_lossy = String::from_utf8_lossy(&zip_bytes);
        assert!(as_lossy.contains("ai-enterprise-architect/AGENT_INDEX.md"));
        assert!(as_lossy.contains("ai-enterprise-architect/schemas/crypto_audit.gbnf"));
        assert!(as_lossy.contains("ai-enterprise-architect/prompts/01-segurana-e-rls.md"));
    }

    #[test]
    fn pdf_com_acentos_abre_com_cabecalho() {
        let doc = ExportDoc {
            titulo: "Curso de promoção".into(),
            contexto: "Público iniciante.".into(),
            resumo: "Premissa: tom direto.".into(),
            ordem_uso: "1. Estratégia".into(),
            checkpoint: "Quer refinar?".into(),
            score: Some(8.4),
            segments: vec![ExportSegment {
                ordem: 1,
                nome: "Conteúdo".into(),
                emoji: "•".into(),
                justificativa: "Define o texto.".into(),
                prompt_md: "# PAPEL\nEspecialista.\n".into(),
                score: Some(8.4),
            }],
        };
        let bytes = pdf(&doc).unwrap();
        assert!(bytes.starts_with(b"%PDF"));
    }
}
