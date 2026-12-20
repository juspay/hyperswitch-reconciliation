#!/usr/bin/env bash
# backend.sh start <dbname> <logfile> | stop : runs the release binary against a database.
. "$(dirname "$0")/env.sh"
case "$1" in
  start)
    CFG=$(bash "$(dirname "$0")/make_config.sh" "$2")
    cd "$REPO" || exit 1
    if curl -s -m 2 -o /dev/null $BASE/health; then echo "port $PORT already serving; refusing to start" >&2; exit 1; fi
    nohup "$BIN" -f "$CFG" > "$3" 2>&1 &
    echo $! > "$WORK/backend.pid"
    for i in $(seq 1 60); do kill -0 "$(cat "$WORK/backend.pid")" 2>/dev/null || { echo "backend exited" >&2; exit 1; }; [ "$(curl -s -m 2 -o /dev/null -w '%{http_code}' $BASE/health)" = "200" ] && exit 0; sleep 1; done
    echo "backend did not become healthy" >&2; exit 1 ;;
  stop)
    [ -f "$WORK/backend.pid" ] && kill "$(cat "$WORK/backend.pid")" 2>/dev/null
    for i in $(seq 1 20); do kill -0 "$(cat "$WORK/backend.pid")" 2>/dev/null || break; sleep 0.5; done
    rm -f "$WORK/backend.pid" ;;
esac
