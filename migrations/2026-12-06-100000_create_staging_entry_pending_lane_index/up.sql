CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_staging_entry_pending_lane
    ON staging_entry (account_id, processing_mode, created_at)
    WHERE status = 'pending';
