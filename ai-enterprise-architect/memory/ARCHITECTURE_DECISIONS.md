# Architecture Decision Records (ADRs)

Este arquivo mantém as decisões arquiteturais aprovadas e imutáveis sem novo ADR explícito.

---

## ADR-001: Orquestração Local-First com Contexto Progressivo e Gramáticas no Llama.cpp
- **Status**: Aprovado
- **Contexto**: Modelos locais quantizados (7B–24B) perdem precisão quando recebem milhares de tokens irrelevantes ou quando precisam gerar múltiplos artefatos dentro de um único JSON sem restrição gramatical.
- **Decisão**:
  1. Manter `AGENT_INDEX.md` abaixo de 1.500 tokens como mapa fixo de boot.
  2. Carregar no máximo 2 módulos de `skills/` por tarefa.
  3. Utilizar `schemas/task_plan.schema.json` e `schemas/crypto_audit.gbnf` para restringir saídas estruturadas do `llama-server` a nível de amostragem de tokens.
- **Consequências**: Eliminação de erros de parsing JSON, menor consumo de VRAM no KV-cache e alta aderência às regras técnicas.

---

## ADR-002: Padrão Criptográfico Militar & Zero-Trust por Padrão
- **Status**: Aprovado
- **Contexto**: Aplicações SaaS e corporativas exigem proteção contra vazamento de banco, adulteração de tokens e comprometimento lateral.
- **Decisão**:
  1. Dados sensíveis em repouso usam **Envelope Encryption** (DEK por registro/tenant cifrada por KEK em KMS) com `AES-256-GCM` ou `ChaCha20-Poly1305` e nonce único via CSPRNG.
  2. Credenciais humanas usam exclusivamente `Argon2id` (`m >= 64 MiB, t >= 3, p >= 4`).
  3. Sessões usam tokens curtos (<= 15 min) assinados com `Ed25519`, validação estrita de `iss`/`aud`/`exp` e refresh tokens rotativos com detecção de reuso.
- **Consequências**: Bloqueio automático no CI (`scripts/validate_security.py`) contra algoritmos legados, segredos em código ou queries sem parametrização.

---

## ADR-003: Isolamento Multi-Tenant com Row-Level Security (RLS) Forçado
- **Status**: Aprovado
- **Contexto**: Bugs em filtros `WHERE tenant_id = ...` na aplicação são a principal causa de vazamento cruzado entre clientes SaaS.
- **Decisão**:
  1. Toda tabela multi-tenant exige coluna `tenant_id UUID NOT NULL` com `ENABLE ROW LEVEL SECURITY` e `FORCE ROW LEVEL SECURITY`.
  2. O pool da aplicação opera com role sem privilégio `BYPASSRLS` e define `SET LOCAL app.current_tenant_id = '<uuid>'` dentro de cada transação autenticada.
- **Consequências**: Mesmo que um repositório omita o filtro `WHERE`, o PostgreSQL bloqueia leitura e escrita entre tenants.
