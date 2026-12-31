#!/usr/bin/env python3
"""Writes dlgstore's conversation (cxshop.dlg) into the unpacked module: the ladder's, with two replies to the
merchant's line and the showcase's own script as the line's action and the abort script."""
import copy
import json
import pathlib
import subprocess
import sys

work = pathlib.Path(sys.argv[1])
dlg = json.loads((pathlib.Path(__file__).parent.parent / "ladder" / "cxladder.dlg.json").read_text())


def say(node, text):
    node["Text"]["value"] = {"0": text}


line, after = dlg["EntryList"]["value"]
say(line, "Have a look at my wares.")
line["Script"]["value"] = "cxshow"
dlg["EndConverAbort"]["value"] = "cxshow"
say(after, "Take your time.")

go_on = dlg["ReplyList"]["value"][0]
say(go_on, "I will.")
bye = copy.deepcopy(go_on)
bye["__struct_id"] = 1
bye["EntriesList"]["value"] = []
say(bye, "Goodbye.")
dlg["ReplyList"]["value"].append(bye)
link = copy.deepcopy(line["RepliesList"]["value"][0])
link["__struct_id"] = 1
link["Index"]["value"] = 1
line["RepliesList"]["value"].append(link)

src = work / "cxshop.dlg.json"
src.write_text(json.dumps(dlg))
subprocess.run(["nwn_gff", "-i", src, "-l", "json", "-o", work / "cxshop.dlg", "-k", "gff"], check=True)
src.unlink()
