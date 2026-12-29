CREATE INDEX CONCURRENTLY IF NOT EXISTS idx_entry_link_flow_pending_lane
    ON entry_link (profile_id, created_at)
    WHERE flow_status = 'pending';
