# ADR-0054: First-use pipelines link from libraries on the frame; up to four workers build the optimised link, and a native stage's compute pipelines.

Category: Architecture.

Decided 2026-11-01. Amended 2026-12-29: on the frame only for a draw that cannot wait, and by a worker for every three processors, up to four, where there was one.

Because a full compile on the frame stalls it and a fast link costs a millisecond. The workers write only the pipeline cache, which Vulkan synchronises, so ADR-0022 still holds for Alloy's own data.

The first link of a fragment stage compiles it as well, and a driver with an empty cache of its own took 3 to 7 seconds over a lit one; every later link of that stage finds it compiled. So a worker builds the whole pipeline wherever it may be a stage's first, and wherever the draw can wait: in a frame the player sees that is all but the opaque world, which nothing stands in for, and under the loading picture every draw. A draw shows its stand-in or sits out until then, and the loading picture stays for what a frame owes (`load_builds`). A self-check still has every pipeline built on the spot.
