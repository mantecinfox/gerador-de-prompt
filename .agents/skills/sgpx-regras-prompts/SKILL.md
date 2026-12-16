---
name: sgpx-regras-prompts
description: >-
  Use this skill when creating, auditing, refining, or extending high-quality prompt generation rules,
  domain skills, or Llama.cpp prompt-engineering pipelines in the SGP-X project, or when the user asks
  to generate, review, or improve prompts for beginners using SGP-X standards.
---

# Skill SGP-X: Engenharia de Regras para Prompts de Alta Qualidade

Esta skill define o protocolo canônico do **SGP-X** para transformar ideias simples ou incompletas de usuários iniciantes em prompts de nível sênior, otimizados para geração gratuita local via **Llama.cpp** (`llama-server`).

## Quando Ativar

- Criar, revisar ou calibrar prompts gerados pelo SGP-X.
- Adicionar ou ajustar **Skills de Domínio** e **Regras Determinísticas (`R01`–`R12`)** em [src/rules.rs](../../src/rules.rs) e [src/prompts.rs](../../src/prompts.rs).
- Diagnosticar por que um modelo local no `llama.cpp` gerou prompts genéricos, truncados ou com nota inflada.

## Protocolo de 4 Etapas para Geração de Prompts Excepcionais

1. **Diagnóstico de Entrada e Fechamento de Lacunas**:
   - Avalie os 6 pilares: *Público-alvo*, *Objetivo prático*, *Formato/Canal*, *Restrições negativas*, *Detalhes específicos do projeto* e *Tom de voz*.
   - **Nunca trave o iniciante** por falta de contexto: converta toda lacuna crítica em (a) uma premissa conservadora explícita e (b) uma variável autodescritiva `[NOME_DA_VARIAVEL: sugestão padrão]` dentro de `# CONTEXTO`. Proibido usar placeholders preguiçosos como `[inserir aqui]` ou `[...]`.

2. **Seleção da Skill de Domínio + Perfil de Execução**:
   - Ative a Skill primária correspondente ao tema (`codigo-arquitetura`, `copy-conteudo-seo`, `estrategia-negocios`, `dados-analise`, `criativo-visual`, `educacao-didatica`, `agentes-automacao`).
   - Se o projeto tocar saúde, jurídico, finanças ou dados pessoais (LGPD), acople **obrigatoriamente** as salvaguardas de `compliance-regulamentado`.
   - Consulte o catálogo completo das 12 regras e das 8 skills em [catalogo-12-regras-e-skills.md](./references/catalogo-12-regras-e-skills.md).

3. **Construção Focada em 9 Blocos Canônicos (Markdown Puro por Segmento)**:
   - Gere um segmento por vez em Markdown puro (nunca aninhe múltiplos prompts longos dentro de um único JSON no `llama.cpp`).
   - Todo prompt deve conter na ordem exata (`pt-BR` / `en-US` / `es-ES`):
     `# PAPEL`, `# CONTEXTO`, `# TAREFA`, `# REQUISITOS`, `# PASSO A PASSO`, `# FORMATO DE SAÍDA`, `# EXEMPLO`, `# CRITÉRIOS DE QUALIDADE`, `# ARMADILHAS`.
   - Garanta fronteira explícita `escopo_exclusivo` vs. `nao_cobrir` entre segmentos para zero redundância.

4. **Validação Determinística (`R01`–`R12`) e Auto-Cura Cirúrgica**:
   - Todo prompt deve passar nas 12 regras objetivas (densidade mínima, zero clichês vagos, restrições negativas explícitas, >= 4 passos cognitivos numerados, >= 5 critérios `- [ ]` binários, >= 3 armadilhas `❌ -> ✅`, ancoragem lexical no projeto e sobreposição Jaccard <= 48%).
   - Se um segmento falhar, repare **apenas o segmento reprovado** listando os códigos exatos das violações.

## Validação no Repositório

Sempre que alterar regras em `src/rules.rs` ou templates em `src/prompts.rs`, execute:

```powershell
cargo test
```

Verifique se os testes de detecção de skills, limpeza de tags `<think>`, extração de variáveis e reprovação de prompts rasos passam sem avisos de compilação.
