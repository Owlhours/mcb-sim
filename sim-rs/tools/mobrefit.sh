#!/bin/bash
# mobrefit.sh [OUT.tsv] [mobfit options...]: refits the mob model in one command from every mobs-on Java trace there is
# (x-j0b-mobson, c0, c1, any /work/tr/c*/ and /work/tr/n*/ campaign; extraction is incremental: traces already in the facts file
# are skipped). Default OUT: sim-rs/data/mobs.tsv (the simulator's compiled-in default path; MCSIM_MOBS_PARAMS
# points mcsim at another file). Examples:
#   sim-rs/tools/mobrefit.sh                                   # all data -> sim-rs/data/mobs.tsv
#   sim-rs/tools/mobrefit.sh /tmp/m04.tsv --seeds 0-4          # held-out fit on seeds 0..4
#   sim-rs/tools/mobrefit.sh /tmp/c1.tsv --only '*__s*' --sleep 1   # one arm only
set -e
here=$(cd "$(dirname "$0")" && pwd)
out=${1:-$here/../data/mobs.tsv}; shift || true
# (facts with reach: mobex.py since the reach cells; an older facts file lacks them, so a new default path)
facts=${MOB_FACTS:-/work/w/mobfacts/reach.jsonl}
shopt -s nullglob
mkdir -p "$(dirname "$facts")"
python3 "$here/mobex.py" "$facts" /work/tr/x-j0b-mobson/*.mcbt /work/tr/c[0-9]*/*.mcbt /work/tr/n[0-9]*/*.mcbt /work/tr/r2n*/*.mcbt 2>&1 | tail -1
python3 "$here/mobfit.py" "$facts" --out "$out" "$@"
