CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_staging_entry_pending_global
    ON staging_entry (created_at)
    WHERE status = 'pending';
