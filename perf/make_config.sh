#!/usr/bin/env bash
# make_config.sh <dbname> : writes $WORK/<dbname>.toml from config/test.toml pointed at <dbname>.
. "$(dirname "$0")/env.sh"
DB="$1"; OUT="$WORK/$DB.toml"; STORE="$WORK/storage"
sed -e "s/^dbname = .*/dbname = \"$DB\"/" \
    -e "s/^port = 0/port = $PORT/" \
    -e "s/^log_level = .*/log_level = \"${LOG_LEVEL:-INFO}\"/" \
    -e "s#\"./test-storage/sftp-ingestion\"#\"$STORE/sftp-ingestion\"#" \
    -e "s#\"./test-storage\"#\"$STORE\"#" \
    "$REPO/config/test.toml" > "$OUT"
echo "$OUT"
