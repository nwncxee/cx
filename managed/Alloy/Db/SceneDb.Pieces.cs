using CX.Framework;

namespace CX.Alloy.Db;

public static unsafe partial class SceneDb
{
    /// <summary>The pieces an object OWNS, as an intrusive list: the head is here and each member's next is
    /// in <see cref="ObjSeamAppendNext"/>. Two kinds, one lifetime rule -- they die with their parent: what
    /// <c>Gob::Append</c> composed onto it (CX composes child records where the engine grew one part tree),
    /// and what a reference node instanced (<c>CreateReferenceObjects</c> @0x5421e0).
    /// <para>Rust writes all three link columns (<c>cx_core::alloy::db::piece_links</c>) and refuses the links that would
    /// ring a list; this file walks them and words what was refused. Only the self-checks plant a shape here.</para></summary>
    internal static readonly Col<DbId> ObjSeamAppendHead = Bind<DbId>(nameof(ObjSeamAppendHead), MaxObjects), ObjSeamAppendNext = Bind<DbId>(nameof(ObjSeamAppendNext), MaxObjects);

    /// <summary>Which record owns each piece. One piece, one owner: the next column holds one link per index,
    /// so a second owner splices the first owner's tail onto its own list, and an owner chain that closes is a
    /// release with no bottom -- the release walks what a record owns and destroys it, with no depth of its
    /// own. A stale owner (its record recycled) reads as unowned, so nothing has to clean up after a leak.</summary>
    internal static readonly Col<DbId> ObjSeamAppendOwner = Bind<DbId>(nameof(ObjSeamAppendOwner), MaxObjects);

    /// <summary>How many pieces one walk visits before it gives up. A composition is a handful of body parts
    /// and reference instances; a list this long is corrupt, and a walk that stops is better than one that
    /// runs forever on the game thread.</summary>
    public const int PieceWalkCap = 256;

    /// <summary>How deep a descent into a composition goes: every walk that follows pieces onto pieces stops
    /// at this many levels, this one comparison. A creature is one hop, so the bound is a cycle guard, not a
    /// budget -- and two bounds over one composition answer one question two ways.</summary>
    public const int PieceDepthCap = 8;

    /// <summary>What the links refused or survived, for <c>/alloy</c>: counted by Rust, read in place.</summary>
    private static readonly RustPieceCounts* _pieces = RustHost.cxrs_scene_piece_counts();

    /// <summary>What they are before Rust goes over pieces, for <see cref="SayCut"/> after it.</summary>
    internal static RustPieceCounts PiecesNow => *_pieces;

    /// <summary>The pieces <paramref name="parent"/> owns, head first. The walk latches each piece's next
    /// link before handing the piece over, so a body that destroys what it is given still reaches the rest;
    /// it ends at a link whose record is gone, because that index has been recycled and its next link is the
    /// new tenant's; and it refuses to run forever, so a ring costs a log line rather than the session.</summary>
    public static PieceWalk Pieces(DbId parent)
        => new((uint)parent.Index < MaxObjects ? ObjSeamAppendHead[parent.Index] : default);

    /// <summary>One capped, ring-checked walk over a piece list: it hands back at most
    /// <see cref="PieceWalkCap"/> pieces, and Floyd's two pointers end a ring at its first lap rather than at
    /// the cap, so a ringed list costs a log line instead of 256 reads at every level of a descent.</summary>
    public struct PieceWalk
    {
        private DbId _next, _slow;
        private int _steps;

        internal PieceWalk(DbId head) { _next = _slow = head; _steps = 0; Current = default; }

        public PieceWalk GetEnumerator() => this;

        public DbId Current { get; private set; }

        public bool MoveNext()
        {
            if (_next.IsNull || !Objects.Valid(_next)) return false;
            Current = _next;
            _next = ObjSeamAppendNext[Current.Index];
            if (++_steps >= PieceWalkCap)
            {
                CutWalk(ring: false);
                _next = default;
                return true;
            }
            if ((_steps & 1) == 0 && !_slow.IsNull && Objects.Valid(_slow)) _slow = ObjSeamAppendNext[_slow.Index];
            if (!_next.IsNull && _next.Value == _slow.Value)
            {
                CutWalk(ring: true);
                _next = default;
            }
            return true;
        }
    }

    private static void CutWalk(bool ring)
    {
        RustPieceCounts before = *_pieces;
        RustHost.cxrs_scene_piece_walk_cut(ring ? 1 : 0);
        SayCut(before);
    }

    /// <summary>Says the first walk ever cut short, whichever side walked it.</summary>
    internal static void SayCut(in RustPieceCounts before)
    {
        if (before.Capped == 0 && _pieces->Capped != 0)
            Seam.Facade.Log?.Always($"seam: a walk over one object's owned pieces reached {PieceWalkCap} "
                                    + "and STOPPED -- that list is corrupt, so pieces past the cap are "
                                    + "neither drawn nor released. Counted on /alloy.");
        if (before.Rings == 0 && _pieces->Rings != 0)
            Seam.Facade.Log?.Always("seam: an object's owned-piece list is a RING -- the walk stopped at "
                                    + "the first lap. Counted on /alloy.");
    }

    /// <summary>Links <paramref name="piece"/> onto the head of what <paramref name="parent"/> owns, or
    /// refuses. The columns are keyed by record INDEX, so the shapes that break a walk or a release are all
    /// writes of one index twice: onto its own list, onto a second owner, or onto something it already owns
    /// above. Each is refused and named rather than written.</summary>
    public static bool PieceLink(DbId parent, DbId piece)
    {
        RustPieceCounts before = *_pieces;
        LinkRefusal why = RustHost.cxrs_scene_piece_link(parent.Value, piece.Value);
        SayCut(before);
        switch (why)
        {
            case LinkRefusal.Dead:
                Say(_pieces->Dead, $"seam: a link of o={piece.Index} onto o={parent.Index} names a record that "
                                 + "is not live -- refused. Counted on /alloy.");
                break;
            case LinkRefusal.Itself:
                Say(_pieces->Itself, $"seam: o={parent.Index} was asked to own ITSELF -- refused. Counted on /alloy.");
                break;
            case LinkRefusal.Owned:
                Say(_pieces->Owned, $"seam: o={piece.Index} is already owned by o={ObjSeamAppendOwner[piece.Index].Index}, so o={parent.Index} "
                                  + "cannot own it too -- refused. One next link per index means the second owner "
                                  + "would splice the first one's list onto its own. Counted on /alloy.");
                break;
            case LinkRefusal.Cycle:
                Say(_pieces->Cycle, $"seam: o={parent.Index} is owned, above itself, by o={piece.Index}, so owning "
                                  + "it would make a CYCLE -- refused. A release of either record would then "
                                  + "destroy the other and come back round. Counted on /alloy.");
                break;
            case LinkRefusal.Index:
                Say(_pieces->Index, $"seam: o={parent.Index} already owns record index {piece.Index}, so "
                                  + "linking it again would RING that list -- refused. The piece it names "
                                  + "was never taken off the list when it died. Counted on /alloy.");
                break;
        }
        return why == LinkRefusal.None;
    }

    /// <summary>Splices <paramref name="piece"/> out of what <paramref name="parent"/> owns and answers
    /// whether it was there. The piece's own next link is left alone: the caller destroys it next, and the
    /// record reset clears every column. A refusal is counted -- the piece is still on the list, so a caller
    /// that destroys it anyway leaves a dead link the walk stops at, with the rest of the list behind it.</summary>
    public static bool PieceUnlink(DbId parent, DbId piece)
    {
        RustPieceCounts before = *_pieces;
        bool there = RustHost.cxrs_scene_piece_unlink(parent.Value, piece.Value) != 0;
        SayCut(before);
        if (!there)
            Say(_pieces->Unlink, $"seam: o={piece.Index} was asked off o={parent.Index}'s owned list and was not on "
                               + "it -- refused. Counted on /alloy.");
        return there;
    }

    /// <summary>Drops the whole list: the parent owns nothing after this, and nothing on it is owned. The
    /// pieces themselves are the caller's to destroy.</summary>
    public static void PieceDropAll(DbId parent)
    {
        RustPieceCounts before = *_pieces;
        RustHost.cxrs_scene_piece_drop_all(parent.Value);
        SayCut(before);
    }

    /// <summary>Clears every link column for a recycled record index: inherited, the next tenant's scene
    /// moves drag the last one's pieces along.</summary>
    public static void PieceForget(int index) => RustHost.cxrs_scene_piece_forget(index);

    /// <summary>True when object slot <paramref name="index"/> currently owns at least one appended or reference
    /// piece.</summary>
    internal static bool HasPieces(int index)
        => (uint)index < MaxObjects && !ObjSeamAppendHead[index].IsNull;

    /// <summary>Are all of a record index's link columns clear -- it owns nothing, and is in no owner's
    /// list? What a recycled index must start as.</summary>
    internal static bool PieceLinksCleared(int index)
        => (uint)index < MaxObjects && ObjSeamAppendHead[index].IsNull && ObjSeamAppendNext[index].IsNull
           && ObjSeamAppendOwner[index].IsNull;

    /// <summary>Plants a ring: the shape no writer will make, which is the only way to check that the walks
    /// survive one. Self-checks only.</summary>
    internal static void PieceRingForCheck(DbId parent, DbId piece)
    {
        ObjSeamAppendHead[parent.Index] = piece;
        ObjSeamAppendNext[piece.Index] = piece;
    }

    /// <summary>What the lists refused and survived, for the seam's <c>/alloy</c> line. Empty while nothing
    /// has gone wrong, which is the normal session.</summary>
    public static string PieceStats()
        => (_pieces->Capped == 0 ? "" : $", {_pieces->Capped} WALKS CAPPED")
         + (_pieces->Rings == 0 ? "" : $", {_pieces->Rings} RINGED LISTS")
         + (_pieces->Index == 0 ? "" : $", {_pieces->Index} LINKS REFUSED (index already owned)")
         + (_pieces->Itself == 0 ? "" : $", {_pieces->Itself} SELF-LINKS REFUSED")
         + (_pieces->Dead == 0 ? "" : $", {_pieces->Dead} LINKS REFUSED (record not live)")
         + (_pieces->Owned == 0 ? "" : $", {_pieces->Owned} LINKS REFUSED (piece already owned)")
         + (_pieces->Cycle == 0 ? "" : $", {_pieces->Cycle} LINKS REFUSED (would make a cycle)")
         + (_pieces->Unlink == 0 ? "" : $", {_pieces->Unlink} UNLINKS REFUSED (piece not on the list)");

    /// <summary>Said the first time and at every power of two after it, so a storm costs a handful of lines.</summary>
    private static void Say(long n, string line)
    {
        if ((n & (n - 1)) == 0) Seam.Facade.Log?.Always(line);
    }
}
