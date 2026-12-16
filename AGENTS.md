---
description: Regras arquiteturais e de engenharia de prompts do SGP-X (Llama.cpp local como padrão gratuito e motor determinístico de 12 regras).
---

# Diretrizes do Projeto SGP-X

1. **Llama.cpp Local como Padrão Gratuito**:
   - `llama` é sempre o provedor padrão (`sort_order = 1`, `default_provider = 'llama'`), operando localmente nas portas `8081`, `8085`, `8090` ou `8080` sem custo de API.
   - `gemini` e `deepseek` permanecem apenas como provedores opcionais; nenhuma funcionalidade principal pode depender de chave paga.
   - Nunca bloquear modelos locais em `model_checks` sem antes executar o micro-probe automático (`probe_and_record_llama`).

2. **Pipeline Otimizado para Modelos Locais (3 Estágios)**:
   - **Estágio 1 (Planejador)**: JSON enxuto apenas com metadados e fronteiras de escopo (`escopo_exclusivo` e `nao_cobrir`), sem embutir Markdown longo dentro de strings JSON.
   - **Estágio 2 (Construtor por Segmento)**: 1 chamada focada por segmento em **Markdown puro** (`json_mode: false`), evitando erros de escape JSON em blocos de código/exemplos e evitando diluição de atenção em modelos quantizados (7B–24B).
   - **Estágio 3 (Auditoria Híbrida + Auto-Cura Cirúrgica)**: Combina validação determinística em Rust (`src/rules.rs`, regras `R01`–`R12`) com auditoria semântica e repara individualmente apenas os segmentos que falharem, sem descartar segmentos já aprovados.

3. **Manutenção das Skills e Regras**:
   - Ao evoluir regras ou adicionar domínios ao gerador, utilize a skill `.agents/skills/sgpx-regras-prompts/SKILL.md` e mantenha `src/rules.rs`, `src/prompts.rs` e os testes unitários sincronizados.
