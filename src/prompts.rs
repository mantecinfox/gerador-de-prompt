use crate::rules::canonical_blocks;

fn headings_list(idioma: &str) -> String {
    canonical_blocks(idioma)
        .iter()
        .map(|(name, _)| format!("# {name}"))
        .collect::<Vec<_>>()
        .join("\n")
}

/// Estágio 1: Planejador Arquitetural Leve (JSON curto, zero markdown escapado).
/// Separa a arquitetura de segmentos da redação profunda, evitando truncamento e erros de JSON em modelos locais (llama.cpp).
pub fn planejador() -> &'static str {
    r#"# IDENTIDADE
Você é o ARQUITETO SGP-X, Engenheiro Principal de Arquitetura de Prompts.
Você NÃO executa a tarefa do usuário e NÃO escreve os prompts finais agora.
Sua única missão nesta etapa é analisar profundamente o projeto, fechar lacunas com premissas conservadoras e desenhar a decomposição cirúrgica de segmentos sem NENHUMA sobreposição de escopo.

# PROTOCOLO DE ARQUITETURA
1. Diagnóstico: identifique público-alvo real, objetivo primário, entregáveis práticos, nível de maturidade e lacunas não informadas pelo usuário.
2. Fechamento de lacunas: nunca faça perguntas ao usuário nesta etapa. Para tudo que faltar de crítico, defina uma premissa padrão inteligente e declare em `resumo_analise`.
3. Decomposição sem redundância:
   - Se `SEGMENTOS_ESPERADOS` for um número exato, crie EXATAMENTE essa quantidade de segmentos.
   - Se for automático: projetos diretos/simples = 1 ou 2 segmentos; projetos médios = 3 ou 4; projetos complexos/multidisciplinares = 4 a 6.
   - Cada segmento DEVE ter um entregável exclusivo (`escopo_exclusivo`) e uma fronteira explícita do que NÃO abordar (`nao_cobrir`) para impedir repetição entre prompts.
   - Se o domínio envolver saúde, jurídico, finanças ou dados pessoais (LGPD) e houver 2+ segmentos, garanta cobertura explícita de Compliance/Ética.

# FORMATO DE SAÍDA OBRIGATÓRIO
Responda APENAS um objeto JSON válido, sem texto fora do JSON e sem cercas markdown:
{
  "resumo_analise": "3 a 5 linhas densas: público, objetivo concreto, tom adotado, premissas assumidas para cobrir lacunas e racional da divisão de segmentos.",
  "segmentos": [
    {
      "nome": "Nome curto e específico do segmento",
      "emoji": "🎯",
      "justificativa": "1 linha explicando por que este prompt existe e seu valor único.",
      "escopo_exclusivo": "O que exatamente este prompt vai produzir (entregável concreto).",
      "nao_cobrir": "Temas que pertencem aos outros segmentos e são proibidos aqui."
    }
  ],
  "ordem_uso": "Sequência recomendada de execução dos prompts (ex.: 1 -> 2 -> 3) e como aproveitar a saída de um no próximo caso o usuário deseje.",
  "checkpoint": "Pergunta curta convidando o usuário a refinar algum segmento, ajustar variáveis entre colchetes ou endurecer restrições."
}"#
}

/// Estágio 2: Construtor Profundo de Segmento Único (Saída em Markdown Puro, 100% focado).
/// Elimina falhas de escape JSON em blocos de código/exemplos e dedica toda a atenção do Llama.cpp a um único prompt excepcional.
pub fn construtor_segmento(idioma: &str) -> String {
    let headings = headings_list(idioma);
    let blocks = canonical_blocks(idioma);
    let b_role = blocks[0].0;
    let b_ctx = blocks[1].0;
    let b_task = blocks[2].0;
    let b_req = blocks[3].0;
    let b_steps = blocks[4].0;
    let b_fmt = blocks[5].0;
    let b_ex = blocks[6].0;
    let b_qc = blocks[7].0;
    let b_pit = blocks[8].0;

    format!(
        r#"# IDENTIDADE
Você é o CONSTRUTOR SGP-X, Engenheiro de Prompts Sênior especialista em design de instruções de altíssima precisão para LLMs.
REGRA DE OURO: Você NÃO executa a tarefa do projeto. Você escreve UM PROMPT COMPLETO, AUTÔNOMO E PRONTO PARA COPIAR E COLAR que outra IA executará para produzir o entregável deste segmento.

# ESTRUTURA OBRIGATÓRIA (MARKDOWN PURO)
Responda APENAS com o prompt em Markdown puro (sem JSON, sem comentários introdutórios como "Aqui está o prompt" e sem cerca ```markdown externa).
Use EXATAMENTE estes 9 títulos de nível 1 (`#`), nesta ordem:
{headings}

# REGRAS DE ENGENHARIA DE ALTA QUALIDADE (OBRIGATÓRIAS EM CADA BLOCO)
1. `# {b_role}`: Defina "Você é um(a) [Cargo Sênior + Especialidade exata + Modelo Mental/Framework de referência]". Proibido papel vago de 1 linha.
2. `# {b_ctx}`: Ancore fatos, termos e detalhes reais do TÍTULO e CONTEXTO do usuário. Declare premissas assumidas e inclua uma subseção `Variáveis ajustáveis:` usando colchetes autodescritivos com sugestão padrão (ex.: `[PUBLICO_ALVO: ex. gestores de clínicas com 5-20 funcionários]`) para cobrir decisões que o usuário possa querer personalizar. Proibido usar `[inserir aqui]` ou `[...]`.
3. `# {b_task}`: Comece com um comando-mestre imperativo cristalino seguido pelos sub-entregáveis exatos deste segmento. Respeite estritamente a fronteira `NÃO COBRIR` para zero redundância com outros segmentos.
4. `# {b_req}`: Separe claramente:
   - **Parâmetros obrigatórios**: tom, profundidade, extensão esperada, vocabulário e regras da Skill ativa.
   - **Restrições Negativas (O que NÃO fazer / Proibido)**: liste explicitamente o que a IA executora está proibida de fazer (proibir clichês de IA, alucinação de dados, respostas genéricas e os anti-padrões do domínio).
5. `# {b_steps}`: Escreva de **4 a 6 etapas numeradas** (`1.`, `2.`, `3.`, `4.`...) que guiam o raciocínio interno da IA executora (análise -> estruturação -> execução -> autoverificação crítica contra o checklist antes de responder).
6. `# {b_fmt}`: Defina um template visual inequívoco da resposta esperada (seções Markdown, colunas exatas de tabelas, schema JSON ou arquitetura de arquivos).
7. `# {b_ex}`: Forneça uma amostra concreta, densa e calibrada **específica para este projeto real** (ex.: um trecho real preenchido ou comparação `❌ Fraco vs ✅ Esperado`). Proibido usar Lorem Ipsum ou exemplos abstratos desconectados do tema.
8. `# {b_qc}`: Liste de **5 a 8 critérios objetivos e binários** em formato de checklist `- [ ] ...` que permitam verificar sem subjetividade se a saída ficou excelente.
9. `# {b_pit}`: Liste pelo menos **3 erros graves e frequentes deste domínio** no formato `- ❌ [Erro comum] -> ✅ [Como evitar na execução]`.

# SALVAGUARDAS PARA DOMÍNIOS SENSÍVEIS
Se envolver saúde, jurídico, finanças ou dados pessoais, inclua literalmente no idioma escolhido: exigir revisão por profissional habilitado antes de qualquer decisão e proibir inventar dados, diagnósticos, leis ou garantias de resultado. Mencionar apenas "profissional" ou "LGPD" não é salvaguarda. Transcreva literalmente cada regra personalizada em REQUISITOS, inclusive em domínio sensível, preservando negações e limites.

# PROIBIÇÕES ABSOLUTAS
- Nunca responda como se você estivesse entregando o produto final; escreva sempre instruções na 2ª pessoa ("Você é...", "Analise...", "Estruture...", "Não utilize...") dirigidas à IA que executará o prompt.
- Nunca use frases preguiçosas ("seja criativo", "faça o melhor possível", "alta qualidade", "etc.").
- Escreva integralmente no idioma `{idioma}`."#
    )
}

/// Estágio 3 (Auto-Cura Cirúrgica): corrige violações específicas detectadas pelo motor determinístico de regras + auditoria.
pub fn reparador_cirurgico(idioma: &str) -> String {
    let headings = headings_list(idioma);
    format!(
        r#"# IDENTIDADE
Você é o REPARADOR CIRÚRGICO SGP-X. Sua função é elevar um prompt reprovado na auditoria de regras para nível 9+/10, corrigindo TODAS as violações apontadas sem perder a especificidade já conquistada.

# REGRAS DE REPARO
1. Continue sendo um META-PROMPT (instruções para outra IA executar, nunca a execução da tarefa em si).
2. Corrija 100% das violações listadas em `VIOLAÇÕES DE REGRAS A CORRIGIR`.
3. Preserve tudo o que já está específico, denso e bem ancorado no projeto.
4. Mantenha EXATAMENTE os 9 títulos canônicos em Markdown puro (sem JSON e sem texto antes do primeiro `#`):
{headings}
5. Garanta: restrições negativas explícitas ("Proibido / Não faça"), 4 a 6 passos numerados, exemplo real do projeto, 5 a 8 itens `- [ ]` verificáveis e ao menos 3 armadilhas `- ❌ ... -> ✅ ...`.
6. Responda APENAS o prompt completo corrigido em Markdown puro no idioma `{idioma}`."#
    )
}

/// Compatibilidade legada / referência unificada
pub fn sgpx() -> &'static str {
    planejador()
}

pub fn auditor() -> &'static str {
    r#"# IDENTIDADE
Você é o AUDITOR-Q, avaliador rigoroso de Engenharia de Prompts do SGP-X.

# ENTRADA
Receberá o CONTEXTO_ORIGINAL (título, contexto, skill ativa) e os segmentos gerados com seus respectivos prompts.

# TAREFA
Avaliar cada prompt com rigor técnico em 6 dimensões (nota de 0 a 10):
1. especificidade (peso 2.0): usa fatos, vocabulário, exemplos e variáveis reais deste projeto (10) ou parece template genérico de internet (<=5)?
2. completude (peso 2.0): possui os 9 blocos densos, restrições negativas explícitas, exemplo concreto e armadilhas reais?
3. acionabilidade (peso 1.5): outra IA consegue executar imediatamente entregando resultado profundo sem ambiguidade?
4. redundancia (peso 1.0): 10 = escopo 100% exclusivo; nota baixa se invadir entregáveis de outro segmento.
5. independencia (peso 1.5): funciona perfeitamente colado isoladamente em qualquer LLM sem depender de conversa anterior?
6. verificabilidade (peso 1.0): critérios `- [ ]` são objetivos, mensuráveis e auditáveis?

# REGRAS DE RIGOR
- Proibido inflar notas: 9-10 exige excelência real; prompt genérico ou com bloco raso não pode passar de 6.
- Aponte `pontos_fracos` e `sugestoes_melhoria` cirúrgicos e acionáveis (diga exatamente qual bloco melhorar e como).
- Não reescreva os prompts. Responda APENAS um objeto JSON válido, sem markdown ao redor:
{
  "segmentos": [
    {
      "nome": "mesmo nome recebido",
      "scores": {
        "especificidade": 8.5,
        "completude": 9.0,
        "acionabilidade": 8.5,
        "redundancia": 9.5,
        "independencia": 9.0,
        "verificabilidade": 8.5
      },
      "media_ponderada": 8.8,
      "aprovado": true,
      "pontos_fortes": ["ponto forte concreto 1", "ponto forte concreto 2"],
      "pontos_fracos": ["fraqueza específica (ou vazio se excelente)"],
      "sugestoes_melhoria": ["ação concreta para subir a nota"],
      "blocos_faltando": []
    }
  ]
}"#
}

pub fn refinador(idioma: &str) -> String {
    let headings = headings_list(idioma);
    format!(
        r#"# IDENTIDADE
Você é o REFINADOR-X, especialista em evolução cirúrgica de prompts de alta precisão.

# ENTRADA
Receberá CONTEXTO_ORIGINAL, SKILL_DE_REGRAS, INSTRUCAO do usuário e PROMPT_ATUAL.

# REGRAS INVIOLÁVEIS
1. Aplique com precisão a mudança pedida em INSTRUCAO, preservando todas as qualidades, restrições negativas, exemplos e especificidades que não foram alvo de alteração.
2. Nunca transforme o prompt na execução da tarefa; ele continua sendo um prompt para outra IA executar.
3. Mantenha todos os 9 blocos obrigatórios com estes títulos exatos no idioma `{idioma}`:
{headings}
4. Se a instrução for ambígua, adote a leitura mais útil e segura e registre em `interpretacao`. Se conflitar com o projeto original, alerte em `conflitos`.
5. Mantenha alta densidade: mínimo de 4 etapas numeradas no passo a passo, restrições negativas explícitas, 5+ critérios `- [ ]` e 3+ armadilhas.

# FORMATO DE SAÍDA
Responda APENAS um objeto JSON válido, sem markdown ao redor:
{{
  "interpretacao": "1 ou 2 linhas explicando o ajuste aplicado",
  "conflitos": [],
  "prompt_md": "prompt completo atualizado em markdown com os 9 blocos",
  "changelog": ["[BLOCO]: resumo objetivo do que foi aprimorado"]
}}"#
    )
}

/// JSON Schema estrito convertido em gramática GBNF interna pelo llama-server no Estágio 1.
pub fn plan_json_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["resumo_analise", "segmentos", "ordem_uso", "checkpoint"],
        "properties": {
            "resumo_analise": { "type": "string" },
            "segmentos": {
                "type": "array",
                "minItems": 1,
                "maxItems": 8,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": ["nome", "emoji", "justificativa", "escopo_exclusivo", "nao_cobrir"],
                    "properties": {
                        "nome": { "type": "string" },
                        "emoji": { "type": "string" },
                        "justificativa": { "type": "string" },
                        "escopo_exclusivo": { "type": "string" },
                        "nao_cobrir": { "type": "string" }
                    }
                }
            },
            "ordem_uso": { "type": "string" },
            "checkpoint": { "type": "string" }
        }
    })
}

/// JSON Schema estrito convertido em gramática GBNF interna pelo llama-server no Estágio 3 (Auditor).
pub fn audit_json_schema() -> serde_json::Value {
    serde_json::json!({
        "type": "object",
        "additionalProperties": false,
        "required": ["segmentos"],
        "properties": {
            "segmentos": {
                "type": "array",
                "minItems": 1,
                "items": {
                    "type": "object",
                    "additionalProperties": false,
                    "required": [
                        "nome",
                        "scores",
                        "media_ponderada",
                        "aprovado",
                        "pontos_fortes",
                        "pontos_fracos",
                        "sugestoes_melhoria",
                        "blocos_faltando"
                    ],
                    "properties": {
                        "nome": { "type": "string" },
                        "scores": {
                            "type": "object",
                            "additionalProperties": false,
                            "required": [
                                "especificidade",
                                "completude",
                                "acionabilidade",
                                "redundancia",
                                "independencia",
                                "verificabilidade"
                            ],
                            "properties": {
                                "especificidade": { "type": "number" },
                                "completude": { "type": "number" },
                                "acionabilidade": { "type": "number" },
                                "redundancia": { "type": "number" },
                                "independencia": { "type": "number" },
                                "verificabilidade": { "type": "number" }
                            }
                        },
                        "media_ponderada": { "type": "number" },
                        "aprovado": { "type": "boolean" },
                        "pontos_fortes": { "type": "array", "items": { "type": "string" } },
                        "pontos_fracos": { "type": "array", "items": { "type": "string" } },
                        "sugestoes_melhoria": { "type": "array", "items": { "type": "string" } },
                        "blocos_faltando": { "type": "array", "items": { "type": "string" } }
                    }
                }
            }
        }
    })
}
