CREATE TABLE report_schedule (
    id VARCHAR(64) PRIMARY KEY,
    merchant_id VARCHAR(64) NOT NULL,
    profile_id VARCHAR(64) NOT NULL,
    config_id VARCHAR(64) NOT NULL,
    scheduler_job_id VARCHAR(64) NOT NULL,
    schedule_data JSONB NOT NULL,
    is_active BOOLEAN NOT NULL,
    created_at TIMESTAMP NOT NULL,
    last_modified_at TIMESTAMP NOT NULL
);

CREATE INDEX idx_report_schedule_profile_id
    ON report_schedule (profile_id);
