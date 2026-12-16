---
name: 01-software-architecture
description: Clean Architecture, Hexagonal Ports & Adapters, DDD pragmático, contratos de API idempotentes, resiliência e observabilidade.
---

# Skill 01 — Software Architecture (Clean Architecture & DDD)

## 1. Regras Arquiteturais Obrigatórias
1. **Regra de Dependência Estrita (Ports & Adapters)**:
   - `domain/` (entidades, value objects, invariantes e erros de negócio) **zero dependências** de frameworks HTTP, ORM ou SDK externo.
   - `application/` (use cases, portas/traits de entrada e saída, transações).
   - `adapters/` (controllers HTTP/gRPC, repositórios SQL, clientes externos, filas).
2. **Contratos de API Determinísticos**:
   - Versionamento explícito (`/api/v1/...`), validação estrita de payload na borda (tipos, limites de tamanho, regex) e respostas de erro padronizadas (RFC 9457 Problem Details) sem vazar stacktrace interno.
   - Mutações críticas (`POST`/`PATCH` de pagamento, pedidos ou provisionamento) exigem cabeçalho `Idempotency-Key`.
3. **Resiliência & Concorrência**:
   - Todo cliente externo exige `connect_timeout`, `request_timeout`, retry com exponential backoff + jitter apenas para falhas transitórias idempotentes, e circuit breaker.
   - Proibido código incompleto com `// TODO`, `unimplemented!()` ou `pass` em fluxos de produção.
4. **Observabilidade Estruturada**:
   - Logs estruturados JSON com `trace_id`, `tenant_id` e `latency_ms` — **proibido logar PII, senhas, tokens ou chaves**.

## 2. Checklist de Verificação
- [ ] Regras de negócio podem ser testadas em memória sem subir banco ou servidor HTTP.
- [ ] Timeouts explícitos configurados em 100% das chamadas de rede e banco.
- [ ] Nenhum tipo de infraestrutura (ex.: `sqlx::Row` ou `axum::Json`) vaza para `domain/`.
