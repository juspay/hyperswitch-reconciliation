ALTER TABLE entry_link
    ALTER COLUMN flow_status DROP NOT NULL,
    ALTER COLUMN flow_data DROP NOT NULL;
