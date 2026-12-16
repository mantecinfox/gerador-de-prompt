# Catálogo das 12 Regras Determinísticas e 8 Skills de Domínio (SGP-X)

## As 12 Regras Determinísticas (`R01` a `R12`)

| Código | Bloco Alvo | Regra Objetiva | Severidade |
| :--- | :--- | :--- | :--- |
| **R01** | Todos os 9 | Presença exata dos 9 blocos canônicos no idioma escolhido (`pt-BR`, `en-US` ou `es-ES`). | Crítica |
| **R02** | Todos | Densidade mínima anti-rascunho (>= 45 caracteres por bloco e >= 900 caracteres totais). | Crítica |
| **R03** | Geral | Bloqueio de instruções vagas e clichês de IA (*"seja criativo"*, *"faça o melhor possível"*, *"no mundo digital de hoje"*, *"lorem ipsum"*). | Aviso |
| **R04** | `# REQUISITOS` | Presença obrigatória de **Restrições Negativas** explícitas (*Não*, *Proibido*, *Evite*, *Nunca*). | Crítica |
| **R05** | `# PASSO A PASSO` | Mínimo de **4 etapas numeradas** conduzindo o raciocínio interno até a autoverificação final. | Crítica |
| **R06** | `# CRITÉRIOS DE QUALIDADE` | Mínimo de **5 itens verificáveis** em formato de checklist (`- [ ] ...`) com critério binário. | Crítica |
| **R07** | `# ARMADILHAS` | Mínimo de **3 erros reais do domínio** com a respectiva prevenção (`❌ Erro -> ✅ Como evitar`). | Aviso |
| **R08** | `# PAPEL` | Enquadramento explícito de meta-prompt na 2ª pessoa com cargo sênior e especialidade (*"Você é um..."*). | Aviso |
| **R09** | `# CONTEXTO` / `# EXEMPLO` | Ancoragem lexical real nos termos-chave do título e contexto do usuário (bloqueia templates genéricos). | Crítica |
| **R10** | `# CONTEXTO` | Higiene de variáveis: exige `[NOME_DESCRITIVO: sugestão]` e reprova `[inserir aqui]` ou `[...]`. | Aviso |
| **R11** | Pacote Multi-Segmento | Sobreposição lexical Jaccard <= 48% entre segmentos irmãos (garante escopo exclusivo). | Aviso |
| **R12** | Domínios Sensíveis / Regras Extras | Impõe travas éticas, LGPD e validação profissional humana em saúde, jurídico e finanças, além das regras globais do usuário. | Crítica |

## As 12 Skills de Domínio (Incluindo Módulos AI Enterprise Architect)

1. **`codigo-arquitetura` (Engenharia de Software & Código)**: Stack explícita, Clean Architecture, contratos de I/O, tratamento completo de erros, segurança/OWASP, testes de borda e proibição absoluta de `// TODO`.
2. **`seguranca-cripto-militar` (Segurança Militar, Criptografia & Zero-Trust)**: AEAD (`AES-256-GCM` / `XChaCha20-Poly1305`), `Argon2id`, Envelope Encryption via KMS, AAD com `tenant_id`, sessões `Ed25519` curtas, Blind Index para PII e zero segredos no código.
3. **`banco-dados-rls` (Engenharia de Banco de Dados, Performance & RLS)**: PostgreSQL estrito (`UUID`, `TIMESTAMPTZ`, `NUMERIC`/centavos), índices compostos liderados por `tenant_id`, keyset pagination, `ENABLE/FORCE ROW LEVEL SECURITY` e migrations zero-downtime.
4. **`saas-multi-tenant` (SaaS Multi-Tenant, Billing, RBAC & Filas)**: Isolamento de banco/cache/storage/filas por `tenant_id`, RBAC+ABAC, webhooks de billing idempotentes com HMAC anti-replay, rate-limit por plano e DLQ.
5. **`apps-web-frontend` (Apps, PWA, Web Frontend SSR & SEO Técnico)**: Design Tokens, 5 estados obrigatórios de UI (Skeleton, Empty, Success, Error, Submitting), Core Web Vitals, JSON-LD, WCAG 2.2 AA e CSP/anti-XSS.
6. **`copy-conteudo-seo` (Copywriting, Conteúdo & SEO)**: Frameworks de persuasão (PAS, AIDA, PASTOR), bloqueio de clichês robóticos, mapeamento de dores/objeções reais, escaneabilidade e CTA único verificável.
7. **`estrategia-negocios` (Estratégia, Produto & Negócios)**: Trade-offs explícitos (o que não fazer), matriz de priorização (RICE/ICE), horizonte 30/60/90 dias, KPIs com metas e mitigação de riscos.
8. **`dados-analise` (Dados, Métricas & Pesquisa Analítica)**: Separação rigorosa entre Fato, Premissa e Inferência; proibição de inventar estatísticas; fórmulas com numerador/denominador; tabelas orientadas a decisão.
9. **`criativo-visual` (Imagem, Vídeo, Design & UI/UX)**: Gramática visual física (sujeito, lente/enquadramento, luz, paleta, proporção), Negative Prompt obrigatório e estados completos de UI + contraste.
10. **`educacao-didatica` (Educação, Cursos & Didática)**: Andaime pedagógico (intuitivo -> formal), analogia prática, exemplo resolvido, erro comum de iniciantes e exercício com gabarito comentado.
11. **`agentes-automacao` (System Prompts, Agentes & Automação)**: Blindagem contra prompt injection, fronteiras de ferramentas/escalonamento humano, política explícita de não-invenção quando faltar dado na base (RAG).
12. **`compliance-regulamentado` (Saúde, Jurídico, Finanças & LGPD)**: Acionada automaticamente como skill primária ou complementar em temas regulados; proíbe diagnóstico/parecer definitivo, proíbe fabricar leis/artigos e exige revisão profissional habilitada.

## Perfis de Execução na IA Alvo & Kit Enterprise Architect

- **`universal`**: Execução direta autônoma em qualquer LLM.
- **`interativo-perguntas`**: A IA executora faz 3 a 5 perguntas cirúrgicas ao usuário antes de fechar a resposta definitiva (excelente para iniciantes com ideia ainda aberta).
- **`local-compacto`**: Densidade máxima, frases curtas no imperativo e zero ambiguidade para modelos locais 7B–24B.
- **`raciocinio-profundo`**: Exige comparação de alternativas, avaliação de trade-offs e teste de casos extremos.
- **`agente-system`**: Formato de System Prompt permanente para bots, assistentes e fluxos recorrentes.
- **`arquiteto-enterprise`**: Integra diretamente com `ai-enterprise-architect/` (`AGENT_INDEX.md` < 1.500 tokens, `memory/CURRENT_SPRINT.json`, `ARCHITECTURE_DECISIONS.md`, `SCHEMA_SNAPSHOT.sql`, gramáticas GBNF/JSON Schema e `scripts/validate_security.py`), exportável em `.zip` via `/api/generations/:id/export?format=kit`.
