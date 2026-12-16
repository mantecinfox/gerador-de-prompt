---
name: 04-saas-multi-tenant
description: Arquitetura SaaS multi-tenant, isolamento de dados/cache/filas, RBAC+ABAC, billing idempotente com webhooks assinados e rate-limiting por plano.
---

# Skill 04 — SaaS Multi-Tenant, Billing & Filas

## 1. Pilares Multi-Tenant Invioláveis
1. **Isolamento Ponta a Ponta (Banco, Cache, Storage e Filas)**:
   - Contexto de tenant extraído **exclusivamente** do token autenticado ou certificado mTLS — **jamais confiar em `tenant_id` enviado livremente no body/query sem cruzar com `tenant_memberships`**.
   - Chaves de cache e storage prefixadas obrigatoriamente por `tenant:{tenant_id}:...`.
   - Jobs assíncronos propagam `tenant_id` assinado e reidratam o contexto RLS antes de tocar o banco.
2. **Autorização Híbrida (RBAC + ABAC)**:
   - Verificar papel (`owner`, `admin`, `member`, `auditor`), escopo do plano (`plan_tier` / feature entitlements) e propriedade do recurso antes de qualquer mutação.
3. **Billing, Quotas & Webhooks Idempotentes**:
   - Validar assinatura criptográfica (`HMAC-SHA-256` com timestamp anti-replay `<= 5 min`) em todos os webhooks de pagamento.
   - Persistir `webhook_event_id` com constraint `UNIQUE` na mesma transação da mudança de assinatura (padrão *Transactional Inbox/Outbox*) para garantir processamento exatamente-uma-vez.
4. **Proteção contra Noisy Neighbor**:
   - Aplicar rate-limiting (`token bucket` / `sliding window`) e limites de concorrência/payload isolados **por `tenant_id` e `plan_tier`**, retornando HTTP `429` com `Retry-After`.
   - Filas com *Dead-Letter Queue (DLQ)* após `max_attempts` e alertas de envenenamento.

## 2. Checklist de Verificação SaaS
- [ ] Teste automatizado comprova que o Tenant A recebe `404/403` (zero vazamento) ao tentar acessar ID de recurso do Tenant B.
- [ ] Reenvio duplicado do mesmo webhook de pagamento não duplica créditos, faturas ou provisionamento.
