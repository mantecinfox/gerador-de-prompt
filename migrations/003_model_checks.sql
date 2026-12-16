ALTER TABLE generations ADD COLUMN IF NOT EXISTS progress TEXT;

CREATE TABLE IF NOT EXISTS model_checks (
    provider_id TEXT NOT NULL,
    model_id TEXT NOT NULL,
    ready BOOLEAN NOT NULL,
    latency_ms INT,
    detail TEXT NOT NULL,
    tested_at TIMESTAMPTZ NOT NULL DEFAULT now(),
    PRIMARY KEY (provider_id, model_id)
);
