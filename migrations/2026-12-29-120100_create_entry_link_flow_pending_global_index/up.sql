CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_entry_link_flow_pending_global
    ON entry_link (created_at)
    WHERE flow_status = 'pending';
