#!/bin/bash
# job.sh <env depot|cap|client|survival> <rung> <cheat,list|-> <seed> <list> <shard i> <of n> [wall s] [xmx]
# One shard: builds i, i+n, ... of the list, ONE ROW PER RUN -> /work/rows/<env>/<rung>/s<seed>.<i>.tsv.
# CLASSES=<dir from build.sh> (required). MCB_DETRAND=1 adds -javaagent:$AGENT (default $CLASSES/detrand.jar).
# survival: one JVM per build (each boots its own world). Rung suffixes -L<n>/-S<n> set loose/scaffold supply.
# MCB_REPLAY=<dir> traces every run (header from the classes' stamp; MCB_REPLAY_ARM etc. pass through).
env=$1; rung=$2; ch=$3; seed=$4; list=$5; i=$6; n=$7; wall=${8:-1800}; xmx=${9:-2500m}
[ "$ch" = "-" ] && ch=""
CL=${CLASSES:?CLASSES not set}
LOOSE=256; SCAFN=64
[[ $rung =~ -L([0-9]+) ]] && LOOSE=${BASH_REMATCH[1]}
[[ $rung =~ -S([0-9]+) ]] && SCAFN=${BASH_REMATCH[1]}
CP=$(/work/src/mcb-sim/harness/mc-classpath.sh)
AG=; [ -n "$MCB_DETRAND" ] && AG="-javaagent:${AGENT:-$CL/detrand.jar}"
d=/work/rows/$env/$rung; mkdir -p $d /work/w/tmp
tag=$env-$rung-s$seed.$i
sub=/work/w/tmp/list-$tag; awk -v i=$i -v n=$n 'NF && !/^#/ && (NR-1)%n==i {print $1}' $list > $sub
out=$d/s$seed.$i.tsv
[ -n "$MCB_REPLAY" ] && mkdir -p "$MCB_REPLAY"
MB=; [ "$env" = survival ] && MB=-DmaxBuilds=1
cd /work/w
fails=0
while :; do
  MCB_WORK=/work/w MCB_CHEAT="$ch" MCB_SEED=$seed java -Xmx$xmx -XX:+UseSerialGC $AG $MB -Dloose=$LOOSE -Dscaf=$SCAFN -cp "$CL:$CP" mcb.ladder.Ladder $env $sub $out $rung $wall > /dev/null 2> /work/w/tmp/err-$tag.log
  rc=$?
  [ $rc = 3 ] && { rc=0; break; }
  if [ $rc = 0 ]; then [ -z "$MB" ] && break; continue; fi
  fails=$((fails+1)); [ $fails -ge 6 ] && break
done
if [ $rc != 0 ]; then tail -200 /work/w/tmp/err-$tag.log | gzip > $d/s$seed.$i.fail.gz; fi
rm -f /work/w/tmp/err-$tag.log $sub
# only universes whose JVM is gone: "rm -rf universe-*" deleted the world directories of every other running JVM on the box
# whenever one job ended (a server that later re-read a saved chunk generated it again: non-repeating survival rows)
# names: universe-<pid>, universe-<pid>-<build>, universe-<pid>-s<shard>: keep it while ANY number in the name is a live pid
for u in /work/w/tmp/universe-*; do [ -e "$u" ] || continue; live=; for p in $(echo "${u##*/}" | tr -c '0-9\n' ' '); do kill -0 "$p" 2>/dev/null && live=1; done; [ -n "$live" ] || rm -rf "$u"; done
exit $rc
