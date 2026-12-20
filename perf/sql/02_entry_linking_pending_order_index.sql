-- The linking processor takes the oldest pending entry (ORDER BY created_at, id LIMIT 1). The
-- existing partial index covers only linking_status, so every poll sorted all pending entries.
-- Same shape as idx_staging_entry_pending from #78.
CREATE INDEX IF NOT EXISTS idx_entry_linking_pending_order
    ON entry (created_at, id) WHERE linking_status = 'pending';
