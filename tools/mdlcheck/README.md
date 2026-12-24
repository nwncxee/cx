# mdlcheck -- CX's MDL parser, off the device

Compiles `managed/Alloy/Mdl/Mdl*.cs` (the engine-free parser) into a plain `dotnet` console app and runs it over
the real corpora. No client, no GL, no engine.

    dotnet run -c Release --project tools/mdlcheck            # golden, bifs, ascii, fuzz
    dotnet run -c Release --project tools/mdlcheck -- --selfcheck   # the embedded fixtures only
    dotnet run -c Release --project tools/mdlcheck -- ascii -v      # one mode, per-model lines

Exit 0 is a pass. Modes:

- `bifs` -- every `.mdl` in the base game's containers (`data/nwn_base.key`), read with the tool's own
  KEY/BIF reader (`KeyBif.cs`; `managed/Alloy/ResLocate.cs` cannot be reused -- it asks the live
  `CExoResMan`). Reports models, failures, nodes, vertices and throughput.
- `ascii` -- every `.mdl` under a content corpus (`CONTENT_MODELS`, see `local.env.example`), binary files in it included.
- `golden` -- one engine-compiled payload checked in under `fixtures/`, parsed and asserted against recorded
  values: a regression lock on the binary offsets that needs no corpus at all.
- `fuzz` -- truncations and bit flips of real models (both corpora), demanding a refusal rather than a throw,
  a hang or an allocation past 192 MiB. Exit non-zero on any of the three.

- `compare <folder>... [--out <folder>] [--limit N]` -- every model under the folders through the C# parser and the
  Rust one, field by field: the archives a `.key` names, `.hak`, `.erf`, `.mod` and `.nwm` files, and loose `.mdl`
  files, whatever folder they lie in (`Install.cs`). Give it the install and, if it is elsewhere, the user folder. It
  prints how many models there are and how many differ, and for each that differs its container, its name and the first
  field, never what is in it. It writes nothing but `differ.tsv` in the `--out` folder (and `now.txt`, the model being
  read, which is left behind should a parser take the process down). Not read: files over 32 MB, which are counted, and
  what a server sent over NWSync, which is packed.
- `damaged <seed> <seconds>` -- damaged copies of the made models through both parsers, other ones for each seed.
- `clock` -- both parsers over 100,000 vertices, 200 animations and the made models.

The last three need the Rust library, so run `./build.sh` once before (it leaves `build/libcxrs.so`):

    ./build.sh
    dotnet run -c Release --project tools/mdlcheck -- compare "<install folder>" --out /tmp/mdlcompare

Paths are overridable: `--key`, `--ascii`. `--only <text>` narrows to matching resrefs, `--limit N`
caps the count, `-v` adds per-item lines and `-v -v` per-node detail.

The corpora are not in the repo and never should be: the BIFs are Beamdog's and the content corpus is the server's.
