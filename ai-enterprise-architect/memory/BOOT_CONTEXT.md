# BOOT_CONTEXT — Resumo Compactado de Sessão (< 1.200 tokens)
- **Gerado em**: `2026-12-16T14:44:19Z`
- **Projeto**: AI Enterprise Workspace (`SPRINT-001`)
- **Status**: `ready` | **Gate de Segurança**: `PENDING`

## Tarefa Ativa
- **ID**: `TASK-001` — Inicializar fundação multi-tenant segura no workspace/
- **Skills para carregar**: `00-core-orchestrator`, `01-software-architecture`, `02-military-crypto-sec`
- **Arquivos bloqueados**: nenhum
- **Próximo passo imediato**: Definir o escopo do primeiro módulo em workspace/ e gerar plano validado por schemas/task_plan.schema.json.

## Critérios de Aceite Atuais
- [ ] Nenhuma credencial ou chave hardcoded detectada por scripts/validate_security.py
- [ ] Contratos de domínio desacoplados da camada HTTP e banco
- [ ]  Políticas RLS validadas contra memory/SCHEMA_SNAPSHOT.sql

## ADRs Vigentes (Imutáveis)
- ADR-001: Orquestração Local-First com Contexto Progressivo e Gramáticas no Llama.cpp
- ADR-002: Padrão Criptográfico Militar & Zero-Trust por Padrão
- ADR-003: Isolamento Multi-Tenant com Row-Level Security (RLS) Forçado

## Snapshot do Banco de Dados
- **Tabelas mapeadas (4)**: `tenants`, `users`, `tenant_memberships`, `audit_logs`
- **Tabelas com RLS habilitado**: 2
