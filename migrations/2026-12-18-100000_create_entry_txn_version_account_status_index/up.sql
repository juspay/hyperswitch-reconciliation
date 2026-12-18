-- Lets the many_single append path find the first pending source entry and the expected entry of a
-- transaction version without reading every entry of the group.
CREATE INDEX IF NOT EXISTS idx_entry_txn_version_account_status
    ON entry (logical_transaction_id, transaction_version, account_id, status, effective_at, id);
