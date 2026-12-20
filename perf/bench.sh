#!/usr/bin/env bash
# bench.sh <label> [binary] [reference_db] : one benchmark run from the template, then the outcome
# comparison against the reference run and the per-unit cost model.
set -u
. "$(dirname "$0")/env.sh"
LABEL="$1"; export BIN="${2:-$BIN}"; REF="${3:-recon_perf_ref}"
DB="recon_perf_run_$(echo "$LABEL" | tr -c 'a-zA-Z0-9\n' '_' | tr 'A-Z' 'a-z')"
free_gib=$(df -g /System/Volumes/Data | awk 'NR==2 {print $4}')
[ "$free_gib" -lt 6 ] && { echo "only ${free_gib} GiB free; refusing to start" >&2; exit 1; }
bash "$(dirname "$0")/run.sh" recon_perf_tpl "$DB" "$LABEL"
echo "--- outcome vs $REF"
bash "$(dirname "$0")/compare.sh" "$REF" "$DB" | tee "$WORK/$DB.compare.log"
if grep -q "PHASE flows .* left=0 " "$WORK/$DB.run.log"; then
  python3 "$(dirname "$0")/check_flows.py" "$DB" | tee -a "$WORK/$DB.compare.log"
fi
echo "--- cost model"
{ python3 "$(dirname "$0")/per_entry.py" db "$DB"
  [ -s "$WORK/$DB.probe.samples" ] && python3 "$(dirname "$0")/per_entry.py" samples "$WORK/$DB.probe.samples"
} > "$WORK/$DB.model.txt"
head -30 "$WORK/$DB.model.txt"
if [ "${KEEP_DB:-0}" != 1 ]; then psql -h localhost -U postgres -d postgres -q -c "DROP DATABASE IF EXISTS $DB"; echo "dropped $DB"; fi
