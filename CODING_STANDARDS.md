# Coding standards

The rules every change to `managed/` follows. A rule the compiler can check is a build error (ADR 0031), and the
rest are checked in review. `CLAUDE.md` holds the workflow, the hard rules and the Windows
rule and the gates.

## A bad pattern fails the build

- **A rule the compiler can check is a compiler error.** A call that must go through one helper is a line in
  `managed/BannedSymbols.txt` (RS0030). A pattern that is no single symbol is a rule in `tools/analyzers/`.
  `managed/.editorconfig` makes both errors. A gate is for what the compiler cannot see.
- **Ban a call the day its helper exists.** A helper meant to be the only way to make a call adds its ban line in
  the same change and moves every caller onto it.
- **A review finding gets its ban.** A finding of the kind "this should have gone through X" or "this should
  never appear" gets a ban line or an analyzer rule in the change that fixes it.
- **Prove a new ban once.** A planted call fails the build in the change that adds the line or the rule. A member
  line with no parameter list bans one overload only, so ban each overload, or the type.
- **One legal home.** Only the helper a ban names disables RS0030, under `managed/Framework/`, with
  `#pragma warning disable RS0030 // <why>`. CX rules are never switched off.
- **Tests follow `TESTING_STANDARDS.md`**, which holds the testing rules, among them that no test reads source text.

## A place in memory has a name

- **Only `managed/Framework/` adds an offset to a pointer (CX0001).** Elsewhere the build refuses `p + n`, `p - n`,
  `p += n`, `p++`, `(nint)p + n`, `(long)p`, `((float*)&v)[i]`, `((float*)p)[k]`, `(&v.f)[i]`, `&p[i]` and
  `Unsafe.AsPointer(ref p[i])`. Reading a value as `px[i]` on a pointer of the right type is fine.
- **Engine memory reads through a view.** Declare the row (`Field<T>`, both OS values in the build file) and read
  the generated member.
- **Our own memory is a record.** Use a struct of named fields (`Vector3`, `Matrix4x4`, a nested struct), or an
  `[InlineArray]` of a named element for N like things indexed by a real index.
- **No blobs.** A generic `StrideN` struct, an `[InlineArray]` of bytes or floats read at hand-picked indices, or a
  record kept as lanes of a flat array (`a[i * 3 + k]`) is a field nobody named. `fixed` buffers fail the build
  (CX0002).
- **One layout, one declaration.** A hand-written struct does not restate a generated view, and two structs do
  not describe one GPU block.
- **A push-constant block is a named struct (CX0007).** `CommandList.PushConstants` staged from a span of ints,
  floats or bytes -- a collection expression, or `MemoryMarshal.AsBytes` of a primitive span -- is refused: declare
  the block's members and push `MemoryMarshal.AsBytes(new ReadOnlySpan<T>(in x))`.
- **A range is tested by `Bounds`, never by a sum (CX0010).** Under `managed/Graphics/` and `managed/Rhi/`, an
  integer sum on either side of `<`, `<=`, `>` or `>=`, or a local declared as one, is refused: an offset near the
  top of its type wraps `at + n > size` back inside and the device reads past the buffer. Use
  `Bounds.Inside(at, n, size)`, or `Bounds.InWords` for a Vulkan buffer range, which also asks for whole words.
  A sum tested against zero is a sign test and passes; self-checks are exempt.
- **A pass's buffer grows through `HeldBuffer`, each to its own size (CX0011).** A method outside `HeldBuffer` that
  takes a `ref BufferId` and calls `CreateBuffer` is refused, and so is a `HeldBuffer` call whose size field another
  buffer in the method shares, or a buffer array's element held to anything but the same element of a size array. A
  grow flag or a shared capacity remakes a late buffer at the size another was given, and the GPU reads past it.
- **A layer joins the composite resolved over frames or shifted by the jitter (CX0012).** A type marked
  `[ComposedLayer]`, such as `PostChainVk.GlowInput`, is built only by its own factories (`Resolved`, `Shifted`, `None`):
  a `new`, a `with` or a `default` of it anywhere else is refused. A layer drawn on a jittered frame and laid over
  as it is moves by the jitter every frame, and a still view shimmers under FSR and TAA.
- **A Framework container holds layout, not logic.** No Framework method takes a layout offset, a stride or a
  header size as a parameter: the offset comes from the type (a field, `sizeof(T)`, a view row). An offset the
  memory itself stores, such as nuklear's command `next`, is data and may be passed.
- **Only `managed/Framework/` builds a span from a raw pointer.** A view builds one from its count row, and a
  `NativeBuffer<T>` from its allocation. `new Span<T>(ptr, n)` elsewhere checks nothing, because the caller wrote
  `n`. CX-284 bans it; until then, review refuses a new one. Slicing, pinning and `BinaryPrimitives` over an
  owner's span are fine.

## Threads and the host

- **Only the files CX0003 lists issue GL.** Alloy renders on Vulkan; elsewhere the build refuses a `Gl.*` call
  or a captured entry point, and constants, `Gl.Init` and a null check are fine. The list is the bindings, CX's
  own UI windows on the vanilla renderer, the engine's model views and texture path, and the uniform shim with
  its callers; it lives in `tools/analyzers/EngineGl.cs` and `tools/gates/gl-confined.sh` keeps it honest.
- **The Vulkan queues submit and wait in `VkBackend.Sync.cs` alone (CX0004).** There are three timelines: the
  graphics one, which every submit there signals and every lifetime waits on, and the async compute queue's and the
  transfer queue's, which only a graphics submit's join waits on. A submit, a fence or a semaphore wait elsewhere is
  refused: go through `QueueSubmit`, `AsyncSubmit`, `TransferSubmit`, or `WaitFor`; CPU work that waits on a submit is `CommandList.WhenDone`.
- **The device is the backend's (CX0005).** A `vk*` or `vma*` entry point outside `managed/Graphics/` is
  refused: record the work on the seam (`managed/Rhi/`). VMA's virtual blocks touch no device, so the family is
  the one exception, in the files CX0005's `Allowed` names -- the mesh arena, which places meshes in a number
  line. Vulkan's enums, structs and handle types are data, not calls, and are free anywhere.
- **The world's depth is reversed (CX0006).** A world pass tests `WorldDepth.Nearer` or `NearerOrEqual` and clears
  to `WorldDepth.Clear`. GL's less and less-or-equal tests, a clear to a literal 1 and a depth test that names no
  comparison are refused outside the backend; the casters, shadow cascades and the GUI keep GL's depth through
  `GlDepth`, in the files CX0006's `Allowed` names (ADR 0053).
- **No regex reads a sampler declaration (CX0008); `VkGlsl.Opaques` does.** It lexes the stage, so a comment,
  doubled spaces, a second declarator on a line and an array type all answer correctly, and it hands back each
  declaration's name, binding and bind kind. A pattern naming `uniform` or `binding` beside `sampler` or `image`
  is refused outside that reader and the files CX0008's `Allowed` names, which rewrite every declaration or read
  the general global ones `Opaques` does not answer for. A self-check pinning a line of CX's OWN embedded stage
  text with `Contains` is a different act and is not refused: there the oracle is the text this repo ships, so the
  shapes a content override may use never arise, and a rename that breaks the bind breaks the pin with it.
- **A cache file is read and written through `CacheFile` (CX0009).** It checks each file's length and hash on read and
  writes through a temporary name, so a damaged or half-written file is a miss, never geometry. Under
  `managed/Alloy/` and `managed/Graphics/`, a binary file read whole and any file opened to write (`File` and
  `FileInfo` writes, a `FileStream` or `File.Open` with no `FileAccess.Read`, `RandomAccess.Write`) are refused
  outside `CacheFile` and the frame snapshot CX0009's `Allowed` names; self-checks are exempt. CX's own folders
  come from `UserFolders`, and `Native.DefaultUserDirectory` is banned outside the two that need the pre-main answer.
- **A render target's alias lane is an `AliasLanes` member.** Two targets share one allocation when their
  `Alias` strings are equal, so a lane is declared once, in frame order, and never spelled at the call site;
  `tools/gates/alias-lanes.sh` refuses a literal, the goldens excepted.
- **A thread blocks through `BlockingWait.Sleep(ms, why)`.** The game's main thread never blocks.
- **No tasks.** The extender has no async path, so the `Task` and `ValueTask` types are banned.
- **The environment is read through `HostEnv`.** A setting is a knob, never an environment variable (ADR 0025).

## Comments and file size


Every declaration that needs explaining gets a concise XML `<summary>` (one--three
lines). No prose banners. Inside method bodies, no comments EXCEPT a single terse
line where omitting it is a footgun -- a magic offset/opcode, a non-obvious ABI
requirement, or an ordering hazard. Prefer promoting a magic number to a named
`const` with an XML doc over an inline comment. `ponytail:` markers are allowed and
name a known ceiling + its upgrade path. A doc comment states the current contract, never its
history or a ticket number; `tools/gates/comments.sh` refuses a `///` block over 4 text lines or citing a ticket.

Past 1,500 lines a `.cs` file is split by responsibility -- `partial` files or sibling
classes, one job each, the way `AlloyRenderer`'s are; `tools/gates/file-size.sh` refuses otherwise.
