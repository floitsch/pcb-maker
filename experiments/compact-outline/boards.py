#!/usr/bin/env python3
# Copyright (C) 2026 Florian Loitsch.
"""The frontier's boards: boards.py <scratch> writes <scratch>/all.json
(name -> project, board id, copper layers, parts, the designer's board)
from the schematic tier's imports (prep.py), trial 6's path B projects and
trial 5's kolibri and aioc, and prints them smallest first."""
import json
import re
import sys
from pathlib import Path

scratch = Path(sys.argv[1])
trial = Path("/home/flo/programming/pcb-maker/build/scratch/trial-1210/work")
boards = {}
for short, facts in json.loads((scratch / "in/boards.json").read_text()).items():
    boards[short] = {"project": facts["project"], "board_id": facts["board_id"], "designer": facts["designer"],
                     "set": "schematic tier"}
ids = {"nrfmicro": "nrfmicro", "irtoy": "bp5-ir-toy-v3-rev3", "otterpill": "OtterPill", "diybms": "ControllerCircuit",
       "upduino": "UPduino_v3.01", "xesc": "xESC2", "bp6": "6-REV2b", "duel": "RP2350 Duel"}
for short, board_id in ids.items():
    boards[short] = {"project": str(trial / short / "b/proj"), "board_id": board_id,
                     "designer": str(trial / short / "designer" / f"{board_id}.kicad_pcb"), "set": "trial 6"}
boards["kolibri"] = {"project": str(scratch / "in/kolibri/project"), "board_id": "kolibri", "set": "trial 5",
                     "designer": str(scratch / "in/../../trial-1209/work/kolibri/src/kolibri_v0/kolibri.kicad_pcb")}
boards["aioc"] = {"project": str(scratch / "in/aioc/project"), "board_id": "k1-aioc", "set": "trial 5",
                  "designer": str(scratch / "in/aioc/src/kicad/k1-aioc/k1-aioc.kicad_pcb")}
for short, facts in boards.items():
    text = (Path(facts["project"]) / f"{facts['board_id']}.kicad_pcb").read_text()
    layers = text[text.index("(layers"):text.index("(setup")]
    facts["layers"] = len(re.findall(r'"[^"]*\.Cu"', layers))
    facts["parts"] = len(re.findall(r"\n\s*\(footprint\s", text))
    facts["designer_exists"] = Path(facts["designer"]).exists()
(scratch / "all.json").write_text(json.dumps(boards, indent=1))
for short, facts in sorted(boards.items(), key=lambda item: item[1]["parts"]):
    print(short, facts["layers"], facts["parts"], facts["designer_exists"])
