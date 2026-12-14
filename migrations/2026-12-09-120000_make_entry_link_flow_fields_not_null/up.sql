ALTER TABLE entry_link
    ALTER COLUMN flow_status SET NOT NULL,
    ALTER COLUMN flow_data SET NOT NULL;
