using System;
using System.Runtime.CompilerServices;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Db;
using CX.Engine;
using CX.Framework;

namespace CX.Alloy.Seam;

/// <summary>The <c>CAurPart*</c> the seam hands the game, and the one Part vtable behind it. The game never
/// walks a part tree: the only <c>Part*</c> it holds is what <c>Gob::GetPart(name)</c> returned, and all it
/// does with it is a VIRTUAL call through <c>Part</c> vtable slot 4 -- <c>Part::GetWorld</c>, dumped from
/// <c>_ZTV4Part</c> @0x186b2b8 -- so a shell is real memory: a CX header plus a vptr, one per (object, part).</summary>
public static unsafe class PartShell
{
    private const ulong Magic = 0x5452_4150_5F58_43;   // not-an-offset: "CX_PART"
    /// <summary>Which slot <c>Part::GetWorld</c> is, from the measured <c>vtbl.GetWorld</c> row: Linux
    /// <c>+0x20</c> (slot 4), Windows <c>+0x18</c> (slot 3, the collapsed destructor pair). Read off the row
    /// rather than derived as "Linux minus one", so the number is this build's measurement on both OSes.</summary>
    private static int GetWorldSlot => RustHost.P17SmPartGetWorldSlot(CX.Framework.EngineLayout.PartGetWorldSlot);
    /// <summary>Slots built. The game reaches only slot 4; the rest are the shared refusal, and the engine's
    /// own Part code never runs. 16 covers every slot any observed caller indexes.</summary>
    private const int Slots = 16;

    [StructLayout(LayoutKind.Sequential)]
    private struct Head
    {
        public ulong Magic;
        public uint ObjId;
        public int Part;
        public nint Next;
        /// <summary>The frame this shell was retired, for the quarantine.</summary>
        public uint RetiredAt;
        public uint Pad;
    }

    /// <summary>The Part vtable's one allocation, on the boundary an address point is taken on. Empty until
    /// <see cref="Build"/> has filled it, and emptied again when it refuses to.</summary>
    private static NativeBuffer<nint> _block;
    /// <summary>The built table's address point -- the value a shell's vptr carries -- or 0 while none is
    /// built. The two words before it are the Itanium prefix.</summary>
    private static nint Table => _block.Length == 0 ? 0 : (nint)Unsafe.AsPointer(ref _block[PrefixWords]);
    /// <summary>The Itanium prefix before an address point: offset-to-top, then a null typeinfo.</summary>
    private const int PrefixWords = 2;
    /// <summary>The boundary an address point is taken on.</summary>
    private const int PointAlign = 64;

    /// <summary>Part shells alive, for the period line.</summary>
    public static long Alive => RustHost.P17SmCensusSnapshot().PartAlive;

    /// <summary>Build the Part vtable. Called by the seam once the facade tables exist.</summary>
    internal static void Build()
    {
        if (Table != 0) return;
        if (!_block.TakeAligned(PrefixWords + Slots, PointAlign))
        {
            Facade.Log?.Always("seam: no memory for the Part vtable -- GetPart will refuse");
            return;
        }
        Span<nint> slots = _block.Span[PrefixWords..];
        nint refuse = (nint)(delegate* unmanaged<nint, nint>)&Refuse;
        for (int i = 0; i < Slots; i++) slots[i] = refuse;
        int world = GetWorldSlot;
        // 0 is what an unresolved row reads as, and GetWorld is never slot 0 (the destructor is, on both
        // OSes), so 0 and anything past the table are the same refusal.
        if (world <= 0 || world >= Slots)
        {
            Facade.Log?.Always($"seam: Part::GetWorld resolves to slot {world} (vtbl.GetWorld = "
                             + $"{CX.Framework.EngineLayout.PartGetWorldSlot}), which is not a slot of the "
                             + $"{Slots}-slot Part table -- GetPart refuses rather than build a wrong table");
            _block.Free();
            return;
        }
        slots[world] = (nint)(delegate* unmanaged<nint, nint, nint, void>)&GetWorld;
    }

    /// <summary>The <c>CAurPart*</c> for part <paramref name="part"/> of <paramref name="obj"/>, minted once
    /// and kept for the object's life so the game's stored copies stay valid; 0 when it cannot be had.</summary>
    public static nint For(DbId obj, int part)
    {
        if (part < 0 || Table == 0 || !SceneDb.Objects.Valid(obj)) return 0;
        for (nint p = SceneDb.ObjSeamPartShells[obj.Index]; p != 0; p = Headroom<Head>.Header(p)->Next)
            if (Headroom<Head>.Header(p)->Part == part) return p;
        void* block = TakeSpare();
        bool fromSpare = block != null;
        if (block == null) block = NativeMemory.AlignedAlloc(BlockBytes, BlockAlign);
        if (block == null) { Facade.Log?.Always("seam: no memory for a Part shell -- GetPart refused"); return 0; }
        nint shell = Headroom<Head>.PayloadOf(block);
        Head* h = (Head*)block;
        h->Magic = Magic;
        h->ObjId = obj.Value;
        h->Part = part;
        h->Next = SceneDb.ObjSeamPartShells[obj.Index];
        h->RetiredAt = 0;
        *(nint*)shell = Table;
        SceneDb.ObjSeamPartShells[obj.Index] = shell;
        RustHost.P17SmPartNoteAlloc(fromSpare);
        return shell;
    }

    /// <summary>Snapshot every live Part shell on <paramref name="obj"/> with its current model node name and
    /// LOD tree index so <see cref="Rebind"/> can keep external engine <c>CAurPart*</c> pointers valid across a
    /// tree rebuild without colliding across LOD alternates.</summary>
    internal static System.Collections.Generic.List<(nint Shell, string NodeName, byte LodTree)> Snapshot(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return new System.Collections.Generic.List<(nint, string, byte)>();
        return SnapshotForPartRange(obj, obj, SceneDb.ObjPartFirst[obj.Index], SceneDb.ObjPartCount[obj.Index]);
    }

    /// <summary>Extract shells seated on <paramref name="hostObj"/> whose part falls in <paramref name="partOwnerObj"/>'s
    /// part slice [<paramref name="first"/>, <paramref name="first"/> + <paramref name="count"/>), leaving foreign-owned
    /// shells intact in <paramref name="hostObj"/>'s linked list.</summary>
    internal static System.Collections.Generic.List<(nint Shell, string NodeName, byte LodTree)> SnapshotForPartRange(
        DbId hostObj, DbId partOwnerObj, int first, int count)
    {
        var list = new System.Collections.Generic.List<(nint Shell, string NodeName, byte LodTree)>();
        if (!SceneDb.Objects.Valid(hostObj) || !SceneDb.Objects.Valid(partOwnerObj)) return list;
        int hostIdx = hostObj.Index;
        nint keepHead = 0, keepTail = 0;
        nint p = SceneDb.ObjSeamPartShells[hostIdx];
        while (p != 0)
        {
            Head* h = Headroom<Head>.Header(p);
            nint next = h->Next;
            int part = h->Part;
            bool inRange = RustHost.P17SmPartInRange(part, first, count);
            (string NodeName, byte LodTree, uint PartOwnerObj) parked = default;
            bool matchesParked = part < 0 && _pool.ParkedMeta.TryGetValue(p, out parked) && parked.PartOwnerObj == partOwnerObj.Value;
            bool belongsForeign = !inRange && !matchesParked
                && ((uint)part < (uint)SceneDb.PartObj.Length
                    && !SceneDb.PartObj[part].IsNull
                    && SceneDb.PartObj[part].Value != partOwnerObj.Value);
            bool extract = matchesParked || (part >= 0 && (inRange || (hostObj.Value == partOwnerObj.Value && !belongsForeign)));
            if (!extract)
            {
                h->Next = 0;
                if (keepTail == 0) keepHead = p;
                else Headroom<Head>.Header(keepTail)->Next = p;
                keepTail = p;
            }
            else
            {
                h->Next = 0;
                string nodeName = "";
                byte lodTree = 0;
                if (matchesParked)
                {
                    nodeName = parked.NodeName;
                    lodTree = parked.LodTree;
                    _pool.ParkedMeta.Remove(p);
                }
                else if (inRange)
                {
                    lodTree = SceneDb.PartLodTree[part];
                    Mdl.ModelDef? pm = SceneDb.PartModel[part];
                    int ni = SceneDb.PartNode[part];
                    if (pm != null && (uint)ni < (uint)pm.Nodes.Length) nodeName = pm.Nodes[ni].Name;
                }
                list.Add((p, nodeName, lodTree));
            }
            p = next;
        }
        SceneDb.ObjSeamPartShells[hostIdx] = keepHead;
        return list;
    }

    /// <summary>Re-seat saved shells onto matching rebuilt parts of <paramref name="obj"/>, parking any whose
    /// node disappeared (Part = -1) until <see cref="FreeAll"/>, and update <paramref name="facadeShell"/>'s root part pointer.</summary>
    internal static void Rebind(DbId obj, System.Collections.Generic.List<(nint Shell, string NodeName, byte LodTree)> saved, nint facadeShell)
        => RebindForPartRange(obj, obj, saved, facadeShell);

    /// <inheritdoc cref="SnapshotForPartRange"/>
    internal static void RebindForPartRange(
        DbId hostObj, DbId partOwnerObj,
        System.Collections.Generic.List<(nint Shell, string NodeName, byte LodTree)> saved, nint facadeShell)
    {
        if (!SceneDb.Objects.Valid(hostObj) || !SceneDb.Objects.Valid(partOwnerObj)) return;
        int hostIdx = hostObj.Index, ownerIdx = partOwnerObj.Index;
        int first = SceneDb.ObjPartFirst[ownerIdx], count = SceneDb.ObjPartCount[ownerIdx];
        bool[]? consumed = count > 0 ? new bool[count] : null;
        nint activeHead = SceneDb.ObjSeamPartShells[hostIdx];
        foreach (var (shell, name, lodTree) in saved)
        {
            Head* h = Headroom<Head>.Header(shell);
            int matchedOffset = -1;
            if (count > 0 && consumed != null && !string.IsNullOrEmpty(name))
            {
                for (int pass = 0; pass < 2 && matchedOffset < 0; pass++)
                {
                    for (int k = 0; k < count; k++)
                    {
                        if (consumed[k]) continue;
                        int pk = first + k;
                        if (pass == 0 && SceneDb.PartLodTree[pk] != lodTree) continue;
                        Mdl.ModelDef? pm = SceneDb.PartModel[pk];
                        int ni = SceneDb.PartNode[pk];
                        if (pm != null && (uint)ni < (uint)pm.Nodes.Length
                            && string.Equals(pm.Nodes[ni].Name, name, StringComparison.OrdinalIgnoreCase))
                        {
                            matchedOffset = k;
                            break;
                        }
                    }
                }
            }
            if (matchedOffset >= 0 && consumed != null)
            {
                consumed[matchedOffset] = true;
                h->Part = first + matchedOffset;
                _pool.ParkedMeta.Remove(shell);
                h->Next = activeHead;
                activeHead = shell;
            }
            else
            {
                // Keep unmatched shells parked on activeHead (Part = -1) while the host lives
                // so retiring/quarantining doesn't orphan external Part pointers across hot-reloads.
                h->Part = -1;
                _pool.ParkedMeta[shell] = (name, lodTree, partOwnerObj.Value);
                h->Next = activeHead;
                activeHead = shell;
            }
        }
        SceneDb.ObjSeamPartShells[hostIdx] = activeHead;
        if (facadeShell != 0)
            new Gob(facadeShell).PartTree = count > 0 ? new Part(For(partOwnerObj, first)) : default;
    }

    /// <summary>Which part of which object a <c>CAurPart*</c> the game handed back stands for.</summary>
    public static bool Resolve(nint self, out DbId obj, out int part)
    {
        obj = default; part = -1;
        if (self == 0) return false;
        Head* h = Headroom<Head>.Header(self);
        if (h->Magic != Magic) return false;
        obj = new DbId(h->ObjId);
        part = h->Part;
        return part >= 0 && SceneDb.Objects.Valid(obj);
    }

    /// <summary>Retire every Part shell of <paramref name="obj"/>: QUARANTINED when the object was only ever in
    /// world scenes, else <see cref="Held"/>; never freed at once. The game keeps a <c>CAurPart*</c> for a behaviour's life (<c>CAurBehaviorSubwindow</c>
    /// +0x30/+0x38, <c>CAurBehaviorAttach</c> +0x30) and calls <c>Part::GetWorld</c> through it every frame, so a
    /// freed shell is a wild vptr; a retired one keeps vptr and header and answers the identity transform.</summary>
    public static void FreeAll(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        nint p = SceneDb.ObjSeamPartShells[obj.Index];
        SceneDb.ObjSeamPartShells[obj.Index] = 0;
        bool hold = RustHost.P17SmPartRetirePolicy(SceneDb.ObjSceneKinds[obj.Index]) == RustHost.SmPartRetireHold;
        uint frameNow = SeamShell.FrameNo;
        while (p != 0)
        {
            Head* h = Headroom<Head>.Header(p);
            nint next = h->Next;
            _pool.ParkedMeta.Remove(p);
            h->ObjId = 0;                      // retired: Resolve fails, GetWorld takes the poison path
            h->RetiredAt = frameNow;
            RustSmPow2Count retired = RustHost.P17SmPartNoteRetire(hold);
            // Held blocks stay readable for GetWorld forever, so the link must not name a block that gets freed.
            if (hold)
            {
                h->Next = 0;
                if (retired.ShouldLog != 0) SeamShell.NoteHeld("part shells", retired.Count);
                p = next;
                continue;
            }
            h->Next = _pool.Quarantine;
            _pool.Quarantine = p;
            p = next;
        }
        Drain();
    }

    /// <summary>Move the quarantined part shells whose window has passed to the spare list. Called at every
    /// retire and from the frame tick, so the quarantine cannot grow without bound while shells keep dying.</summary>
    internal static void Drain()
    {
        nint keep = 0;
        nint p = _pool.Quarantine;
        uint frameNow = SeamShell.FrameNo;
        while (p != 0)
        {
            Head* h = Headroom<Head>.Header(p);
            nint next = h->Next;
            if (RustHost.P17SmQuarantineElapsed(frameNow, h->RetiredAt))
            {
                h->Magic = 0;
                h->Next = _pool.Spare;
                _pool.Spare = p;
                RustHost.P17SmPartNoteDrainToSpare();
            }
            else { h->Next = keep; keep = p; }
            p = next;
        }
        _pool.Quarantine = keep;
    }

    /// <summary>One shell's block: its header and the vptr word, on the boundary the header is laid out for.</summary>
    internal static nuint BlockBytes => (nuint)(Headroom<Head>.Size + sizeof(nint));
    internal const nuint BlockAlign = 16;

    /// <summary>The block of the shell that left the quarantine last, or null when none is spare.</summary>
    private static void* TakeSpare()
    {
        nint p = _pool.Spare;
        if (p == 0) return null;
        Head* h = Headroom<Head>.Header(p);
        _pool.Spare = h->Next;
        return h;
    }

    /// <summary>The quarantine, and the spares past it that <see cref="For"/> mints from before the heap, so reuse
    /// never waits on the platform allocator's order and a held shell, never on the list, is never handed out.
    /// ponytail: the spares stay at the session's high-water mark; a cap that frees past it would bound them.</summary>
    internal sealed class PoolState
    {
        internal nint Quarantine, Spare;
        internal readonly System.Collections.Generic.Dictionary<nint, (string NodeName, byte LodTree, uint PartOwnerObj)> ParkedMeta = new();
    }
    private static readonly PoolState _pool = new();

    /// <summary>Retired part shells past their quarantine, waiting to be minted again.</summary>
    public static long Spares => RustHost.P17SmCensusSnapshot().PartSpares;

    /// <summary>Part shells held past their object's death, waiting out the quarantine.</summary>
    public static long Quarantined => RustHost.P17SmCensusSnapshot().PartQuarantined;

    /// <summary>Retired part shells whose object was ever in a GUI scene or never in any: a GUI layout takes its
    /// <c>Part*</c> before the join and keeps it past the death, so no later part may sit at its address.
    /// ponytail: held for the session; a GUI-only part pool would let them be reused safely.</summary>
    public static long Held => RustHost.P17SmCensusSnapshot().PartHeld;

    /// <summary><c>Part::GetWorld(Vector&amp;, Quaternion&amp;)</c>: both out-params are references, so they
    /// are pointers on both ABIs and the slot needs no per-OS form. The engine initialises them to
    /// (0,0,0) and the identity quaternion first and only then composes, so a refusal here is the engine's own
    /// "no transform" answer rather than untouched caller memory.</summary>
    [UnmanagedCallersOnly]
    private static void GetWorld(nint self, nint outPos, nint outRot)
    {
        if (outPos != 0) { float* p = (float*)outPos; p[0] = 0f; p[1] = 0f; p[2] = 0f; }
        if (outRot != 0) { float* q = (float*)outRot; q[0] = 1f; q[1] = 0f; q[2] = 0f; q[3] = 0f; }
        if (!Resolve(self, out DbId obj, out int part))
        {
            // A retired part shell, or one whose object died: the out-params keep the identity the engine
            // seeds, and the call is named once so a behaviour still driving a dead attachment is visible.
            if (self != 0)
            {
                Head* h = Headroom<Head>.Header(self);
                if (h->Magic == Magic && h->ObjId == 0)
                {
                    RustSmPow2Count ad = RustHost.P17SmPartNoteAfterDeath();
                    if (ad.ShouldLog != 0)
                        Facade.Log?.Always($"seam: Part::GetWorld on a RETIRED part shell 0x{self:x} -- the game is still "
                                         + $"driving an attachment whose object died; answered the identity ({ad.Count} so far)");
                }
            }
            return;
        }
        if ((uint)part >= (uint)SceneDb.MaxParts || !SceneDb.Parts.LiveAt(part)) return;
        DbAnim.ComposeFor(obj);
        Matrix4x4 m = SceneDb.PartWorld[part];
        if (outPos != 0) { float* p = (float*)outPos; p[0] = m.M41; p[1] = m.M42; p[2] = m.M43; }
        if (outRot == 0) return;
        // UNIT, out of the UNSCALED basis: a composed matrix's rows are `s` times a rotation's, and a GUI
        // panel scales its controls -- so decomposing it as it stands hands the caller a quaternion of norm
        // sqrt(s), which the attach behaviours then write into the owner's placement and scale a second time.
        Quaternion r = DbAnim.RotOf(m);
        // The engine's Quaternion is (x, y, z, w) in memory: Gob::GetOrientation @0x4446a0 reads +0xb4..+0xc0
        // as two movq, and Part::GetWorld seeds (1,0,0,0) -- w first is the IDENTITY's one non-zero, which is
        // x in that order only if the layout were (w,x,y,z). It is: the seed writes 0x3f800000 at [0].
        float* o = (float*)outRot;
        o[0] = r.W; o[1] = r.X; o[2] = r.Y; o[3] = r.Z;
    }

    /// <summary><c>Part::GetWorld</c> calls that arrived on a retired shell.</summary>
    public static long AfterDeath => RustHost.P17SmCensusSnapshot().PartAfterDeath;

    [UnmanagedCallersOnly]
    private static nint Refuse(nint self)
    {
        Facade.Log?.Always($"seam: a Part slot the game was not expected to reach was called on 0x{self:x}; returned zero");
        return 0;
    }
}
