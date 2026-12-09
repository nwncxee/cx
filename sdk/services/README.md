# Feature services and porting a built-in feature to a plugin

A native plugin reaches CX through `sdk/cx_plugin.h`. The core table stays small; each feature area is a
**service** a plugin asks for by name: `host->service(self, "cx.model", 1)` returns that service's own C table,
described in `sdk/services/<name>.h`.

## Adding a service (CX side)

1. One class implementing `IPluginHostService` (`managed/Services/Plugins/PluginHostServices.cs`), in its own file
   under `managed/Services/Plugins/Host/`. It is found by itself: no shared list to edit.
2. `Prepare` declares its hook points with `HookPoints.DeclareHost("<service>.<point>")` and keeps the ids in
   `static readonly`-held state (the statics gate allows `static readonly` and `...State` holders only).
3. `Table(pluginId)` returns a pointer to a C struct of `[UnmanagedCallersOnly(CallConvs = [typeof(CallConvCdecl)])]`
   function pointers, allocated once (`NativeMemory.AllocZeroed`). First two members: `uint32_t version, size`.
4. The seam in the feature code is one or two lines, cheap when nothing hooks:
   ```csharp
   if (HookPoints.Hooked(ModelHost.Loaded)) { var ctx = ...; if (!HookPoints.Before(ModelHost.Loaded, &ctx)) Work(); HookPoints.After(ModelHost.Loaded, &ctx); }
   else Work();
   ```
5. Write `sdk/services/<name>.h` (C) and `sdk/dotnet/Services/<Name>.cs` (the same table as a C# struct).
6. A self-check suite for the service (`[SelfCheckSuite]`), driving its table through its function pointers.

Rules: hot seams (per frame, per draw, per record) allocate nothing and lock nothing. Engine fields only through
`CX.Engine` typed views. Windows is first class. No decompiled code. Never change `cx_plugin.h`'s `CxHost`,
`NativeHost.cs`, `HookPoints.cs` or `sdk/dotnet/CxHost.cs`: report what you would need instead.

## Porting a feature (plugin side)

1. The plugin's source lives in `plugins-src/<id>/`: `<Id>.csproj` importing `../../sdk/dotnet/CxPlugin.props`,
   `plugin.json` (`"kind": "native"`, `"library": "cx_<id>.dll"`), and the code.
2. The entry point:
   ```csharp
   [UnmanagedCallersOnly(EntryPoint = "cx_plugin_init", CallConvs = [typeof(CallConvCdecl)])]
   static unsafe int Init(CxHostTable* host, int self) { if (!Cx.Attach(host, self)) return 1; ...; return 0; }
   ```
3. The feature's settings move to the plugin (`Cx.Toggle`, `Cx.Slider`, ...): they show on the plugin's page under
   Graphics > Plugins, saved as `plugin_<id>.<key>`. Remove their rows from `docs/spec/unified-settings.md` and
   their knob declarations from CX.
4. The feature's code moves out of CX: delete it from `managed/` once the plugin carries it, leaving only the service
   and its seams. Shader code a plugin brings is handed to CX through its service (for example as GLSL text CX
   splices at a named point), never by editing CX's shader files from the plugin.
5. Pure logic the feature's self-checks covered moves with it: the plugin registers `/<id>check`, which runs those
   checks and replies with pass/fail.

## Checks (no release builds)

- `tools/selfcheck/run.sh --build-only` (fast compile) and `tools/selfcheck/run.sh` (all self-checks)
- `tools/gates/run.sh`, and `./check-shaders.py` when GLSL changed
- `dotnet build plugins-src/<id>` to compile the plugin (never `dotnet publish`, `./build.sh` or `./build-win.sh`)
