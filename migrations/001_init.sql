CREATE TABLE providers (
    id TEXT PRIMARY KEY,
    name TEXT NOT NULL,
    model TEXT NOT NULL,
    base_url TEXT NOT NULL,
    sort_order INT NOT NULL
);

CREATE TABLE settings (
    id SMALLINT PRIMARY KEY DEFAULT 1 CHECK (id = 1),
    deepseek_api_key TEXT,
    gemini_api_key TEXT,
    llama_base_url TEXT NOT NULL DEFAULT 'http://127.0.0.1:8080/v1',
    llama_model TEXT,
    default_provider TEXT NOT NULL DEFAULT 'deepseek',
    updated_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE TABLE generations (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    titulo TEXT NOT NULL,
    contexto TEXT NOT NULL,
    idioma TEXT NOT NULL DEFAULT 'pt-BR',
    tom TEXT,
    segmentos_esperados INT,
    provider_id TEXT NOT NULL REFERENCES providers (id),
    model_used TEXT,
    status TEXT NOT NULL DEFAULT 'pending',
    phase TEXT,
    resumo_analise TEXT,
    ordem_uso TEXT,
    checkpoint TEXT,
    score_qualidade DOUBLE PRECISION,
    tokens_input INT NOT NULL DEFAULT 0,
    tokens_output INT NOT NULL DEFAULT 0,
    error TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    finished_at TIMESTAMPTZ,
    CONSTRAINT generations_status_chk CHECK (status IN ('pending', 'processing', 'done', 'failed'))
);

CREATE TABLE segments (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    generation_id UUID NOT NULL REFERENCES generations (id) ON DELETE CASCADE,
    ordem INT NOT NULL,
    nome TEXT NOT NULL,
    emoji TEXT,
    justificativa TEXT,
    prompt_md TEXT NOT NULL,
    score DOUBLE PRECISION,
    score_detail JSONB,
    feedback SMALLINT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    CONSTRAINT segments_feedback_chk CHECK (feedback IS NULL OR feedback IN (-1, 0, 1))
);

CREATE TABLE refinements (
    id UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    segment_id UUID NOT NULL REFERENCES segments (id) ON DELETE CASCADE,
    instruction TEXT NOT NULL,
    prompt_md_before TEXT,
    prompt_md_after TEXT,
    interpretacao TEXT,
    conflitos TEXT,
    changelog TEXT,
    created_at TIMESTAMPTZ NOT NULL DEFAULT now()
);

CREATE INDEX generations_created_at_idx ON generations (created_at DESC);
CREATE INDEX segments_generation_idx ON segments (generation_id, ordem);

INSERT INTO providers (id, name, model, base_url, sort_order) VALUES
    ('deepseek', 'DeepSeek', 'deepseek-flash', 'https://api.deepseek.com', 1),
    ('gemini', 'Gemini', 'gemini-3.8-flash', 'https://generativelanguage.googleapis.com', 2),
    ('llama', 'Llama.cpp', 'local', 'http://127.0.0.1:8080/v1', 3);

INSERT INTO settings (id) VALUES (1);
