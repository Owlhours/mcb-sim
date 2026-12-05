#!/bin/bash
# simq.sh QUEUE [P]: runs mcsim over a queue file of lines "rev list site out.tsv" (site = x,z or -), P at a time (default 2).
# Rows that exist already in out.tsv are not run again (mcsim appends; a list is restartable).
Q=$1; P=${2:-2}
M=${MCSIM:-/work/target/release/mcsim}
grep -v '^#' "$Q" | xargs -P "$P" -L 1 bash -c 'rev=$0; list=$1; site=$2; out=$3; if [ "$site" = "-" ]; then unset MCB_SITE; else export MCB_SITE=$site; fi; MCB_WORK=${MCB_WORK:-/work/sim/work} '"$M"' run "$list" "$out" --rev "$rev" > /dev/null 2> "$out.log"'
