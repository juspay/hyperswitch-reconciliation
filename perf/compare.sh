#!/usr/bin/env bash
# compare.sh <reference_db> <candidate_db> : snapshots both runs and reports every difference.
. "$(dirname "$0")/env.sh"
A="$1"; B="$2"
[ -d "$WORK/$A.snap" ] || bash "$(dirname "$0")/snapshot.sh" "$A" > /dev/null
bash "$(dirname "$0")/snapshot.sh" "$B" > /dev/null
same=1
for f in "$WORK/$A.snap"/*; do
  n=$(basename "$f")
  # SCOPE=recon skips the linking and flow results (for references whose linking did not finish).
  # SCOPE=linking skips only the flow results (for references whose flows did not finish).
  if [ "${SCOPE:-all}" = recon ]; then case "$n" in 06b_*|08_*|09_*|10_*|10b_*) continue;; esac; fi
  if [ "${SCOPE:-all}" = linking ]; then case "$n" in 06b_*|10_*|10b_*) continue;; esac; fi
  # Compared sorted, so a change in database collation or row order is not a difference.
  if cmp -s <(LC_ALL=C sort "$f") <(LC_ALL=C sort "$WORK/$B.snap/$n"); then echo "SAME  $n ($(wc -l < "$f" | tr -d ' ') lines)"
  else same=0; echo "DIFF  $n: $(diff <(LC_ALL=C sort "$f") <(LC_ALL=C sort "$WORK/$B.snap/$n") | grep -c '^[<>]') differing lines"; diff <(LC_ALL=C sort "$f") <(LC_ALL=C sort "$WORK/$B.snap/$n") | head -8 | cut -c1-240; fi
done
[ $same = 1 ] && echo "RESULT: identical outcomes" || echo "RESULT: outcomes differ"
