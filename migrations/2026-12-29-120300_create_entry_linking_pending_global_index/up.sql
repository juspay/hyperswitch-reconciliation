CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_entry_linking_pending_global
    ON entry (created_at)
    WHERE linking_status = 'pending';
