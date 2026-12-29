# ADR-0054: First-use pipelines link from libraries on the frame; up to four workers compile their stages and build the optimised link, and a native stage's compute pipelines.

Category: Architecture.

Decided 2026-11-01. Amended 2026-12-29: the stages of a first use are compiled by a worker where the draw can wait, and there is a worker for every three processors, up to four, where there was one.

Because a full compile on the frame stalls it and a fast link costs a millisecond. The workers write only the pipeline cache, which Vulkan synchronises, so ADR-0022 still holds for Alloy's own data.

What takes a driver long is compiling a fragment stage: 2 to 8 seconds for a lit one while its own cache is empty. That is in the stage's library part, so the workers build the parts and the frame links them. From then on every pipeline of that stage is there on the frame that asks for it, whatever targets it is for. A worker that built the whole pipeline instead would leave no part behind, and would compile the stage again for the next targets: that is for a device without libraries, a mesh stage, and a part the driver refused.

Until its parts are there a draw shows its stand-in or sits out, and the loading picture stays for what a frame owes (`load_builds`). What a server's content changes draws with its old program until the new one has every pipeline that one had. On a device without libraries a seen frame builds the opaque world on the spot once a program has had one pipeline, since nothing stands in for that. A self-check has every pipeline built on the spot.
