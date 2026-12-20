#!/usr/bin/env bash
# build_template.sh <template_db> : fresh database, the profile configuration, upload the slice,
# wait until transformation has produced every staging entry. Prints upload-to-staging time.
set -u
. "$(dirname "$0")/env.sh"; . "${DATASET:-$(dirname "$0")/dataset.local.sh}"
DB="$1"; LOG="$WORK/$DB.template.log"
(cd "$REPO" && just resurrect "$DB") > "$WORK/$DB.resurrect.log" 2>&1 || { echo "resurrect failed"; exit 1; }
bash "$(dirname "$0")/backend.sh" start "$DB" "$WORK/$DB.backend.log" || exit 1

LOCK="$CONFIGURATOR/configs/$MERCHANT/$PROFILE/lock.local.json"
[ -f "$LOCK" ] && mv "$LOCK" "$LOCK.bak.$(date +%s)"
(cd "$CONFIGURATOR" && set -a && . ./.env && set +a && ./node_modules/.bin/tsx scripts/apply.ts --merchant "$MERCHANT" --profile "$PROFILE" --env local --yes) > "$WORK/$DB.apply.log" 2>&1 || { echo "apply failed"; tail -20 "$WORK/$DB.apply.log"; exit 1; }
python3 -I - "$LOCK" > "$WORK/ingestion_ids.env" <<'PY'
import json, sys
def walk(o):
    if isinstance(o, dict):
        for k, v in o.items():
            if k.startswith("ingestion:") and isinstance(v, dict): print(f"{k.split(':')[1].upper()}={v['id']}")
            else: walk(v)
walk(json.load(open(sys.argv[1]))["entities"])
PY
. "$WORK/ingestion_ids.env"
TOKEN=$(python3 -I "$(dirname "$0")/mint_jwt.py" "$JWT_SECRET" merchant_local pro_local)

T0=$(python3 -c 'import time; print(time.time())')
list_slice_files | while read -r name file; do
  id="${!name}"
  code=$(curl -s -m 1800 -o /dev/null -w "%{http_code}" -X POST "$BASE/ingestions/$id/upload" -H "Authorization: Bearer $TOKEN" -F "file=@$file")
  echo "$code $name $(basename "$file")"
done > "$WORK/$DB.upload.log"
T1=$(python3 -c 'import time; print(time.time())')
echo "uploads returned after $(python3 -c "print(round($T1-$T0,1))")s; http codes: $(cut -d' ' -f1 "$WORK/$DB.upload.log" | sort | uniq -c | tr '\n' ' ')"

LAST=-1; STABLE=0
while true; do
  N=$(psql_db "$DB" "select count(*) from staging_entry")
  BUSY=$(( $(psql_db "$DB" "select count(*) from transformation_history where status in ('pending','processing')") + $(psql_db "$DB" "select count(*) from ingestion_history where status in ('pending','processing')") ))
  if [ "$N" = "$LAST" ] && [ "$BUSY" = "0" ]; then STABLE=$((STABLE+1)); else STABLE=0; fi
  [ "$STABLE" -ge 3 ] && break
  LAST=$N; sleep 2
done
T2=$(python3 -c 'import time; print(time.time())')
echo "upload-to-staging: $(python3 -c "print(round($T2-$T0-6,1))")s for $N staging entries"
bash "$(dirname "$0")/backend.sh" stop
