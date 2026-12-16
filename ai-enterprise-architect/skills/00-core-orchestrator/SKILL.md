---
name: 00-core-orchestrator
description: Roteamento central entre skills, controle de janela de contexto no llama.cpp, protocolo de handoff e travas de memória.
---

# Skill 00 — Core Orchestrator (Governança & Roteamento)

## 1. Missão
Coordenar a decomposição de requisitos complexos em incrementos atômicos verificáveis sem estourar o KV-cache do `llama.cpp` e sem perder estado entre turnos.

## 2. Regras de Orquestração Invioláveis
1. **Orçamento Estrito de Contexto**:
   - Nunca carregue mais do que **2 skills de domínio** além desta no mesmo turno.
   - Antes de iniciar qualquer código, valide o estado em `memory/CURRENT_SPRINT.json` e os ADRs em `memory/ARCHITECTURE_DECISIONS.md`.
2. **Planejamento Validado por Schema**:
   - Toda decomposição de tarefa gera um plano compatível com `schemas/task_plan.schema.json`, definindo `exclusive_scope` e `do_not_touch` para cada passo.
3. **Matriz de Roteamento**:
   - Domínio, casos de uso, APIs e resiliência -> `01-software-architecture`
   - Auth, chaves, criptografia, tokens, LGPD/Zero-Trust -> `02-military-crypto-sec`
   - SQL, índices, migrations, performance e RLS -> `03-database-engineering`
   - Tenants, RBAC/ABAC, billing, webhooks e filas -> `04-saas-multi-tenant`
   - Web SSR, PWA, mobile, SEO técnico e design system -> `05-apps-and-web-frontend`
4. **Protocolo de Handoff & Fechamento**:
   - Nenhum passo muda para `completed_tasks` sem passar em `scripts/validate_security.py` e nos testes automatizados do módulo.
   - Ao concluir um incremento, atualize `CURRENT_SPRINT.json` e execute `scripts/context_compactor.py`.

## 3. Armadilhas Bloqueadas
- ❌ Gerar backend, banco, auth e frontend de uma só vez no mesmo turno -> ✅ Fatie em entregas verticais isoladas.
- ❌ Alterar arquivos listados em `locked_files` -> ✅ Respeite bloqueios de escopo ativos.
