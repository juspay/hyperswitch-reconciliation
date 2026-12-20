#!/usr/bin/env bash
# run.sh <template_db> <run_db> [label] : copies the template, then drains the recon processor,
# the linking processor and the flow processor one after another, timing each phase.
set -u
. "$(dirname "$0")/env.sh"
TPL="$1"; DB="$2"; LABEL="${3:-$DB}"; OUT="$WORK/$DB.run.log"; : > "$OUT"
say() { echo "$*" | tee -a "$OUT"; }
now() { python3 -c 'import time; print(f"{time.time():.3f}")'; }
psql -h localhost -U postgres -d postgres -q -c "DROP DATABASE IF EXISTS $DB" -c "CREATE DATABASE $DB TEMPLATE $TPL" || exit 1
for f in ${EXTRA_SQL:-}; do psql -h localhost -U postgres -d "$DB" -q -v ON_ERROR_STOP=1 -f "$(dirname "$0")/sql/$f" || exit 1; done
rm -f "$WORK/$DB.probe" "$WORK/$DB.probe.samples"
if [ "${PROBE:-0}" = 1 ]; then export PERF_PROBE_FILE="$WORK/$DB.probe"; else unset PERF_PROBE_FILE; fi
bash "$(dirname "$0")/backend.sh" start "$DB" "$WORK/$DB.backend.log" || exit 1
ADMIN="Authorization: admin-api-key=$ADMIN_KEY"
stats() { psql_db "$DB" "select xact_commit, tup_inserted, tup_updated, tup_fetched from pg_stat_database where datname='$DB'"; }
cpu_seconds() {  # cumulative CPU seconds of the given pids
  [ -z "$*" ] && { echo 0; return; }
  ps -o time= -p "$(echo $* | tr ' ' ',')" | awk '{n=split($1,a,":"); s=0; for(i=1;i<=n;i++) s=s*60+a[i]; t+=s} END {printf "%.1f", t}'
}
cpu() { echo "app_cpu=$(cpu_seconds $(cat "$WORK/backend.pid")) pg_cpu=$(cpu_seconds $(psql_db "$DB" "select pid from pg_stat_activity where datname='$DB' and pid<>pg_backend_pid()"))"; }

drain() {  # <phase> <status path> <pending sql>
  local phase="$1" path="$2" sql="$3" start pending last=-1 stall=0 t0 t1 s0 tlast
  start=$(psql_db "$DB" "$sql"); s0=$(stats); t0=$(now); tlast=$t0
  curl -s -o /dev/null -X POST "$BASE$path" -H "$ADMIN" -H "Content-Type: application/json" -d '{"status":"running"}'
  while true; do
    sleep 1; pending=$(psql_db "$DB" "$sql")
    [ "$pending" = "0" ] && break
    if [ "$pending" = "$last" ]; then stall=$((stall+1)); else stall=0; tlast=$(now); fi
    [ "$stall" -ge "${STALL_SECONDS:-420}" ] && { say "$phase STALLED at pending=$pending"; break; }
    limit_var="MAX_SECONDS_$phase"; limit="${!limit_var:-0}"
    if [ "$limit" != 0 ] && [ "$(python3 -c "print(int($(now)-$t0 >= $limit))")" = 1 ]; then
      say "$phase TIMEBOXED after ${limit}s: pending $start -> $pending"; break
    fi
    last=$pending
    [ $(( ${SECONDS} % 60 )) = 0 ] && echo "  $phase pending=$pending t=$(python3 -c "print(round($(now)-$t0))")s" >> "$OUT"
  done
  t1=$(now)
  curl -s -o /dev/null -X POST "$BASE$path" -H "$ADMIN" -H "Content-Type: application/json" -d '{"status":"stopped"}'
  say "PHASE $phase items=$start left=$pending seconds=$(python3 -c "print(round($t1-$t0,1))") active_seconds=$(python3 -c "print(round($tlast-$t0,1))") stats_before=$s0 stats_after=$(stats) $(cpu)"
}

say "RUN $LABEL db=$DB probe=${PROBE:-0} extra_sql=${EXTRA_SQL:-none} bin=$BIN commit=$(cd "$REPO" && git rev-parse --short HEAD) started=$(date '+%F %T')"
T0=$(now)
drain recon /recon_engine/processor/status "select count(*) from staging_entry where status='pending'"
drain linking /linking_processor/status "select count(*) from entry where linking_status='pending'"
drain flows /flow_processor/status "select count(*) from entry_link where flow_status='pending'"
say "TOTAL seconds=$(python3 -c "print(round($(now)-$T0,1))")"
sleep 2; bash "$(dirname "$0")/backend.sh" stop
