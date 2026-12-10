using System;
using System.Collections.Generic;
using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;

namespace CX.Services.AreaSettings;

/// <summary>The area's <c>cx.*</c> local variables hold their knobs while the player is in it
/// (<see cref="Framework.AreaSettings"/>). Hooked in Rust (<c>AreaSettingsRustService</c>).</summary>
public sealed unsafe class AreaSettingsService : IExtenderService
{
    public void Initialize(ExtenderLog log, HookService hooks)
    {
        SelfCheckGuard.Run("AreaSettings.SelfCheck", log, () => Framework.AreaSettings.SelfCheck(log));
        nint cb = (nint)(delegate* unmanaged[Cdecl]<byte*, nuint, void>)&OnAreaEnter;
        RustHost.AreaSettingsInit(hooks, cb);
    }

    /// <summary>The area's own settings. Its .git is server content: nothing thrown reading or holding it may leave this
    /// [UnmanagedCallersOnly] frame (it would end the process).</summary>
    [UnmanagedCallersOnly(CallConvs = new[] { typeof(CallConvCdecl) })]
    private static void OnAreaEnter(byte* resrefPtr, nuint resrefLen)
    {
        try { EnterArea(resrefPtr, resrefLen); }
        catch (Exception e) { ServerPolicy.Contain("AreaSettings.OnAreaEnter", e); }
    }

    private static void EnterArea(byte* resrefPtr, nuint resrefLen)
    {
        string resref = resrefPtr == null || resrefLen == 0
            ? ""
            : Encoding.UTF8.GetString(resrefPtr, (int)resrefLen);

        var holds = new List<(string Key, string Value)>();
        string? why = "the area sent no resref";
        byte[]? bytes = resref.Length == 0 ? null : TexRegistry.ReadResourceBytes(resref, ResTypes.Git, out why);
        string readWhy = why ?? "not in the resource chain";
        if (bytes != null)
        {
            if (bytes.Length > 16 * 1024 * 1024)
                RustHost.LogAlways($"AreaSettings: {resref}.git exceeds 16 MiB ceiling ({bytes.Length} bytes) -- it holds nothing");
            else
                try
                {
                    if (Gff.TryParse(bytes, out why) is Gff git) holds = Framework.AreaSettings.Holds(Framework.AreaSettings.Read(git), KnobGroup.Find);
                    else RustHost.LogAlways($"AreaSettings: {resref}.git is no GFF ({why}) -- it holds nothing");
                }
                catch (Exception e)
                {
                    // Any throw on a malformed .git (not only FormatException) holds nothing; Apply below still
                    // releases what the last area held.
                    holds = new List<(string Key, string Value)>();
                    RustHost.LogAlways($"AreaSettings: {resref}.git is malformed ({(e is FormatException ? e.Message : e.GetType().Name)}) -- it holds nothing");
                }
        }

        string said = Apply(holds, out int count);
        if (holds.Count > 0 || bytes == null)
            RustHost.LogInfo(bytes == null
                ? $"AreaSettings: '{resref}' has no .git this client can read ({readWhy}; a multiplayer client never has one) -- nothing held"
                : $"AreaSettings: '{resref}' holds {count}/{holds.Count} knob(s):{said}");
    }

    /// <summary>Release what the last area held and <paramref name="holds"/> does not, then hold each of
    /// <paramref name="holds"/>; the held pairs, as the log names them. Cold.</summary>
    internal static string Apply(List<(string Key, string Value)> holds) => Apply(holds, out _);

    /// <inheritdoc cref="Apply(List{ValueTuple{string, string}})"/>
    internal static string Apply(List<(string Key, string Value)> holds, out int heldCount)
    {
        var desiredKeys = new List<string>(holds.Count);
        foreach (var (key, _) in holds) desiredKeys.Add(key);
        foreach (string staleKey in RustHost.AreaSettingsReplaceHeld(desiredKeys))
            ServerPolicy.Set(staleKey, "");

        var actuallyHeld = new List<string>(holds.Count);
        var said = new StringBuilder();
        foreach (var (key, value) in holds)
            if (ServerPolicy.Set(key, value)) { actuallyHeld.Add(key); said.Append(' ').Append(key).Append('=').Append(value); }
        RustHost.AreaSettingsRecordHeld(actuallyHeld);
        heldCount = actuallyHeld.Count;
        return said.ToString();
    }
}
