CREATE TABLE flow_config (
    id VARCHAR(64) PRIMARY KEY,
    profile_id VARCHAR(64) NOT NULL,
    name VARCHAR(255) NOT NULL,
    description TEXT NOT NULL,
    anchor_rule_id VARCHAR(64) NOT NULL,
    config_data JSONB NOT NULL,
    is_active BOOLEAN NOT NULL,
    created_at TIMESTAMP NOT NULL,
    last_modified_at TIMESTAMP NOT NULL
);

CREATE INDEX idx_flow_config_profile_id
    ON flow_config (profile_id);
