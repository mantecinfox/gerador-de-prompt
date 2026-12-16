---
name: 03-database-engineering
description: Modelagem PostgreSQL de alta performance, índices compostos/parciais, particionamento, Row-Level Security (RLS) e migrations zero-downtime.
---

# Skill 03 — Database Engineering (PostgreSQL & RLS)

## 1. Regras de Modelagem & Integridade
1. **Tipos e Constraints Estritos**:
   - Usar `UUID` (preferencialmente UUIDv7 ordenável temporalmente), `TIMESTAMPTZ` (sempre UTC), `NUMERIC(p, s)` ou inteiros em centavos para valores monetários (**jamais `FLOAT`/`DOUBLE` para dinheiro**).
   - Declarar `NOT NULL`, `CHECK` constraints de domínio e `FOREIGN KEY` explícitas.
2. **Estratégia de Indexação**:
   - Em tabelas multi-tenant, `tenant_id` lidera os índices compostos (`CREATE INDEX ON orders (tenant_id, status, created_at DESC)`).
   - Usar índices parciais (`WHERE deleted_at IS NULL` ou `WHERE status = 'pending'`) para filas e registros ativos, e `GIN` com `jsonb_path_ops` apenas quando consulta JSONB for indispensável.
3. **Row-Level Security (RLS) Obrigatório**:
   - Habilitar `ENABLE ROW LEVEL SECURITY` e `FORCE ROW LEVEL SECURITY` em 100% das tabelas com `tenant_id`.
   - Runtime conecta com role `NOBYPASSRLS` e executa `SELECT set_config('app.current_tenant_id', $1, true)` dentro da transação.
4. **Migrations Zero-Downtime (Expand & Contract)**:
   - Nunca renomear/remover coluna em uso direto ou rodar índice pesado sem `CREATE INDEX CONCURRENTLY`.
   - Definir `lock_timeout = '2s'` e `statement_timeout = '30s'` em migrations de produção para não travar a fila de conexões.
   - Sempre atualizar `memory/SCHEMA_SNAPSHOT.sql` após validar nova migration.

## 2. Armadilhas Bloqueadas
- ❌ Queries N+1 em loops da aplicação -> ✅ Usar joins controlados, batch `ANY($1::uuid[])` ou CTEs otimizadas.
- ❌ Paginação com `OFFSET` alto em tabelas grandes -> ✅ Usar paginação por cursor (*keyset pagination*: `WHERE (created_at, id) < ($1, $2)`).
