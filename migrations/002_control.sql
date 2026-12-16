ALTER TABLE generations DROP CONSTRAINT IF EXISTS generations_status_chk;
ALTER TABLE generations ADD CONSTRAINT generations_status_chk
    CHECK (status IN ('pending', 'processing', 'paused', 'cancelled', 'done', 'failed'));

ALTER TABLE generations ADD COLUMN IF NOT EXISTS requested_model TEXT;
