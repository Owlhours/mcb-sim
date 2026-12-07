#!/bin/bash
# build.sh [checkout]  (default /work/src/mcb-builder): compiles that bot checkout + the harness + the ladder runner into
# /work/bin/classes-<short sha>-<dirty hash>-<ladder hash> (atomic, reused), with mcb-build.properties (trace header
# stamp: bot.commit full sha, bot.branch, bot.dirty, bot.build, harness.commit) and detrand.jar from that checkout.
set -e
B=$(cd "${1:-/work/src/mcb-builder}" && pwd)
HS=/work/src/mcb-sim/harness
sha=$(git -C "$B" rev-parse HEAD); short=${sha:0:7}
dh=$( (git -C "$B" diff HEAD; git -C "$B" ls-files -o --exclude-standard -z | sort -z | (cd "$B" && xargs -0 -r cat)) | sha1sum | cut -c1-8)
lh=$(cat /work/ladder/src/mcb/ladder/*.java | sha1sum | cut -c1-6)
OUT=/work/bin/classes-$short-$dh-$lh
if [ ! -f $OUT/.ok ]; then
  T=$OUT.tmp$$; rm -rf $T
  (cd $HS && MCB_BUILDER="$B" MCB_OUT=$T ./build.sh >/dev/null 2>$T.err) || { cat $T.err >&2; exit 1; }
  CP=$($HS/mc-classpath.sh)
  SRC=$(find /work/ladder/src -name '*.java'); [ -f "$B/adapter/headless/src/mcb/headless/SurvivalRun.java" ] || SRC=$(echo "$SRC" | grep -v LadderSurv)
  javac -nowarn -proc:none -cp "$T:$CP" -d $T $SRC 2>$T.err || { cat $T.err >&2; exit 1; }
  dirty=no; [ "$dh" = "$(printf '' | sha1sum | cut -c1-8)" ] || dirty=yes
  { echo "bot.commit=$sha"; echo "bot.branch=$(git -C "$B" rev-parse --abbrev-ref HEAD)"; echo "bot.dirty=$dirty"; echo "bot.build=$OUT"
    echo "harness.commit=$(git -C $HS rev-parse HEAD)"; echo "run.box=experiment-int3"; } > $T/mcb-build.properties
  [ -f "$B/adapter/detrand/build.sh" ] && "$B/adapter/detrand/build.sh" "$CP" $T/detrand.jar >/dev/null
  rm -f $T.err; touch $T/.ok; rm -rf $OUT; mv $T $OUT
fi
echo $OUT
