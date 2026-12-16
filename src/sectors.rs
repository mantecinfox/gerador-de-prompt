use crate::audit::fold;
use serde::{Deserialize, Serialize};
use std::sync::OnceLock;
#[derive(Debug, Serialize, Deserialize)]
pub struct Sector {
    pub id: String,
    pub label: String,
    pub skill: String,
    pub keywords: Vec<String>,
    pub objective: String,
    pub inputs: String,
    pub output: String,
    pub constraints: String,
    pub titulo: String,
    pub contexto: String,
    pub tom: String,
    pub profile: String,
}
pub fn catalog() -> &'static [Sector] {
    static CATALOG: OnceLock<Vec<Sector>> = OnceLock::new();
    CATALOG.get_or_init(|| {
        serde_json::from_str(include_str!("../static/sectors.json"))
            .expect("validated sector catalog")
    })
}
pub fn infer(text: &str) -> Option<&'static Sector> {
    let words = |s: &str| {
        fold(s)
            .split(|c: char| !c.is_alphanumeric())
            .filter(|s| !s.is_empty())
            .collect::<Vec<_>>()
            .join(" ")
    };
    let normalized = format!(" {} ", words(text));
    catalog()
        .iter()
        .filter_map(|sector| {
            let score: usize = sector
                .keywords
                .iter()
                .filter(|kw| normalized.contains(&format!(" {} ", words(kw))))
                .map(|kw| kw.chars().count())
                .max()
                .unwrap_or(0);
            (score > 0).then_some((sector, score))
        })
        .max_by_key(|(_, score)| *score)
        .map(|(sector, _)| sector)
}

pub fn guidance(text: &str) -> String {
    infer(text).map(|s| format!("\n# ESPECIALIZAÇÃO SETORIAL INFERIDA: {}\nObjetivo de referência (adapte ao pedido real): {}\nConfirme: {}\nEntregável de referência: {}\nRestrições obrigatórias: {}\nNunca substitua o objetivo explícito do usuário pelo exemplo do catálogo.\n", s.label, s.objective, s.inputs, s.output, s.constraints)).unwrap_or_default()
}
