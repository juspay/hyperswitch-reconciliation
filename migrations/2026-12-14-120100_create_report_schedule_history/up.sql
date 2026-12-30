CREATE TABLE report_schedule_history (
    id VARCHAR(64) PRIMARY KEY,
    report_schedule_history_id VARCHAR(64) NOT NULL,
    report_schedule_id VARCHAR(64) NOT NULL,
    profile_id VARCHAR(64) NOT NULL,
    status VARCHAR(64) NOT NULL,
    scheduler_execution_id VARCHAR(64) NOT NULL,
    data JSONB NOT NULL,
    version INT4 NOT NULL,
    discarded_at TIMESTAMP,
    discarded_status VARCHAR(64),
    created_at TIMESTAMP NOT NULL,
    last_modified_at TIMESTAMP NOT NULL
);
