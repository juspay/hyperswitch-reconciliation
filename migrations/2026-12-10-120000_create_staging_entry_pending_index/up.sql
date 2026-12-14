CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_staging_entry_pending
    ON staging_entry (created_at, id)
    WHERE status = 'pending';
