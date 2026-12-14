CREATE TABLE transaction_flow (
    id VARCHAR(64) PRIMARY KEY,
    profile_id VARCHAR(64) NOT NULL,
    flow_config_id VARCHAR(64) NOT NULL,
    anchor_transaction_id VARCHAR(64) NOT NULL,
    payload JSONB NOT NULL,
    created_at TIMESTAMP NOT NULL,
    last_modified_at TIMESTAMP NOT NULL
);

CREATE INDEX idx_transaction_flow_anchor_config
    ON transaction_flow (anchor_transaction_id, flow_config_id);
