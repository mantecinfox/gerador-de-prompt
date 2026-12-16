-- 004: Define Llama.cpp como provedor padrão, adiciona motor de regras/skills e suporte a regras globais.

UPDATE providers SET sort_order = 1, base_url = 'http://127.0.0.1:8081/v1' WHERE id = 'llama';
UPDATE providers SET sort_order = 2 WHERE id = 'gemini';
UPDATE providers SET sort_order = 3 WHERE id = 'deepseek';

ALTER TABLE settings ALTER COLUMN default_provider SET DEFAULT 'llama';
ALTER TABLE settings ADD COLUMN IF NOT EXISTS custom_rules TEXT NOT NULL DEFAULT '';
ALTER TABLE settings ADD COLUMN IF NOT EXISTS strict_rules BOOLEAN NOT NULL DEFAULT true;

UPDATE settings SET default_provider = 'llama' WHERE id = 1;

ALTER TABLE generations ADD COLUMN IF NOT EXISTS skill_id TEXT NOT NULL DEFAULT 'auto';
ALTER TABLE generations ADD COLUMN IF NOT EXISTS target_profile TEXT NOT NULL DEFAULT 'universal';
ALTER TABLE generations ADD COLUMN IF NOT EXISTS custom_rules TEXT;
ALTER TABLE generations ADD COLUMN IF NOT EXISTS rules_report JSONB;
