"""Compare unchanged token positions after a six-seat interaction-lab targeting run.

Only reads the disposable lab's private storage. No client receives native
references. Run via SPELLWAKE_TEST_LAB_PROJECT in verify-commander-targeting.mjs.
"""

import argparse
import hashlib
import json
import re
import subprocess
import tarfile
from uuid import UUID


def live_cuts(project, game, context, positions):
    if not re.fullmatch(r"spellwake-audit-[a-f0-9]{8,24}", project):
        raise ValueError("Only isolated interaction labs are supported")
    root = f"stub/stub/native-game-artifacts/native-artifact-v1/{game}/{context}/view"
    command = [
        "docker", "exec", "supabase_storage_" + project,
        "tar", "cf", "-", "-C", "/mnt", root,
    ]
    views = {position: {} for position in positions}
    # Read the archive as a stream without extracting any private files to disk.
    with subprocess.Popen(command, stdout=subprocess.PIPE) as proc:
        with tarfile.open(fileobj=proc.stdout, mode="r|") as archive:
            for item in archive:
                if not item.isfile() or ".json/" not in item.name:
                    continue
                if item.size > 16 * 1024 * 1024:
                    raise ValueError("Unexpectedly large test frame")
                data = archive.extractfile(item).read()
                assert hashlib.sha256(data).hexdigest() == item.name.split("/")[-2][:-5]
                view = json.loads(data)
                if view["disclosure"] != "live":
                    continue
                snapshot = view["snapshot"]
                position = int(snapshot["throughEventSequence"])
                if position not in views:
                    continue
                assert UUID(snapshot["basis"]["gameId"]) == game
                assert UUID(snapshot["basis"]["contextId"]) == context
                seat = snapshot["viewerSeatId"]
                assert seat == view["viewerSeatId"] and seat not in views[position]
                views[position][seat] = view
        if proc.wait():
            raise RuntimeError("Could not read isolated live frames")
    return views


# The codec indexes the current unphased object list. These ordinals are
# comparable only in this fixture, where no token moves, phases or changes
# controller. Never use this check for destruction or other zone changes.
def object_position(view, ref):
    match, = (r["location"] for r in view["references"] if r["handle"] == ref["handle"])
    assert match["kind"] == "object"
    return int(match["index"])


def battlefield(view):
    snapshot = view["snapshot"]
    zone, = (zone for zone in snapshot["zones"] if zone["zoneType"] == "battlefield")
    return {
        object_position(view, card): (card["controllerSeatId"], card["tapped"])
        for card in snapshot["visibleObjects"] if card["zone"] == zone["handle"]
    }


def verify(views, stack, result, order):
    before, = (v for v in views[stack - 1].values() if v["snapshot"].get("castOffers"))
    offers = before["snapshot"]["castOffers"]
    offers = [o for c in offers for o in c.get("xChoices", []) if int(o["x"]) == len(order)]
    offer, = (o for o in offers if o.get("slots") and
              o["slots"][0].get("maximum", len(o["slots"])) == len(order))
    ids = [object_position(before, t) for t in offer["slots"][0]["targets"]]
    assert len(set(ids)) == len(ids) == 12
    assert len(set(order)) == len(order) and all(1 <= i <= len(ids) for i in order)
    expected = [ids[i - 1] for i in order]
    original = battlefield(before)
    assert set(original) == set(ids)
    assert not any(tapped for _, tapped in original.values())
    final = {i: (owner, i in expected) for i, (owner, _) in original.items()}
    assert len(views[stack]) == 6
    for position in (stack - 1, stack, result):
        assert views[position].keys() == views[stack].keys()
        for view in views[position].values():
            entries = view["snapshot"]["stack"]
            assert len(entries) == int(position == stack)
            if entries:
                assert [object_position(view, t) for t in entries[0]["targets"]] == expected
            assert battlefield(view) == (final if position == result else original)
        print("PASS stable token positions at", position, "for six seats")


def main():
    if not __debug__:
        raise RuntimeError("Assertions must be enabled")
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("project")
    parser.add_argument("game", type=UUID)
    parser.add_argument("context", type=UUID)
    parser.add_argument("stack", type=int)
    parser.add_argument("result", type=int)
    parser.add_argument("effect", choices=["tap"])
    parser.add_argument("order", type=int, nargs="+")
    args = parser.parse_args()
    views = live_cuts(args.project, args.game, args.context, (args.stack - 1, args.stack, args.result))
    verify(views, args.stack, args.result, args.order)


if __name__ == "__main__":
    main()
