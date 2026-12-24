CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_entry_linking_pending
    ON entry (created_at, id)
    WHERE linking_status = 'pending';
