#!/usr/bin/env bash
# reaches: managed/* tools/gates/*
# The owned-piece list is keyed by record INDEX, so a second link of one index rings it and every walk over it
# then runs forever on the game thread. One file owns the three columns: SceneDb.Pieces.cs links, unlinks and
# walks them with a cap, a ring check and one owner per piece. A raw read or write anywhere else is a walk
# nothing bounds, or an owner column that stops agreeing with the lists it answers for. SceneOracle.tsv is recorded data:
# it names every column of the database, and nothing reads a link through it.
cd "$(dirname "$0")/../.." || exit 2
hits=$(git -c color.grep=never grep --untracked -nIE 'ObjSeamAppend(Head|Next|Owner)' -- managed \
  ':!managed/Alloy/Db/SceneDb.Pieces.cs' ':!managed/Alloy/Db/SceneDb.Pieces.SelfCheck.cs' \
  ':!managed/Alloy/Golden/Fixtures/SceneOracle.tsv' \
  | grep -vE ':[0-9]+: *///?' || true)
[ -z "$hits" ] && exit 0
echo "$hits" >&2
echo "!! piece-links: a raw owned-piece link outside SceneDb.Pieces.cs (above); walk it with SceneDb.Pieces," >&2
echo "   write it with SceneDb.PieceLink/PieceUnlink/PieceDropAll/PieceForget" >&2
exit 1
