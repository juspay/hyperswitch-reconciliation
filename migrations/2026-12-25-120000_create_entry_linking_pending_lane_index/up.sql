CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_entry_linking_pending_lane
    ON entry (account_id, created_at)
    WHERE linking_status = 'pending';
