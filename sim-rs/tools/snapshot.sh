#!/bin/bash
# snapshot.sh <mcb-builder checkout or extracted tree> <out dir>: the Java source the port follows, laid out as
# port/java expects (mcb/bot, mcb/build, mcb/game, mcb/env, mcb/headless). Then:
#   python3 sim-rs/tools/port.py status <out dir>          # what the new commit changes, member by member, with Rust places
#   python3 sim-rs/tools/port.py finish <out dir> <commit>  # once ported (--force if members are left unmarked)
set -e
M=$1; S=$2
rm -rf "$S"; mkdir -p "$S"/mcb/{bot,build,game,env,headless}
cp "$M"/core/src/mcb/bot/*.java "$S"/mcb/bot/
cp "$M"/core/src/mcb/build/{Judge,Site,StateInfo,Target}.java "$S"/mcb/build/
cp "$M"/core/src/mcb/game/{Client,Oracle}.java "$S"/mcb/game/
cp "$M"/adapter/server/src/mcb/env/{BotPlayer,Env,BotClient,ServerOracle,Depot}.java "$S"/mcb/env/
cp "$M"/adapter/headless/src/mcb/headless/{BuildRun,DetRand}.java "$S"/mcb/headless/
echo "snapshot of $M in $S"
