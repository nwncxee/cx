using System;
using System.Collections.Generic;
using System.Numerics;
using CX.Engine;
using CX.Framework;
using CX.Services.Chat.Core;
using CX.Services.Nameplate;

namespace CX.Services.Chat;

/// <summary>Outcome of a Tab keypress in the chat typing bar.</summary>
internal enum TabOutcome
{
    None,
    Completed,
    CycledChannel,
}

/// <summary>Tab key handling in the input line (<c>chat.tab</c>): mutually exclusive name completion via the one
/// <see cref="NameCompleter"/> (read from the engine on the first Tab of a cycle) or chat channel cycling.</summary>
public sealed unsafe partial class ChatService
{
    private static readonly NameCompleter _completer = new();
    private static readonly Func<IReadOnlyList<string>> CompletionNamesFn = CompletionNames;

    /// <summary>Tab / Shift+Tab in the typing bar. Ignores Ctrl/Alt chords (so Alt+Tab never switches channel or
    /// completes). Dispatches strictly by <paramref name="tabMode"/> (<see cref="ChatKnobs.TabOff"/>,
    /// <see cref="ChatKnobs.TabComplete"/>, or <see cref="ChatKnobs.TabChannel"/>).</summary>
    internal static TabOutcome HandleTab(ChatWindow? win, EditBuffer edit, NameCompleter completer, bool shift, int mods,
                                         int tabMode, Func<IReadOnlyList<string>> candidates)
    {
        if ((mods & (SdlKeymod.Ctrl | SdlKeymod.LAlt | SdlKeymod.RAlt)) != 0) return TabOutcome.None;
        if (tabMode == ChatKnobs.TabComplete)
        {
            var r = completer.Active ? completer.Step(shift) : completer.Begin(edit.Text, edit.Cursor, candidates());
            if (r is var (start, end, with))
            {
                edit.ReplaceRange(start, end, with);
                return TabOutcome.Completed;
            }
            return TabOutcome.None;
        }
        if (tabMode == ChatKnobs.TabChannel && win != null && win.CycleChannel(shift))
        {
            win.Dirty = true;
            return TabOutcome.CycledChannel;
        }
        return TabOutcome.None;
    }

    /// <summary>What Tab offers: the visible creatures of the current area, nearest first (the tab-target walk's
    /// reads, so a creature hidden from the player never completes), then every player online. Cold: one area
    /// walk per first Tab, on the input thread.</summary>
    private static List<string> CompletionNames()
    {
        var names = new List<string>();
        IntPtr app = PlayerIdentity.App(), me = PlayerIdentity.Creature();
        if (app != IntPtr.Zero && me != IntPtr.Zero && EngineFn.GetModule != null && EngineFn.GetGameObject != null)
        {
            var exo = new CClientExoApp(app);
            CNWCModule module = exo.GetModule();
            CNWCArea area = module.IsNull ? default : module.CurrentArea;
            if (!area.IsNull && area.ObjectIds != IntPtr.Zero)
            {
                var near = new List<(float Dist, string Name)>();
                Vector3 from = new CNWCObject(me).Position;
                uint* ids = (uint*)area.ObjectIds;
                for (int i = 0, n = area.ObjectCount; i < n; i++)
                {
                    CGameObject go = exo.GetGameObject(ids[i]);
                    CNWCObject obj = go.IsNull ? default : go.AsNWCObject();
                    if (obj.IsNull || obj.Ptr == me || obj.Type != NameplateNative.TypeCreature || obj.Visible == 0) continue;
                    string name = NameplateNative.CreatureName(obj.Ptr, obj.Type);
                    if (name.Length > 0) near.Add((Vector3.Distance(obj.Position, from), name));
                }
                near.Sort((a, b) => a.Dist.CompareTo(b.Dist));
                foreach (var c in near) names.Add(c.Name);
            }
        }
        if (_playerResolver != null) names.AddRange(_playerResolver.OnlineNames());
        for (int i = 0; i < names.Count; i++) names[i] = Native.EngineText(NameCompleter.Clean(names[i]));   // tags are raw bytes: strip first
        return names;
    }
}
