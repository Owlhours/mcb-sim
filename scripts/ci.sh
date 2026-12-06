#!/usr/bin/env bash
# The CI's steps (.github/workflows/ci.yml runs them one by one; run them by hand the same way). Nothing private:
# the inputs are MCB Builder's generated gate builds and the Java rows recorded for them in ci/rows/gate-26.2.tsv.
#
#   scripts/ci.sh build      build mcsim, fastsim and fastsim's copy of mcsim (cargo, release)
#   scripts/ci.sh java       the Java side, from the vanilla 26.2 server jar (downloaded and SHA-1 checked by
#                            harness/build.sh into harness/.deps/, never committed) and the MCB Builder commit named in
#                            the rows file: harness build, the state tables (work/reference), the gate builds exported
#                            as .mcb files (work/ci/corpus)
#   scripts/ci.sh unit       cargo test in sim-rs/sim and fastsim/mcsim-ref (two tests read the state tables: needs `java`)
#   scripts/ci.sh checks     the rule scenario checks: selfcheck, place_check, basic_check, redstone_check, fluid_check,
#                            ref_check (needs `java`); known failures in ci/known-failures.txt
#   scripts/ci.sh mcsim      mcsim on every gate build; each row must equal the recorded Java row (needs `java`)
#   scripts/ci.sh fastsim    fastsim on every gate build: a row for each, verdicts agreeing with Java at least
#                            FASTSIM_MIN_VERDICTS times (needs `java`)
#   scripts/ci.sh all        all of the above, in this order
#   scripts/ci.sh record     re-record ci/rows/gate-26.2.tsv with the Java bot (after `java`; to follow a new bot commit:
#                            edit the "# bot" line of the rows file, run `java` then `record`, commit both)
#
# Env: J (parallel runs, default: cores, at most 4), MCB_BUILDER (an MCB Builder checkout to use instead of the
# pinned commit's source archive; its commit should be the one the rows file names).
# Needs: bash, curl, sha1sum, unzip (or a JDK's jar), python3, a JDK 25, Rust (cargo) 1.93+.
set -euo pipefail
cd "$(dirname "$0")/.."
R=$PWD
ROWS=$R/ci/rows/gate-26.2.tsv
FASTSIM_MIN_VERDICTS=${FASTSIM_MIN_VERDICTS:-31}
W=$R/work/ci
export MCB_WORK=$R/work
J=${J:-$(nproc 2>/dev/null || echo 2)}; [ "$J" -gt 4 ] && J=4
unset CARGO_TARGET_DIR   # (the scripts read the binaries from each crate's own target/)
BOT=$(awk '$1 == "#" && $2 == "bot" {print $3; exit}' "$ROWS")
[ -n "$BOT" ] || { echo "no '# bot <commit>' line in $ROWS" >&2; exit 1; }
MCSIM=$R/sim-rs/sim/target/release

bot_source() {   # the MCB Builder source of the rows' commit: $MCB_BUILDER, else its source archive from GitHub
    if [ -n "${MCB_BUILDER:-}" ]; then
        have=$(git -C "$MCB_BUILDER" rev-parse HEAD 2>/dev/null || echo unknown)
        [ "$have" = "$BOT" ] || echo "note: MCB_BUILDER is at $have, the rows were recorded at $BOT" >&2
        echo "$MCB_BUILDER"; return
    fi
    local d=$R/harness/.deps/mcb-builder-$BOT
    if [ ! -d "$d/core/src/mcb" ]; then
        echo "downloading MCB Builder $BOT" >&2
        rm -rf "$d.part"; mkdir -p "$d.part"
        curl -fsSL "https://codeload.github.com/Owlhours/mcb-builder/tar.gz/$BOT" | tar -xz -C "$d.part" --strip-components=1
        mv "$d.part" "$d"
    fi
    echo "$d"
}
classpath() { echo "$R/harness/build/ci-classes:$(harness/mc-classpath.sh)"; }

step_build() {
    (cd sim-rs/sim && cargo build --release --locked)
    (cd fastsim && cargo build --release --locked)
    (cd fastsim/mcsim-ref && cargo build --release --locked --bins)
}

step_unit() {
    (cd sim-rs/sim && cargo test --release --locked)
    (cd fastsim/mcsim-ref && cargo test --release --locked)
}

step_java() {
    local mb; mb=$(bot_source)
    MCB_BUILDER=$mb MCB_OUT=build/ci-classes harness/build.sh
    local cp; cp=$(classpath)
    rm -rf "$W"; mkdir -p "$W" "$MCB_WORK/reference/mc"
    # the state tables mcsim reads (MCB_CLASSES: the classes just built)
    MCB_CLASSES=$R/harness/build/ci-classes harness/run.sh tables > "$W/tables.log" 2>&1 || { tail -20 "$W/tables.log"; exit 1; }
    mkdir -p "$MCB_WORK/tmp/extra"
    gunzip -c "$MCB_WORK/reference/java-extra/placement-tables.bin.gz" > "$MCB_WORK/tmp/extra/tables.bin"
    gunzip -c "$MCB_WORK/reference/java-extra/floats.bin.gz" > "$MCB_WORK/tmp/extra/floats.bin"
    (cd "$W" && java -cp "$cp" mcb.headless.Gate export "$W/corpus" 2> "$W/export.log" | grep -v '^\[' > "$W/names.tsv")
    cut -f2 "$W/names.tsv" > "$W/gate.list"
    echo "java: tables $(wc -l < "$MCB_WORK/reference/mc/states.tsv") states; $(wc -l < "$W/names.tsv") gate builds exported (bot $BOT)"
    [ -s "$W/names.tsv" ] || { tail -20 "$W/export.log"; exit 1; }
}

known() { { grep -v '^#' ci/known-failures.txt || true; } | sed -n "s/^$1: //p"; }   # the listed FAIL lines of binary $1
step_checks() {
    local fail=0 out=$W/checks; mkdir -p "$out"
    "$MCSIM/mcsim" selfcheck > "$out/selfcheck.txt" 2>&1 || fail=1
    grep -q 'sturdyTop differences: 0$' "$out/selfcheck.txt" || { echo "selfcheck:"; cat "$out/selfcheck.txt"; fail=1; }
    echo "selfcheck: $(tail -1 "$out/selfcheck.txt")"
    for b in place_check redstone_check fluid_check basic_check; do
        local rc=0; "$MCSIM/$b" > "$out/$b.txt" 2>&1 || rc=$?
        # FAIL lines that ci/known-failures.txt does not list fail the step; a listed one that passes again is reported
        local unknown; unknown=$(grep '^FAIL' "$out/$b.txt" | grep -vxF -f <(known "$b") || true)
        if [ -n "$unknown" ]; then echo "$b: new failures:"; echo "$unknown"; fail=1
        elif [ "$rc" -ne 0 ] && ! grep -q '^FAIL' "$out/$b.txt"; then echo "$b: exit $rc"; tail -5 "$out/$b.txt"; fail=1; fi
        known "$b" | while IFS= read -r k; do
            [ -n "$k" ] || continue
            grep -qxF "$k" "$out/$b.txt" || echo "$b: known failure no longer fails (remove it from ci/known-failures.txt): $k"
        done
        echo "$b: $(grep -E 'passed|PASS|done in|no panic' "$out/$b.txt" | tail -1)"
    done
    # ref_check prints its differences from the Java dumps; only these three random-age items may differ
    "$MCSIM/ref_check" > "$out/ref_check.txt" 2>&1 || { tail -5 "$out/ref_check.txt"; fail=1; }
    local items; items=$(sed -n 's/^ *[0-9][0-9]* \([a-z_]*\): e\.g\. .*/\1/p' "$out/ref_check.txt" | sort | tr '\n' ' ')
    [ "$items" = "glow_berries twisting_vines weeping_vines " ] || [ -z "$items" ] || { echo "ref_check: placement tables differ for: $items"; fail=1; }
    grep -q '^floats: 0 blocks differ' "$out/ref_check.txt" || { echo "ref_check: floats differ"; fail=1; }
    grep -q '^states-extra: .* all agree' "$out/ref_check.txt" || { echo "ref_check: states-extra differ"; fail=1; }
    echo "ref_check: $(head -1 "$out/ref_check.txt") (random ages: $items)"
    return $fail
}

step_mcsim() {
    rm -f "$W"/*.row "$W"/*.log
    cut -f2 "$W/names.tsv" | xargs -P "$J" -I{} sh -c "MCSIM_CORPUS=$W/corpus $MCSIM/mcsim run {} > $W/{}.row 2> $W/{}.log"
    python3 -I scripts/ci-rowcmp.py exact "$W/names.tsv" "$W" "$ROWS"
}

step_fastsim() {
    MCSIM_CORPUS=$W/corpus fastsim/prep.sh "$W/gate.list" "$W/gate.fsb"
    MCSIM_CORPUS=$W/corpus fastsim/target/release/fastsim run "$W/gate.fsb" > "$W/fastsim.tsv"
    python3 -I scripts/ci-rowcmp.py agree "$W/names.tsv" "$W/fastsim.tsv" "$ROWS" "$FASTSIM_MIN_VERDICTS"
}

step_record() {
    local cp; cp=$(classpath) n=$W/rec; rm -rf "$n"; mkdir -p "$n"
    cut -f1 "$W/names.tsv" > "$n/names"
    for i in $(seq 0 $((J - 1))); do awk -v i="$i" -v j="$J" 'NR % j == i' "$n/names" > "$n/share$i"; done
    for i in $(seq 0 $((J - 1))); do
        ( mkdir -p "$n/w$i" && cd "$n/w$i" && java ${JAVA_OPTS:--Xmx2g -XX:+UseSerialGC} -Djava.io.tmpdir="$PWD" -cp "$cp" \
            mcb.headless.Gate run $(cat "../share$i") > out.txt 2> err.txt ) &
    done
    wait
    cat "$n"/w*/out.txt | awk -F'\t' 'NF == 16 && $1 != "name"' | sort > "$n/rows.tsv"
    [ "$(wc -l < "$n/rows.tsv")" -eq "$(wc -l < "$n/names")" ] || { echo "record: rows missing (see $n/w*/err.txt)"; exit 1; }
    { grep '^#' "$ROWS"; cat "$n/rows.tsv"; } > "$ROWS.new" && mv "$ROWS.new" "$ROWS"
    echo "record: $(wc -l < "$n/rows.tsv") Java rows in ${ROWS#"$R"/} (bot $BOT)"
}

case "${1:-}" in
    build|unit|java|checks|mcsim|fastsim|record) "step_$1" ;;
    all) for s in build java unit checks mcsim fastsim; do echo "== $s"; "step_$s"; done ;;
    *) sed -n '2,22p' "$0"; exit 2 ;;
esac
