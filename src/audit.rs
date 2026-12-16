#[derive(Debug, Clone, serde::Deserialize, serde::Serialize)]
pub struct Scores {
    pub especificidade: f64,
    pub completude: f64,
    pub acionabilidade: f64,
    pub redundancia: f64,
    pub independencia: f64,
    pub verificabilidade: f64,
}

const BLOCKS: &[(&str, &[&str])] = &[
    ("PAPEL", &["papel"]),
    ("CONTEXTO", &["contexto"]),
    ("TAREFA", &["tarefa"]),
    ("REQUISITOS", &["requisitos"]),
    ("PASSO A PASSO", &["passo a passo", "passo-a-passo"]),
    ("FORMATO DE SAÍDA", &["formato de saida"]),
    ("EXEMPLO", &["exemplo"]),
    (
        "CRITÉRIOS DE QUALIDADE",
        &["criterios de qualidade", "criterio de qualidade"],
    ),
    ("ARMADILHAS", &["armadilhas"]),
];

pub fn missing_blocks(prompt: &str) -> Vec<&'static str> {
    missing_blocks_for_lang(prompt, "pt-BR")
}

pub fn missing_blocks_for_lang(prompt: &str, idioma: &str) -> Vec<&'static str> {
    let catalog = crate::rules::canonical_blocks(idioma);
    let lines: Vec<String> = prompt.lines().map(fold).collect();
    let mut missing = Vec::new();
    for (name, aliases) in catalog {
        let found = lines
            .iter()
            .any(|line| aliases.iter().any(|alias| heading_contains(line, alias)));
        if !found {
            missing.push(*name);
        }
    }
    if !missing.is_empty() && idioma == "pt-BR" {
        // Fallback legado com BLOCKS
        let mut legacy = Vec::new();
        for (name, aliases) in BLOCKS {
            let found = lines
                .iter()
                .any(|line| aliases.iter().any(|alias| heading_contains(line, alias)));
            if !found {
                legacy.push(*name);
            }
        }
        if legacy.len() < missing.len() {
            return legacy;
        }
    }
    missing
}

fn heading_contains(line: &str, alias: &str) -> bool {
    if !line.contains(alias) {
        return false;
    }
    let trimmed = line.trim();
    if trimmed.starts_with('#') || trimmed.starts_with("**") {
        return true;
    }
    let stripped = trimmed.trim_start_matches(|c: char| {
        c.is_ascii_digit() || matches!(c, '.' | ')' | '-' | '*' | ' ' | ':')
    });
    stripped.starts_with(alias)
}

pub fn fold(text: &str) -> String {
    let mut out = String::new();
    for ch in text.chars() {
        let lower = ch.to_lowercase().to_string();
        for c in lower.chars() {
            out.push(match c {
                'á' | 'à' | 'ã' | 'â' | 'ä' => 'a',
                'é' | 'ê' | 'ë' => 'e',
                'í' | 'ï' => 'i',
                'ó' | 'ô' | 'õ' | 'ö' => 'o',
                'ú' | 'ü' => 'u',
                'ç' => 'c',
                other => other,
            });
        }
    }
    out
}

pub fn weighted_average(scores: &Scores) -> f64 {
    let sum = scores.especificidade * 2.0
        + scores.completude * 2.0
        + scores.acionabilidade * 1.5
        + scores.redundancia * 1.0
        + scores.independencia * 1.5
        + scores.verificabilidade * 1.0;
    round1(sum / 9.0)
}

pub fn round1(value: f64) -> f64 {
    (value * 10.0).round() / 10.0
}

pub fn clamp_score(value: f64) -> f64 {
    round1(value.clamp(0.0, 10.0))
}

pub fn structural_scores(missing: &[String]) -> Scores {
    if missing.is_empty() {
        Scores {
            especificidade: 7.0,
            completude: 10.0,
            acionabilidade: 7.0,
            redundancia: 7.0,
            independencia: 7.0,
            verificabilidade: 7.0,
        }
    } else {
        Scores {
            especificidade: 5.0,
            completude: 3.0,
            acionabilidade: 4.0,
            redundancia: 6.0,
            independencia: 5.0,
            verificabilidade: 4.0,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{missing_blocks, weighted_average, Scores};

    fn prompt_completo() -> String {
        [
            "# PAPEL",
            "Especialista sênior.",
            "# CONTEXTO",
            "Projeto X para iniciantes.",
            "# TAREFA",
            "Escreva a página.",
            "# REQUISITOS",
            "Tom direto. Não invente preço.",
            "# PASSO A PASSO",
            "1. Leia o contexto.",
            "# FORMATO DE SAÍDA",
            "Markdown com títulos.",
            "# EXEMPLO",
            "Título: exemplo.",
            "# CRITÉRIOS DE QUALIDADE",
            "- [ ] Tem título",
            "# ARMADILHAS",
            "Não genericizar.",
        ]
        .join("\n")
    }

    #[test]
    fn reconhece_os_nove_blocos() {
        assert!(missing_blocks(&prompt_completo()).is_empty());
    }

    #[test]
    fn aponta_bloco_ausente() {
        let mut text = prompt_completo();
        text = text.replace("# ARMADILHAS\nNão genericizar.", "");
        assert_eq!(missing_blocks(&text), vec!["ARMADILHAS"]);
    }

    #[test]
    fn media_ponderada_bate_com_os_pesos() {
        let scores = Scores {
            especificidade: 8.0,
            completude: 10.0,
            acionabilidade: 8.0,
            redundancia: 10.0,
            independencia: 9.0,
            verificabilidade: 7.0,
        };
        let manual: f64 = (8.0 * 2.0 + 10.0 * 2.0 + 8.0 * 1.5 + 10.0 + 9.0 * 1.5 + 7.0) / 9.0;
        let rounded = (manual * 10.0).round() / 10.0;
        assert_eq!(weighted_average(&scores), rounded);
    }
}
