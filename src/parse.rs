use serde_json::Value;

pub fn strip_thinking(text: &str) -> String {
    let mut current = text.to_string();
    loop {
        let lower = current.to_ascii_lowercase();
        if let Some(start) = lower.find("<think>") {
            if let Some(rel_end) = lower[start + 7..].find("</think>") {
                let end = start + 7 + rel_end + 8;
                current.replace_range(start..end, "");
                continue;
            } else {
                // Tag <think> aberta e truncada antes de fechar
                current.replace_range(start..current.len(), "");
            }
        } else if let Some(end) = lower.find("</think>") {
            // Alguns templates do llama.cpp omitem <think> de abertura no prompt e emitem só </think>
            current.replace_range(0..end + 8, "");
            continue;
        }
        break;
    }
    current
}

pub fn extract_json(text: &str) -> anyhow::Result<Value> {
    let stripped = strip_thinking(text);
    let cleaned = strip_fence(stripped.trim());
    let mut candidates = vec![
        cleaned.clone(),
        repair_json(&cleaned),
        close_truncated(&repair_json(&cleaned)),
    ];
    if let Some(slice) = object_slice(&cleaned) {
        candidates.push(slice.to_string());
        let repaired = repair_json(slice);
        candidates.push(repaired.clone());
        candidates.push(close_truncated(&repaired));
    }
    for candidate in candidates {
        if let Ok(value) = serde_json::from_str::<Value>(&candidate) {
            if value.is_object() {
                return Ok(value);
            }
        }
    }
    anyhow::bail!("não foi possível ler o objeto JSON")
}

fn object_slice(text: &str) -> Option<&str> {
    let start = text.find('{')?;
    let end = text.rfind('}')?;
    if end < start {
        return None;
    }
    Some(&text[start..=end])
}

fn repair_json(text: &str) -> String {
    let mut out = String::new();
    let mut in_string = false;
    let mut escape = false;
    for ch in text.chars() {
        if in_string {
            if escape {
                out.push(ch);
                escape = false;
                continue;
            }
            match ch {
                '\\' => {
                    out.push('\\');
                    escape = true;
                }
                '"' => {
                    in_string = false;
                    out.push('"');
                }
                '\n' => out.push_str("\\n"),
                '\r' => {}
                '\t' => out.push_str("\\t"),
                c if (c as u32) < 0x20 => {}
                c => out.push(c),
            }
            continue;
        }
        if ch == '"' {
            in_string = true;
        }
        out.push(ch);
    }
    strip_trailing_commas(&out)
}

fn strip_trailing_commas(text: &str) -> String {
    let mut out = String::new();
    let chars: Vec<char> = text.chars().collect();
    let mut in_string = false;
    let mut escape = false;
    for (index, ch) in chars.iter().enumerate() {
        if in_string {
            out.push(*ch);
            if escape {
                escape = false;
            } else if *ch == '\\' {
                escape = true;
            } else if *ch == '"' {
                in_string = false;
            }
            continue;
        }
        if *ch == '"' {
            in_string = true;
            out.push(*ch);
            continue;
        }
        if *ch == ',' {
            let mut next = index + 1;
            while next < chars.len() && chars[next].is_whitespace() {
                next += 1;
            }
            if next < chars.len() && matches!(chars[next], '}' | ']') {
                continue;
            }
        }
        out.push(*ch);
    }
    out
}

fn close_truncated(text: &str) -> String {
    let mut out = String::new();
    let mut stack = Vec::new();
    let mut in_string = false;
    let mut escape = false;
    for ch in text.chars() {
        if in_string {
            out.push(ch);
            if escape {
                escape = false;
                continue;
            }
            if ch == '\\' {
                escape = true;
                continue;
            }
            if ch == '"' {
                in_string = false;
            }
            continue;
        }
        match ch {
            '"' => {
                in_string = true;
                out.push(ch);
            }
            '{' => {
                stack.push('}');
                out.push(ch);
            }
            '[' => {
                stack.push(']');
                out.push(ch);
            }
            '}' | ']' => {
                if stack.last() == Some(&ch) {
                    stack.pop();
                }
                out.push(ch);
            }
            _ => out.push(ch),
        }
    }
    if escape {
        out.push('n');
    }
    if in_string {
        out.push('"');
    }
    while out.ends_with(|ch: char| ch.is_whitespace()) {
        out.pop();
    }
    if out.ends_with(',') {
        out.pop();
    }
    if out.trim_end().ends_with(':') {
        out = strip_dangling_key(&out);
    }
    while let Some(ch) = stack.pop() {
        out.push(ch);
    }
    out
}

fn strip_dangling_key(text: &str) -> String {
    let trimmed = text.trim_end();
    let Some(cut) = trimmed.rfind(['{', '[', ',']) else {
        return trimmed.to_string();
    };
    let keep = trimmed[cut..].chars().next().unwrap();
    if keep == ',' {
        trimmed[..cut].to_string()
    } else {
        trimmed[..=cut].to_string()
    }
}

fn strip_fence(text: &str) -> String {
    let trimmed = text.trim();
    if !trimmed.starts_with("```") {
        return trimmed.to_string();
    }
    let mut lines: Vec<&str> = trimmed.lines().collect();
    if lines.first().is_some_and(|line| line.starts_with("```")) {
        lines.remove(0);
    }
    if lines.last().is_some_and(|line| line.starts_with("```")) {
        lines.pop();
    }
    lines.join("\n").trim().to_string()
}

#[cfg(test)]
mod tests {
    use super::extract_json;

    #[test]
    fn extrai_json_puro() {
        let value = extract_json(r#"{"resumo_analise":"ok"}"#).unwrap();
        assert_eq!(value["resumo_analise"], "ok");
    }

    #[test]
    fn extrai_json_com_cerca_markdown() {
        let raw = "```json\n{\"aprovado\":true}\n```";
        let value = extract_json(raw).unwrap();
        assert_eq!(value["aprovado"], true);
    }

    #[test]
    fn extrai_json_com_texto_ao_redor() {
        let raw = "segue o resultado:\n{\"nome\":\"SEO\"}\nfim";
        let value = extract_json(raw).unwrap();
        assert_eq!(value["nome"], "SEO");
    }

    #[test]
    fn aceita_virgula_sobrando_e_quebra_de_linha() {
        let raw = "{\n  \"resumo_analise\": \"linha 1\nlinha 2\",\n  \"segmentos\": [],\n}";
        let value = extract_json(raw).unwrap();
        assert_eq!(value["resumo_analise"], "linha 1\nlinha 2");
    }

    #[test]
    fn fecha_json_cortado_no_meio_do_texto() {
        let raw = r##"{"resumo_analise":"ok","segmentos":[{"nome":"SEO","prompt_md":"# PAPEL"##;
        let value = extract_json(raw).unwrap();
        assert_eq!(value["resumo_analise"], "ok");
        assert_eq!(value["segmentos"][0]["nome"], "SEO");
    }

    #[test]
    fn ignora_bloco_think_com_chaves_internas() {
        let raw = "<think>Testando {chave: invalida} antes</think>\n{\"resumo_analise\":\"limpo\"}";
        let value = extract_json(raw).unwrap();
        assert_eq!(value["resumo_analise"], "limpo");
    }
}
