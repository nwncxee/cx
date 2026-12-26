using System;
using System.Runtime.InteropServices;
using CX.Engine;
using CX.Framework;

namespace CX.Services.Nui;

/// <summary>
/// <c>model.&lt;key&gt;.still=1</c>: the view is a picture. A doll is built for it, drawn until nothing of it is on its way, and taken
/// down, and the image shows what it drew until a setting or the target's look changes. The stills take turns on
/// <see cref="NuiModelDoll.MaxStillDolls"/> dolls beside the live views' eight, one new doll a frame. Which picture each still shows,
/// whose is drawn next and which pictures are kept is decided in <c>cx_core::nui::stills</c>.
/// </summary>
internal static unsafe partial class NuiModelView
{
    /// <summary>How long a doll stands before its picture is taken: long enough to have left its rest pose for the idle, or to be
    /// <see cref="PoseMs"/> * <see cref="PoseRush"/> (half a second) into a named animation, which it plays that much faster.</summary>
    private const long IdleMs = 120, PoseMs = 200;
    private const float PoseRush = 2.5f;
    /// <summary>Layers in a row drawn with nothing on its way before a picture counts as whole.</summary>
    private const int WholeLayers = 2;
    /// <summary>How long a doll waits for a <c>wear</c> item the client does not know yet, for the last of its textures, and for a first
    /// layer. Past the first two the picture is taken as it is and drawn again later; past the third there is none.</summary>
    private const long WearMs = 1000, PatienceMs = 1500, GiveUpMs = 5000;

    /// <summary>The settings a picture depends on. The others (<c>drag</c>, <c>zoom</c>, <c>vfx</c> and theirs) do nothing on a still, or are the stand-in's.</summary>
    private static readonly string[] StillSettings =
    [
        "target", "wear", "parts", "colors", "anim", "animspeed", "animloop", "bg", "fit", "fitzone", "fitface", "rot", "angle", "dist", "height",
        "yaw", "pitch", "clip", "light", "lightcolor", "lightdir", "lightambient",
    ];

    /// <summary>One still: a NUI image, or with <see cref="Owned"/> a card's or the held image's picture. A NUI image past the live views'
    /// cap is kept here too, not <see cref="Still"/>, because its <c>still</c> line may only be on its way.</summary>
    private sealed class StillData
    {
        /// <summary><see cref="Said"/> before the texture was told what to show.</summary>
        public const uint Unsaid = uint.MaxValue;
        public string Key = "";
        public bool Owned, Still, Stale;
        /// <summary>Not a still, and waiting for one of the live views' slots.</summary>
        public bool WantsLive;
        /// <summary>Its place in the book, -1 for none.</summary>
        public int Row = -1;
        public int Serial, W, H, Epoch = -1;
        public long Seen;
        public IntPtr Nk, Ctrl;
        /// <summary>The image's texture (or the name made for a card's), the picture it was last told to show, and the painted stand-in.</summary>
        public uint Tex, Said = Unsaid, Paint;
        public string StandinName = "", StandinRect = "";
        public Target Tgt;
        /// <summary>The wish its settings make, and the one they make with the look of the creature it copies, read into the rest
        /// (<see cref="Gear"/>: <see cref="GearOf"/>).</summary>
        public ulong Settings, Look, LookOf, Gear;
        public byte[] Info = Array.Empty<byte>(), Values = Array.Empty<byte>();
    }

    /// <summary>One of the dolls the stills take turns on: the view it is now, whose picture it draws and for which wish.</summary>
    private sealed class StillDoll
    {
        public ViewData? View;
        public StillData For = null!;
        public ulong Wish;
        /// <summary>The texture name its view draws into, made once and kept, so the next doll of that size reuses the targets.</summary>
        public uint Tex;
        /// <summary>When it was built, and when it was last dressed.</summary>
        public long Since, Dressed;
    }

    private static bool IsStill(string key) => F(key, "still", 0f) != 0f;

    private static void AddStill(ViewState s, StillData st)
    {
        s.StillsUsed = true;
        s.Stills.Add(st);
        if (st.Still) OpenStill(s, st);
        if (st.Owned) { st.Tex = CX.Alloy.VkTextures.NewName(); st.Said = 0; }
        else Retex(s, st, new NkImage(st.Nk).GlTexture);
    }

    /// <summary>The image's texture is <paramref name="tex"/>: a name an older image may have had, so what it shows is said again.</summary>
    private static void Retex(ViewState s, StillData st, uint tex)
    {
        st.Tex = tex;
        st.Said = StillData.Unsaid;
        if (tex != 0) Supersede(s, st.Serial, tex);
        if (st.Row >= 0) NuiImageSpot.WatchStill(st.Row, tex);
    }

    /// <summary>Give the still a place in the book. False, said once, while there is none.</summary>
    private static bool OpenStill(ViewState s, StillData st)
    {
        st.Row = RustHost.NuiStillOpen();
        if (st.Row >= 0)
        {
            if (!st.Owned) NuiImageSpot.WatchStill(st.Row, st.Tex);
            return true;
        }
        if (s.StillCapSaid) return false;
        s.StillCapSaid = true;
        s.Log?.Always($"NuiModelView: '{st.Key}' not shown yet -- {RustHost.NuiStillMax} still model views are alive already, which is the most there is");
        return false;
    }

    /// <summary>The still leaves the book, and a doll at work on it is taken down.</summary>
    private static void Unbook(ViewState s, StillData st)
    {
        foreach (StillDoll d in s.StillDolls) if (d.View != null && d.For == st) EndStillDoll(d);
        if (st.Row < 0) return;
        NuiImageSpot.WatchStill(st.Row, 0);
        RustHost.NuiStillClose(st.Row);
        st.Row = -1;
    }

    /// <summary>The still is done, and its texture shows its own again.</summary>
    private static void CloseStill(ViewState s, StillData st)
    {
        Unbook(s, st);
        Untell(s, st);
        if (st.Paint != 0) Queue(s, new TexJob(TexOp.Drop, Picture: st.Paint));
        s.Stills.Remove(st);
    }

    /// <summary>The still's texture no longer shows a picture. Said at once when a later image has the name, before that one says what it shows.</summary>
    private static void Untell(ViewState s, StillData st)
    {
        if (st.Tex != 0 && st.Said is not (0 or StillData.Unsaid)) Queue(s, new TexJob(TexOp.Show, Tex: st.Tex));
        st.Said = 0;
    }

    /// <summary>The server made live view <paramref name="v"/> a still: its doll goes, its image stays.</summary>
    private static void ToStill(ViewState s, ViewData v)
    {
        Release(s, v);
        AddStill(s, new StillData
        {
            Key = v.Key, Owned = v.Owned, Still = true, Nk = v.Nk, Ctrl = v.Ctrl, Serial = v.Serial, W = v.W, H = v.H, Seen = v.Seen,
            StandinName = v.StandinName, StandinRect = v.StandinRect,
        });
    }

    /// <summary>The server took <c>still</c> back: the image becomes a live view on <paramref name="slot"/>.</summary>
    private static void ToLive(ViewState s, StillData st, NuiModelDoll.ModelSlot slot)
    {
        CloseStill(s, st);
        s.Views.Add(new ViewData
        {
            Key = st.Key, Slot = slot, Owned = st.Owned, Nk = st.Nk, Ctrl = st.Ctrl, Serial = st.Serial, W = st.W, H = st.H, Seen = st.Seen,
            StandinName = st.StandinName, StandinRect = st.StandinRect,
        });
    }

    /// <summary>Per frame: stills whose image is gone close, the others say what they want to show, the dolls at work go on, the next one
    /// is built, and each image is told the picture it shows.</summary>
    private static void ServeStills(ViewState s, long now)
    {
        int generation = CX.Alloy.GuiPassVk.PictureGeneration, session = ServerPolicy.Session;
        if (generation != s.PictureGeneration || session != s.PictureSession)
        {
            s.PictureGeneration = generation;
            s.PictureSession = session;
            ForgetPictures(s);
        }
        for (int i = s.Stills.Count - 1; i >= 0; i--)
        {
            StillData st = s.Stills[i];
            if (st.Owned ? Lapsed(now, st.Seen) : st.Stale || !Alive(st.Ctrl)) CloseStill(s, st);
        }
        int epoch = ServerPolicy.Epoch;
        for (int i = 0; i < s.Stills.Count;) if (Follow(s, s.Stills[i], epoch)) i++;
        RustHost.NuiStillTakeOver();
        foreach (StillDoll d in s.StillDolls) if (d.View != null) Step(s, d, now);
        StartStill(s, now);
        foreach (StillData st in s.Stills) Tell(s, st);
        for (uint gone = RustHost.NuiStillDropped(); gone != 0; gone = RustHost.NuiStillDropped()) Queue(s, new TexJob(TexOp.Drop, Picture: gone));
    }

    /// <summary>The device that held the pictures is gone, or the server whose settings name them: every still is drawn again.</summary>
    private static void ForgetPictures(ViewState s)
    {
        foreach (StillDoll d in s.StillDolls) if (d.View != null) EndStillDoll(d);
        RustHost.NuiStillLost();
        Queue(s, new TexJob(TexOp.DropAll));
        s.PngPicture = 0;
        foreach (StillData st in s.Stills)
        {
            st.Said = st.Owned ? 0 : StillData.Unsaid;
            if (st.Paint != 0) PaintStandin(s, st);
        }
    }

    /// <summary>Bring the still up to what its server and its target say now. False when it left the list.</summary>
    private static bool Follow(ViewState s, StillData st, int epoch)
    {
        if (!st.Owned)
        {
            uint tex = new NkImage(st.Nk).GlTexture;
            if (tex != st.Tex) Retex(s, st, tex);
            if (tex == 0) return true;
        }
        bool fresh = epoch != st.Epoch;
        st.Epoch = epoch;
        if (fresh)
        {
            bool was = st.Still;
            st.Still = IsStill(st.Key);
            if (was && !st.Still) { Unbook(s, st); st.WantsLive = true; }
        }
        if (!st.Still)
        {
            if (!st.WantsLive) return true;
            NuiModelDoll.ModelSlot? slot = NuiModelDoll.Claim();
            if (slot == null) { SayCap(s, st.Key); return true; }
            ToLive(s, st, slot);
            return false;
        }
        st.WantsLive = false;
        if (fresh) ReadStill(s, st);
        if (st.Row < 0 && !OpenStill(s, st)) return true;
        if (!st.Owned && NuiImageSpot.StillRect(st.Row, out System.Numerics.Vector4 at)) RustHost.NuiStillPlace(st.Row, at);
        RustHost.NuiStillWant(st.Row, WishOf(st));
        return true;
    }

    private static void ReadStill(ViewState s, StillData st)
    {
        st.Tgt = NuiModelTarget.Parse(Policy(st.Key, "target", ""));
        st.Settings = SettingsOf(st.Key, st.W, st.H, st.Tgt);
        if (st.Owned) return;
        string standin = Policy(st.Key, "standin", ""), rect = Policy(st.Key, "standinrect", "");
        if (standin == st.StandinName && rect == st.StandinRect) return;
        st.StandinName = standin;
        st.StandinRect = rect;
        PaintStandin(s, st);
    }

    /// <summary>The stand-in the server names now, as a picture: the image itself was loaded with the one it named then.</summary>
    private static void PaintStandin(ViewState s, StillData st)
    {
        uint[] px = new uint[st.W * st.H];
        if (st.StandinName.Length > 0)
        {
            StandinImage(st.StandinName, st.W, st.H, true, st.StandinRect, st.Key, out uint[] art, out int w, out int h);
            if (w != st.W || h != st.H) { s.Log?.Always($"NuiModelView: stand-in '{st.StandinName}' is {w}x{h}, the view {st.W}x{st.H} -- not applied"); return; }
            px = art;
        }
        if (st.Paint != 0) Queue(s, new TexJob(TexOp.Drop, Picture: st.Paint));
        st.Paint = RustHost.NuiStillOwnPicture + ++s.Painted;
        Queue(s, new TexJob(TexOp.Paint, Px: px, W: st.W, H: st.H, Picture: st.Paint));
    }

    /// <summary>What <paramref name="key"/>'s settings ask a picture of <paramref name="w"/> x <paramref name="h"/> to be. An item named by its object id is one the client looks up, so
    /// a line that names one counts as new each time it is sent.</summary>
    private static ulong SettingsOf(string key, int w, int h, Target target)
    {
        ulong wish = Mix(Mix(0, w), h);
        foreach (string what in StillSettings) wish = RustHost.NuiStillMix(wish, MemoryMarshal.AsBytes(Policy(key, what, "").AsSpan()));
        if (NamesAnId(Policy(key, "wear", ""))) wish = Mix(wish, ServerPolicy.Stamp($"{KeyRoot}{key}.wear"));
        if (target.Kind == TargetKind.Item && NamesAnId(target.Text)) wish = Mix(wish, ServerPolicy.Stamp($"{KeyRoot}{key}.target"));
        return wish;
    }

    private static ulong Mix(ulong wish, int n) => RustHost.NuiStillMix(wish, MemoryMarshal.AsBytes(new ReadOnlySpan<int>(in n)));

    private static bool NamesAnId(string items)
    {
        foreach (string item in NuiModelGear.Items(items))
            if (!item.StartsWith("@look:", StringComparison.Ordinal)) return true;
        return false;
    }

    /// <summary>The wish of the picture the still is to show: its settings, and for a creature its look with them. 0 while it has no one to
    /// show. Allocates only when the look has changed.</summary>
    private static ulong WishOf(StillData st)
    {
        if (st.Tgt.Kind == TargetKind.None) return 0;
        if (!st.Tgt.FollowsCreature) return st.Settings;
        IntPtr who = Resolve(st.Tgt);
        ReadOnlySpan<byte> info = NuiModelDoll.InfoOf(who);
        if (info.IsEmpty) return 0;
        ReadOnlySpan<byte> values = new CNWCObject(who).MaterialParamBytes;
        ulong gear = GearOf(who, info);
        if (st.LookOf == st.Settings && gear == st.Gear && info.SequenceEqual(st.Info) && values.SequenceEqual(st.Values)) return st.Look;
        st.LookOf = st.Settings;
        st.Gear = gear;
        st.Info = info.ToArray();
        st.Values = values.ToArray();
        ulong wish = RustHost.NuiStillMix(st.Settings, MemoryMarshal.AsBytes(new ReadOnlySpan<ulong>(in gear)));
        return st.Look = RustHost.NuiStillMix(RustHost.NuiStillMix(wish, info), values);
    }

    /// <summary>One number for the helmet <paramref name="info"/> names and the items in both hands: which they are, how each looks, and
    /// the helmet's material values, which its copy follows. Allocation-free.</summary>
    private static ulong GearOf(IntPtr who, ReadOnlySpan<byte> info)
    {
        uint helm;
        fixed (byte* record = info) helm = new CCAppearanceInfo((IntPtr)record).HelmId;
        uint right = NuiModelGear.Held(who, NuiModelGear.RightHand), left = NuiModelGear.Held(who, NuiModelGear.LeftHand);
        IntPtr worn = NuiModelGear.Known(helm);
        ulong gear = MixItem(Mix(0, (int)helm), worn);
        if (worn != IntPtr.Zero) gear = RustHost.NuiStillMix(gear, new CNWCItem(worn).AsObject.MaterialParamBytes);
        gear = MixItem(Mix(gear, (int)right), NuiModelGear.Known(right));
        return MixItem(Mix(gear, (int)left), NuiModelGear.Known(left));
    }

    /// <summary>What a copy of <paramref name="item"/> is made from. An item the client does not know yet (zero) adds nothing.</summary>
    private static ulong MixItem(ulong gear, IntPtr item)
    {
        if (item == IntPtr.Zero) return gear;
        var v = new CNWCItem(item);
        gear = RustHost.NuiStillMix(Mix(gear, v.BaseItem), MemoryMarshal.AsBytes(v.Models));
        return Mix(RustHost.NuiStillMix(gear, v.Colors), v.Gender);
    }

    /// <summary>Tell the image which picture it shows: its own, else a painted stand-in, else what it was loaded with.</summary>
    private static void Tell(ViewState s, StillData st)
    {
        if (st.Tex == 0 || st.Stale) return;
        uint picture = st.Row < 0 ? 0 : RustHost.NuiStillShows(st.Row);
        if (picture == 0) picture = st.Paint;
        if (picture == st.Said) return;
        st.Said = picture;
        Queue(s, new TexJob(TexOp.Show, Tex: st.Tex, Picture: picture));
    }

    /// <summary>Build the doll of the still whose turn it is, when one of the stills' dolls is free.</summary>
    private static void StartStill(ViewState s, long now)
    {
        int n = Array.FindIndex(s.StillDolls, static free => free.View == null);
        if (n < 0) return;
        int row = RustHost.NuiStillNext(out ulong wish);
        if (row < 0) return;
        StillData? st = null;
        foreach (StillData c in s.Stills) if (c.Row == row) { st = c; break; }
        if (st == null) { RustHost.NuiStillFailed(row); return; }
        StillDoll d = s.StillDolls[n];
        if (d.Tex == 0) d.Tex = CX.Alloy.VkTextures.NewName();
        var v = new ViewData { Key = st.Key, Slot = NuiModelDoll.ClaimStill(n), Owned = true, OwnTex = d.Tex, W = st.W, H = st.H };
        d.View = v;
        d.For = st;
        d.Wish = wish;
        d.Since = d.Dressed = now;
        Read(s, v);
        v.Vfx = "";
        v.VfxAll = false;
        v.VfxRows = Array.Empty<NuiModelVfx.VfxRow>();
        v.Drag = v.DragYaw = v.ZoomMin = v.ZoomMax = 0f;
        v.ZoomAt = float.NaN;
        v.PoseSpeed = Math.Min(NuiModelPose.MaxSpeed, v.PoseSpeed * PoseRush);
        IntPtr who = Resolve(v.Tgt);
        PlanStill(v, now);
        if ((!v.Tgt.FollowsCreature || who != IntPtr.Zero) && RaiseStill(v, who, d.Tex)) return;
        s.Log?.Info($"NuiModelView: still '{st.Key}' -- no doll could be built for the target");
        FailStill(d);
    }

    /// <summary>Build a still's doll. One that idles is held in the standing animation, and has the engine's idle only when it has no such
    /// animation.</summary>
    private static bool RaiseStill(ViewData v, IntPtr who, uint tex)
    {
        if (!Raise(v, who, false, tex)) return false;
        return v.Pose != PoseMode.Idle || v.Slot.Doll.Creature == IntPtr.Zero || NuiModelPose.Stand(v.Slot.Doll.Model) || Raise(v, who, true, tex);
    }

    private static void PlanStill(ViewData v, long now)
    {
        NuiModelGear.Plan(v.Slot.Gear, v.Wear, now);
        if (NuiModelGear.TakeRefusal(v.Slot.Gear, out string item, out string why)) Refuse(v.Key, "wear", item, why);
    }

    /// <summary>One frame of a doll at work: it is dressed, posed and framed as a live one is, and its picture taken once that is whole.</summary>
    private static void Step(ViewState s, StillDoll d, long now)
    {
        ViewData v = d.View!;
        NuiModelDoll.ModelSlot slot = v.Slot;
        IntPtr who = Resolve(v.Tgt);
        if (!NuiModelDoll.Alive(slot) || (v.Tgt.FollowsCreature && who == IntPtr.Zero)) { FailStill(d); return; }
        PlanStill(v, now);
        if (slot.Doll.Creature != IntPtr.Zero)
        {
            NuiModelGear.Sync(slot.Gear, slot.Doll.Creature, who);
            if (NuiModelGear.TakeDirty(slot.Gear) && Redress(v, who))
            {
                RePose(v);
                if (v.Pose == PoseMode.Idle && !v.BuiltIdle) NuiModelPose.Stand(slot.Doll.Model);
                v.HasBox = false;
                NuiModelGear.Settled(slot.Gear);
                slot.WholeLayers = 0;
                d.Dressed = now;
            }
            if (v.Tgt.FollowsCreature) NuiModelDoll.FollowValues(who, slot.Doll.Creature, ref v.Values);
        }
        NuiModelHelm.FollowValues(slot.Gear.Helm);
        PlayPose(s, v);
        FitCamera(s, v);
        NuiModelDoll.Orbit(slot, Distance(v), Centre(v), ModelTurn(v), v.Yaw, v.Pitch);
        if (now - d.Dressed < (v.Pose == PoseMode.Named ? PoseMs : IdleMs)) return;
        long age = now - d.Since;
        bool whole = slot.WholeLayers >= WholeLayers, waits = slot.Gear.Waiting;
        if (whole && (!waits || age >= WearMs)) TakePicture(s, d, !waits);
        else if (slot.Rendered && age >= PatienceMs) TakePicture(s, d, false);
        else if (age >= GiveUpMs) FailStill(d);
    }

    /// <summary>What the doll drew is the still's picture, and the doll goes. A target that changed its look meanwhile makes it one that is not kept.</summary>
    private static void TakePicture(ViewState s, StillDoll d, bool whole)
    {
        ViewData v = d.View!;
        uint picture = RustHost.NuiStillFinished(d.For.Row, v.W * v.H * sizeof(uint), whole && WishOf(d.For) == d.Wish);
        if (picture != 0) Queue(s, new TexJob(TexOp.Keep, Picture: picture, Slot: v.Slot.Index));
        s.Log?.Info($"NuiModelView: still '{v.Key}' drawn as picture {picture} ({v.W}x{v.H}){(whole ? "" : ", not whole: drawn again")}");
        EndStillDoll(d);
    }

    private static void FailStill(StillDoll d)
    {
        RustHost.NuiStillFailed(d.For.Row);
        EndStillDoll(d);
    }

    /// <summary>The doll is taken down with everything it wears, and its slot is free for the next still.</summary>
    private static void EndStillDoll(StillDoll d)
    {
        NuiModelDoll.Free(d.View!.Slot);
        d.View.Gone = true;
        d.View = null;
    }

    /// <summary>Oracle: hand-written settings, and the still book over its bridge (its rules are tested in <c>cx_core::nui::stills</c>).</summary>
    private static void StillCheck(Checker check)
    {
        ulong Wish(string key, int w = 64) => SettingsOf(key, w, 96, NuiModelTarget.Parse(Policy(key, "target", "")));
        ServerPolicy.Apply("model.t.still=1\nmodel.t.target=player\nmodel.t.parts=head=3\nmodel.u.target=player\nmodel.u.parts=head=3");
        check.Expect(IsStill("t") && !IsStill("u"), "a view is a still when its key says so");
        ulong wish = Wish("t");
        check.Expect(wish != 0 && Wish("u") == wish && Wish("t", 65) != wish, "two keys with the same settings and size want the same picture");
        ServerPolicy.Apply("model.u.drag=1\nmodel.u.zoom=1,2\nmodel.u.vfx=all\nmodel.u.standin=po_x");
        check.Expect(Wish("u") == wish, "a setting a still does not follow leaves the picture as it is");
        ServerPolicy.Apply("model.u.parts=head=4");
        check.Expect(Wish("u") != wish, "another head is another picture");
        ServerPolicy.Apply("model.u.parts=head=3\nmodel.u.wear=@look:00");
        ulong worn = Wish("u");
        ServerPolicy.Apply("model.u.wear=@look:00");
        check.Expect(worn != wish && Wish("u") == worn, "an @look: sent again is the same picture");
        ServerPolicy.Apply("model.u.wear=1f");
        worn = Wish("u");
        ServerPolicy.Apply("model.u.wear=1f");
        check.Expect(Wish("u") != worn, "an item id sent again is looked at again");
        ServerPolicy.Clear();

        int size = Math.Max(Math.Max(EngineLayout.ItemModels, EngineLayout.ItemColors), Math.Max(EngineLayout.ItemBaseItem, EngineLayout.ItemGender)) + 64;
        fixed (byte* mem = new byte[size])
        {
            var item = new CNWCItem((IntPtr)mem);
            ulong bare = MixItem(1, item.Ptr);
            check.Expect(MixItem(1, IntPtr.Zero) == 1 && bare != 1 && MixItem(1, item.Ptr) == bare, "an item adds its look once the client knows it, the same each time");
            item.Models[18] = 258;
            ulong model = MixItem(1, item.Ptr);
            item.Colors[5] = 7;
            check.Expect(model != bare && MixItem(1, item.Ptr) != model, "another model part or colour of the same item is another look");
        }

        int a = RustHost.NuiStillOpen(), b = RustHost.NuiStillOpen();
        RustHost.NuiStillWant(a, wish);
        check.Expect(a >= 0 && b >= 0 && RustHost.NuiStillNext(out ulong next) == a && next == wish && RustHost.NuiStillNext(out _) == -1, "a still that wants a picture is drawn once");
        uint picture = RustHost.NuiStillFinished(a, 64 * 96 * 4, true);
        RustHost.NuiStillWant(b, wish);
        check.Expect(picture is not 0 and < RustHost.NuiStillOwnPicture && RustHost.NuiStillShows(a) == picture && RustHost.NuiStillShows(b) == picture, "and its picture serves the next still that wants it");
        RustHost.NuiStillPlace(a, new System.Numerics.Vector4(10, 20, 64, 96));
        RustHost.NuiStillClose(a);
        a = RustHost.NuiStillOpen();
        RustHost.NuiStillWant(a, wish + 1);
        RustHost.NuiStillPlace(a, new System.Numerics.Vector4(10, 20, 64, 96));
        RustHost.NuiStillTakeOver();
        check.Expect(RustHost.NuiStillShows(a) == picture, "a still that opens where one closed shows that one's picture first");
        RustHost.NuiStillLost();
        check.Expect(RustHost.NuiStillShows(a) == 0 && RustHost.NuiStillShows(b) == 0 && RustHost.NuiStillDropped() == 0, "a lost device takes every picture");
        RustHost.NuiStillClose(a);
        RustHost.NuiStillClose(b);
    }
}
