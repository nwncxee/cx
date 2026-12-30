using System;
using System.Numerics;
using System.Runtime.CompilerServices;
using CX.Alloy.Seam;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary><b>The attachment placement</b>: the one term an attached object has that the transform step does not
/// apply, from either of two edges -- the seam's attach slots, which record the edge and build no behaviour (ADR
/// 0028 leaves behaviour lifetime with the game), or one the game installed through the unhooked
/// <c>GuiAurAttachToObject</c> @0x68b050, READ at <c>+0x30</c> (part) and <c>+0x84</c> (offset); it OVERWRITES <c>ObjPos</c>.</summary>
public static unsafe partial class DbAnim
{
    /// <summary>How deep the parent chain is followed before the placement gives up. A STACK guard, not a
    /// budget: the character-select list attaches each <c>ctl_pre_btn_char</c> to the previous one, so the chain
    /// is as long as the player has characters. A true cycle is caught exactly at any
    /// depth, so this only has to be past any chain content can build.</summary>
    private const int MaxAttachSnap = 256;

    /// <summary>Text position offsets applied at compose this session.</summary>
    internal static long TextOffsetsApplied => _head->Beside;

    /// <summary>The second edge: the part of a <c>CAurBehaviorCrossSceneAttach</c> the game installed through <c>SetBehavior</c> on an object
    /// CX has no attach edge for, <see cref="NoPart"/>, or <see cref="ForeignBehaviour"/> for one that attaches nothing. The behaviour is READ,
    /// never called. <paramref name="offset"/> is the <c>WithOffset</c> subclass's constant world vector, added unrotated exactly as its
    /// <c>Control</c> @0x68c280 adds it.</summary>
    private static int BehaviourPart(int i, nint beh, out Vector3 offset)
    {
        offset = default;
        DbBehaviorKind kind = Kind(beh);
        if (kind != DbBehaviorKind.CrossSceneAttach && kind != DbBehaviorKind.CrossSceneAttachOffset) return ForeignBehaviour;
        var att = new CAurBehaviorAttach((System.IntPtr)beh);
        if (att.Part == System.IntPtr.Zero || ResolvePart == null) return NoPart;
        int p = ResolvePart(att.Part);
        if ((uint)p >= SceneDb.MaxParts || !SceneDb.Parts.LiveAt(p)) return SceneDb.MaxParts;
        if (kind == DbBehaviorKind.CrossSceneAttachOffset)
            offset = new CAurBehaviorCrossSceneAttach((System.IntPtr)beh).Offset;
        // The link, from the other side: this object is attached to whatever owns that part, and the death
        // edge sweeps on it. Noted here as well as at the solve, because a control whose behaviour has not
        // solved yet is still a child -- and vanilla's own notice (the callback UpdateScenesAttach registers
        // on the parent) exists from the behaviour's CONSTRUCTOR, not from its first Control.
        if (_attachParent[i].IsNull) _attachParent[i] = SceneDb.PartObj[p];
        return p;
    }

    /// <summary>No-silent-fallbacks: a rider whose anchor no longer resolves is NOT placed and keeps the world
    /// matrix it last had, which looks like a body part standing beside its creature. Said once per object,
    /// with the anchor it wanted and what that index holds now. A <c>-1</c> part is NOT "the root": both
    /// resolvers answer the root for a null or empty name, so it can only be a name that did not resolve.</summary>
    private static void ReportLostAnchor(int i, DbId up)
    {
        if (_saidLost.Count >= MaxLostSaid || !_saidLost.Add(i)) return;
        int part = SceneDb.ObjAttachPart[i];
        string holder = (uint)part < SceneDb.MaxParts && SceneDb.Parts.LiveAt(part)
                      ? "o=" + SceneDb.PartObj[part].Index : "nothing (dead slot)";
        _log?.Always($"DbXform: \"{SceneDb.ObjModel[i]?.Name ?? "-"}\" (o={i}) rides part {part} of "
                   + $"\"{SceneDb.ObjModel[up.Index]?.Name ?? "-"}\" (o={up.Index}) by the name "
                   + $"\"{SceneDb.ObjAttachNode[i] ?? "(root)"}\", and that part belongs to {holder} -- it is "
                   + "NOT PLACED and keeps the transform it last had. Counted on /alloy as 'no parent part'.");
    }

    private static readonly System.Collections.Generic.HashSet<int> _saidLost = new();
    private const int MaxLostSaid = 32;

    /// <summary>No-silent-fallbacks for the OTHER half of a lost anchor: a label whose named part did not
    /// resolve rides its parent's ROOT instead, which places it but not where the panel meant. Said once per
    /// object, bounded, with the label's own first line so the panel it belongs to is identifiable.</summary>
    private static void ReportRooted(int i, DbId up)
    {
        if (_saidRooted.Count >= MaxLostSaid || !_saidRooted.Add(i)) return;
        TextDoc? d = TextObjects.Of(SceneDb.Objects.IdAt(i));
        string text = d != null && d.LineCount > 0
                    ? System.Text.Encoding.Latin1.GetString(d.Lines[0].Bytes, 0, d.Lines[0].Length) : "";
        _log?.Always($"DbXform: the label \"{text}\" (o={i}) asked for a part of "
                   + $"\"{SceneDb.ObjModel[up.Index]?.Name ?? "-"}\" (o={up.Index}) that does not resolve, so it "
                   + $"rides that object's ROOT -- its place is then its position offset alone "
                   + $"(box {d?.MaxWidth ?? 0f:F2}x{d?.MaxHeight ?? 0f:F2}, alignH {d?.AlignH ?? 0f:F2}).");
    }

    private static readonly System.Collections.Generic.HashSet<int> _saidRooted = new();

    /// <summary>The chain ran past <see cref="MaxAttachSnap"/>, or closed on itself: walk it and say what it
    /// is, ONCE. The two want opposite fixes -- a bigger cap, or the seam slot that recorded an edge the engine
    /// would have replaced -- so the walk names every hop and marks the object the chain returns to.</summary>
    private static void ReportDeep(int i, string why)
    {
        // Bounded per OBJECT, not once per session: a single global latch was spent by the boot self-check's
        // own synthetic chain, and every real refusal for the rest of the run was then silent.
        if (_saidDeep.Count >= MaxLostSaid || !_saidDeep.Add(i)) return;
        string s = $"DbAnim: an attach chain {why} -- the objects on it are "
                 + "NOT PLACED (totals on /alloy). The chain from o=" + i + ":";
        var seen = new System.Collections.Generic.HashSet<int>();
        int at = i;
        for (int hop = 0; hop < 64; hop++)
        {
            if (!seen.Add(at)) { s += $"  -> o={at} **CYCLE CLOSES HERE**"; break; }
            DbId up = SceneDb.ObjAttachTo[at];
            int part = SceneDb.ObjAttachPart[at];
            string owner = (uint)part < SceneDb.MaxParts && SceneDb.Parts.LiveAt(part)
                         ? SceneDb.PartObj[part].Index.ToString() : "-";
            s += $"  o={at} ({SceneDb.ObjKindOf[at]} \"{SceneDb.ObjModel[at]?.Name ?? "-"}\""
               + $" scene={SceneDb.ObjScene[at].Index} parts={SceneDb.ObjPartCount[at]})"
               + $" -attached to-> o={up.Index} at part {part} (owned by o={owner})";
            if (!SceneDb.Objects.Valid(up)) { s += "  [chain ends: parent not live]"; break; }
            at = up.Index;
        }
        _log?.Info(s);
    }

    private static readonly System.Collections.Generic.HashSet<int> _saidDeep = new();

    /// <summary>Placements by attach VARIANT (<see cref="SceneDb.ObjAttachMode"/>): translate adds the text
    /// offset, no-orientation keeps the rider's own rotation, and gui-scale divides X and Y by the live GUI scale.</summary>
    private static string Variants()
    {
        string s = "";
        for (int m = 0; m < 5; m++)
            if (_head->ByMode[m] != 0) s += $"{(s.Length == 0 ? "" : " ")}{Name(m)}={_head->ByMode[m]}";
        return s.Length == 0 ? "" : $", variants {s}";
    }

    private static string Name(int m) => m switch
    {
        0 => "plain", 1 => "translate", 2 => "rotate", 3 => "no-orientation", 4 => "gui-scale", _ => "?",
    };

    /// <summary>Attachment placements this session by edge, and the refusals: a chain that closed on itself,
    /// one past <see cref="MaxAttachSnap"/>, and a link whose part is gone.</summary>
    internal static string AttachStats()
        => $"attach: {_head->Snaps} placed ({_head->ByBehaviour} off a game-installed cross-scene behaviour)"
         + (_head->Placed == 0 ? "" : $", {_head->Placed} carried by a parent that moved")
         + (_head->Unchanged == 0 ? "" : $", {_head->Unchanged} skipped (unchanged anchor)")
         + Variants()
         + (_head->OnPiece == 0 ? "" : $", {_head->OnPiece} anchored on a GRAFTED piece of the parent")
         + (_head->DeepKids == 0 ? "" : $", {_head->DeepKids} carry(s) past the depth guard")
         + (_head->Foreign == 0 ? "" : $", {_head->Foreign} snap(s) left to a non-attach behaviour that has not solved yet")
         + (_head->Rings == 0 ? "" : $", {_head->Rings} CYCLES (not placed)")
         + (_head->TooDeep == 0 ? "" : $", {_head->TooDeep} TOO DEEP (not placed)")
         + (_head->NoPart == 0 ? "" : $", {_head->NoPart} with no parent part (not placed)");
}
