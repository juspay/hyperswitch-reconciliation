CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_entry_link_flow_pending
    ON entry_link (created_at, id)
    WHERE flow_status = 'pending';
