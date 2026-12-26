using System;
using System.Collections.Generic;
using System.Globalization;
using System.Text;
using CX.Engine;
using CX.Framework;
using CX.Services.Radial;

namespace CX.Services.Nui;

/// <summary>
/// <c>"@model:&lt;key&gt;"</c> as any NUI image shows a live model: a throwaway copy of a creature the server names, drawn every
/// frame by Alloy into the image's texture, so NUI draws it like any other -- and not at all in a session Alloy stood down.
/// What the view shows is the server's, by policy keys under <c>model.&lt;key&gt;.</c> (<c>docs/ui-policy-contract.md</c>). Up to
/// <see cref="NuiModelDoll.MaxViews"/> live at once, a doll each. A card or the held image shows one through <see cref="Show"/>.
/// A key with <c>still=1</c> is a picture drawn once instead (<c>NuiModelView.Still.cs</c>).
/// </summary>
internal static unsafe partial class NuiModelView
{
    private const string KeyRoot = "model.";
    private const int DefaultSize = 256, MaxSize = 1024, MaxKey = 48;
    /// <summary>The camera a view has until its server says otherwise: the view angle in degrees, the distance from and height above the creature in metres.</summary>
    private const float DefaultAngle = 30f, DefaultDist = 4f, DefaultHeight = 0.9f;
    /// <summary>The farthest a camera may be from the creature, the widest view angle and the highest it may stand, in metres or degrees.</summary>
    private const float MaxDist = 1000f, MaxAngle = 170f, MaxHeight = 1000f;
    /// <summary>The most degrees a pixel of drag may turn the doll.</summary>
    private const float MaxDrag = 10f;
    /// <summary>The range of a positive <c>fit</c>, the room the framing leaves round the model.</summary>
    private const float MinFitPad = 0.1f, MaxFitPad = 10f;
    /// <summary><c>SDL_BUTTON_LMASK</c> in <c>SDL_GetMouseState</c>'s answer.</summary>
    private const uint SdlLeftMask = 1;

    /// <summary>How long a card's or the held image's view outlives the last frame that asked for it, so a pointer moving back onto an
    /// element finds the doll still built.</summary>
    internal const long LingerMs = 1500;

    /// <summary>One view: its doll's slot, the NUI image's pointers (read, never owned) or the texture CX made for it, and what the server last declared.</summary>
    private sealed class ViewData
    {
        public string Key = "";
        public NuiModelDoll.ModelSlot Slot = null!;
        public bool Owned;
        /// <summary>When the image was loaded (a later one has a larger number), and whether a later image has taken its texture.</summary>
        public int Serial;
        public bool Stale;
        /// <summary>Volatile: written where the views draw, which with a render thread is not the game thread.</summary>
        public volatile uint OwnTex;
        public long Seen;
        public IntPtr Nk, Ctrl;
        public int W = DefaultSize, H = DefaultSize;
        public uint[]? Standin;
        public string StandinName = "";
        public int Epoch = -1;
        public uint Target;
        public float Angle = DefaultAngle, Yaw, Drag, Pitch;
        /// <summary>The camera's distance and height the server fixed, or null while the framing (or the default, with <c>fit</c> off) decides.</summary>
        public float? Dist, Height;
        public float ClipNear = NuiModelLook.DefaultNear, ClipFar = NuiModelLook.DefaultFar;
        /// <summary>The nearest and farthest distance a scroll may move the camera to (both 0 = no zoom), the metres a notch moves it, and
        /// where the player has put it (NaN = still at <see cref="Dist"/>).</summary>
        public float ZoomMin, ZoomMax, ZoomStep = NuiModelLook.DefaultZoomStep, ZoomAt = float.NaN;
        /// <summary>The range the player's drag turn stays in (both 0 with <see cref="HasTurnRange"/> false = free).</summary>
        public float TurnMin, TurnMax;
        public bool HasTurnRange, MuteVfx, WornMuted;
        public bool Built, WasRendered, BuildFailed;
        /// <summary>Its texture is queued to be made, and it has been released (a queued make then does nothing).</summary>
        public bool TexQueued, Gone;
        /// <summary>The server's <c>parts</c> or <c>colors</c> changed since the doll was last dressed.</summary>
        public bool Restyled;
        /// <summary>What <c>target</c> names, what the built doll was made from, and whether it plays the creature's idle (<see cref="PoseMode.Idle"/>).</summary>
        public Target Tgt, BuiltTgt;
        public bool BuiltIdle;
        /// <summary>The <c>anim</c> mode, the animation it names, its <c>animspeed</c> and <c>animloop</c>, and the form last played (null = none on this doll yet).</summary>
        public PoseMode Pose = PoseMode.Idle;
        public string PoseName = "";
        public float PoseSpeed = 1f;
        public bool PoseLoop = true;
        public PoseForm? Played;
        /// <summary>Is the doll framed from its bounds where the server fixes no <c>dist</c> or <c>height</c> (unless <c>fit</c> is 0), and the framing found.</summary>
        public bool Fit = true, HasBox, Measured;
        public float FitPad = 1f, ZoneLo, ZoneHi;
        /// <summary>The server asks for the face, it is still to be looked for on this doll, and the box it was found in.</summary>
        public bool FitFace, FaceDue, HasFace;
        public System.Numerics.Vector3 FaceMin, FaceMax;
        /// <summary>The union of the model's bounds over every frame since it was built, which an animation can only widen.</summary>
        public System.Numerics.Vector3 BoxMin, BoxMax;
        public float FitDist = DefaultDist;
        /// <summary>The point of the model, in its own space, the framing looks at; the server's <c>rot</c>, and the turn that stands an item up.</summary>
        public System.Numerics.Vector3 FitCentre = new(0f, 0f, DefaultHeight);
        public System.Numerics.Quaternion Rot = System.Numerics.Quaternion.Identity, Stand = System.Numerics.Quaternion.Identity;
        public string Wear = "", StandinRect = "", Vfx = "";
        /// <summary>The <see cref="ServerPolicy.Stamp"/> of the <c>wear</c> line when it was last read, so a re-sent line is read again.</summary>
        public int WearStamp;
        public NuiModelVfx.VfxRow[] VfxRows = Array.Empty<NuiModelVfx.VfxRow>();
        /// <summary><c>vfx</c> is <c>all</c>: the doll wears what the target shows, tracked in <see cref="Mirror"/>.</summary>
        public bool VfxAll;
        public readonly NuiModelVfx.Mirror Mirror = new();
        public byte[] Info = Array.Empty<byte>();
        /// <summary>The material values the doll's creature was last given.</summary>
        public byte[] Values = Array.Empty<byte>();
        /// <summary>The player's own turn on top of the server's <see cref="Yaw"/>, and the press that is turning it. <see cref="Drag"/> is the
        /// server's degrees a pixel, 0 for no drag.</summary>
        public float DragYaw;
        public bool Dragging;
        public int LastX;
    }

    /// <summary>A named animation as the server asked for it: what <see cref="PoseDue"/> compares, field by field.</summary>
    private readonly record struct PoseForm(string Name, float Speed, bool Loop);

    private sealed class ViewState
    {
        public bool Ready, CapSaid;
        public int Serials;
        public ExtenderLog? Log;
        public readonly List<ViewData> Views = new();
        /// <summary>Texture work for the context that draws the views, and how much of it is waiting.</summary>
        public readonly List<TexJob> Jobs = new();
        public volatile int JobN;
        public string PendingKey = "";
        public uint[]? PendingPixels;
        public int PendingW, PendingH;
        public string PendingStandin = "";
        /// <summary>The still views, the dolls they are drawn with, and what the pictures there are now belong to.</summary>
        public readonly List<StillData> Stills = new();
        public readonly StillDoll[] StillDolls = new StillDoll[NuiModelDoll.MaxStillDolls];
        public bool StillsUsed, StillCapSaid;
        public int PictureGeneration = -1, PictureSession = -1;
        public uint Painted;
        /// <summary>The texture name <see cref="ShowPng"/> shows its PNG under, and the picture there now.</summary>
        public uint PngTex, PngPicture;
        public int PngGeneration;

        public ViewState() { for (int i = 0; i < StillDolls.Length; i++) StillDolls[i] = new StillDoll(); }
    }

    private static readonly ViewState _s = new();

    internal static void Init(ExtenderLog log, HookService hooks)
    {
        _s.Log = log;
        if (!CX.Alloy.Renderer.OnVulkan)
        {
            log.Always("NuiModelView: Alloy is not drawing this session, and a model view is Alloy's to draw -- no model view "
                     + "draws and the modelview capability is withdrawn, so a server that asks for one is told so at login");
            return;
        }
        _s.Ready = NuiModelDoll.Init(log);
        NuiModelGear.Init(log);
        NuiModelTarget.Init(log);
        NuiModelBounds.Init(log);
        NuiModelVfx.Init(log, hooks);
        if (!_s.Ready) { log.Always("NuiModelView: the engine pieces did not resolve -- no model views"); return; }
        Capabilities.Register("modelview", 11, static () => _s.Ready && NuiKnobs.Enabled.V && NuiKnobs.ModelView.V);
        NuiKnobs.Enabled.Changed += Capabilities.Refresh;
        NuiKnobs.ModelView.Changed += Capabilities.Refresh;
        FrameRegistry.Global.Register(FramePhase.PrePresent, 1, Frame, "NuiModelView.frame", log);
    }

    /// <summary>Is this nk_loadimg name a model view's?</summary>
    internal static bool IsModelName(byte* s)
    {
        for (int i = 0; i < ImageNames.Model.Length; i++) if (s[i] != (byte)ImageNames.Model[i]) return false;
        return s[ImageNames.Model.Length] != 0;
    }

    private static string KeyOf(byte* s)
    {
        var sb = new StringBuilder();
        for (int i = ImageNames.Model.Length; s[i] != 0 && sb.Length < MaxKey; i++) sb.Append((char)s[i]);
        return sb.ToString();
    }

    private static string Policy(string key, string what, string def) => ServerPolicy.Str($"{KeyRoot}{key}.{what}", def);

    private static float F(string key, string what, float def) => ServerPolicy.Float($"{KeyRoot}{key}.{what}", def);

    /// <summary>A number setting clamped into <paramref name="lo"/>..<paramref name="hi"/>; one that is not a finite number is recorded and the default stands.</summary>
    private static float Number(string key, string what, float def, float lo, float hi) => Math.Clamp(F(key, what, def), lo, hi);

    /// <summary>A number setting the view may go without: null when it is unset or not a finite number (recorded), so the view
    /// decides as if the server had not sent it; else clamped into <paramref name="lo"/>..<paramref name="hi"/>.</summary>
    private static float? Optional(string key, string what, float lo, float hi)
    {
        float f = F(key, what, float.NaN);
        return float.IsNaN(f) ? null : Math.Clamp(f, lo, hi);
    }

    /// <summary>The server's <c>yaw</c>, wrapped into one turn.</summary>
    private static float Yaw(string key) => F(key, "yaw", 0f) % 360f;

    /// <summary>A model setting the view could not use: recorded for <c>/policy</c> when it holds text, and the default stands.</summary>
    private static void Refuse(string key, string what, string raw, string reason)
    {
        if (raw.Length > 0) PolicyRefusals.Add(RefusalKind.Model, $"{KeyRoot}{key}.{what}", raw, reason);
    }

    private static bool PairOf(string key, string what, float lo, float hi, out float a, out float b)
    {
        string raw = Policy(key, what, "");
        bool ok = NuiModelLook.Pair(raw, lo, hi, out a, out b);
        if (!ok) Refuse(key, what, raw, $"needs 'min,max' inside {lo}..{hi}, min not above max");
        return ok;
    }

    /// <summary>The camera's <c>clip</c>, each end clamped; the default, and recorded, when it is unreadable or <c>near</c> is not below <c>far</c>.</summary>
    private static bool Clip(string key, out float near, out float far)
    {
        near = NuiModelLook.DefaultNear;
        far = NuiModelLook.DefaultFar;
        if (!PairOf(key, "clip", NuiModelLook.MinNear, NuiModelLook.MaxFar, out float n, out float f)) return false;
        if (n >= f) { Refuse(key, "clip", Policy(key, "clip", ""), "needs near below far"); return false; }
        near = n;
        far = f;
        return true;
    }

    /// <summary>The <c>fitzone</c> slice; none (both 0), and recorded, when it is unreadable or has no height.</summary>
    private static bool Zone(string key, out float lo, out float hi)
    {
        if (!PairOf(key, "fitzone", 0f, 1f, out lo, out hi)) return false;
        if (lo < hi) return true;
        Refuse(key, "fitzone", Policy(key, "fitzone", ""), "needs lo below hi");
        lo = hi = 0f;
        return false;
    }

    /// <summary>Record a <c>light</c> that is neither <c>engine</c> nor <c>server</c>, and a server light's settings that do not read.</summary>
    private static void CheckLight(string key)
    {
        string mode = Policy(key, "light", "").Trim();
        if (mode == "server")
        {
            CheckColour(key, "lightcolor");
            CheckTriple(key, "lightdir", -NuiModelLook.MaxDir, NuiModelLook.MaxDir);
            CheckColour(key, "lightambient");
        }
        else if (mode is not ("" or "engine")) Refuse(key, "light", mode, "needs 'engine' or 'server'");
    }

    private static void CheckColour(string key, string what)
    {
        string raw = Policy(key, what, "");
        if (raw.Length > 0 && !NuiModelLook.Colour(raw, out _)) Refuse(key, what, raw, "needs '#RRGGBB', '#RRGGBBAA' or 'r,g,b'");
    }

    private static void CheckTriple(string key, string what, float lo, float hi)
    {
        string raw = Policy(key, what, "");
        if (raw.Length > 0 && !NuiModelLook.Triple(raw, lo, hi, out _)) Refuse(key, what, raw, "needs three numbers 'x,y,z'");
    }

    /// <summary>The <c>size</c> policy as <paramref name="w"/> and <paramref name="h"/>. False, with the default size, when it is missing or refused.</summary>
    private static bool TrySize(string key, out int w, out int h)
    {
        string v = Policy(key, "size", "");
        int x = v.IndexOf('x');
        if (x > 0 && int.TryParse(v.AsSpan(0, x), out w) && int.TryParse(v.AsSpan(x + 1), out h)
            && w is > 0 and <= MaxSize && h is > 0 and <= MaxSize) return true;
        Refuse(key, "size", v, $"needs '<w>x<h>', each 1-{MaxSize}");
        w = h = DefaultSize;
        return false;
    }

    /// <summary>nk_loadimg asks for the image: make the TGA it will load, the stand-in at its own size or a transparent
    /// one. A declaration that lands later is applied to the live texture by <see cref="Frame"/>.</summary>
    internal static bool Prepare(byte* resref)
    {
        if (!_s.Ready) return false;
        DropExpired(KeyOf(resref));
        if (!NuiKnobs.Enabled.V || !NuiKnobs.ModelView.V)
        {
            _s.PendingKey = "";
            NuiItemIcons.ModelImage(default, 1, 1, false, default, "", out _, out _, out _);
            return true;
        }
        string key = KeyOf(resref);
        bool sized = TrySize(key, out int w, out int h);
        string standin = Policy(key, "standin", "");
        StandinImage(standin, w, h, sized, Policy(key, "standinrect", ""), key, out uint[] px, out int pw, out int ph);
        if (!sized && (pw > MaxSize || ph > MaxSize))
        {
            // An undeclared size takes the stand-in's, which is the doll's target: past MaxSize it is fitted inside it, aspect kept.
            FitInside(pw, ph, MaxSize, out w, out h);
            StandinImage(standin, w, h, true, Policy(key, "standinrect", ""), key, out px, out pw, out ph);
        }
        _s.PendingKey = key; _s.PendingPixels = px; _s.PendingW = pw; _s.PendingH = ph; _s.PendingStandin = standin;
        return true;
    }

    /// <summary>Drops <paramref name="key"/>'s views whose image has expired. It has to run before nk_loadimg does: loading a
    /// name again erases the map's expired entry, which frees the control block <see cref="Alive"/> reads.</summary>
    private static void DropExpired(string key)
    {
        for (int i = _s.Views.Count - 1; i >= 0; i--)
            if (_s.Views[i] is { Owned: false } v && v.Key == key && !Alive(v.Ctrl)) Release(_s, v);
        for (int i = _s.Stills.Count - 1; i >= 0; i--)
            if (_s.Stills[i] is { Owned: false } st && st.Key == key && !Alive(st.Ctrl)) CloseStill(_s, st);
    }

    /// <summary>nk_loadimg returned <paramref name="ret"/>, a <c>shared_ptr&lt;NkImage&gt;</c> (pointer, control block).</summary>
    internal static void Loaded(byte* resref, IntPtr ret)
    {
        if (KeyOf(resref) != _s.PendingKey) return;
        var sharedPtr = new ReadOnlySpan<IntPtr>((void*)ret, 2);
        IntPtr nk = sharedPtr[0], ctrl = sharedPtr[1];
        for (int i = _s.Views.Count - 1; i >= 0; i--)
        {
            ViewData old = _s.Views[i];
            if (old.Owned || old.Key != _s.PendingKey) continue;
            if (old.Nk == nk) { old.Ctrl = ctrl; return; }
            if (!Alive(old.Ctrl)) Release(_s, old);
        }
        for (int i = _s.Stills.Count - 1; i >= 0; i--)
        {
            StillData old = _s.Stills[i];
            if (old.Owned || old.Key != _s.PendingKey) continue;
            if (old.Nk == nk && old.Still) { old.Ctrl = ctrl; return; }
            if (old.Nk == nk || !Alive(old.Ctrl)) CloseStill(_s, old);
        }
        bool still = IsStill(_s.PendingKey);
        NuiModelDoll.ModelSlot? slot = still ? null : NuiModelDoll.Claim();
        if (slot == null)
        {
            // past the cap it keeps its stand-in, but its still line may only be on its way
            if (!still) SayCap(_s, _s.PendingKey);
            AddStill(_s, new StillData
            {
                Key = _s.PendingKey, Nk = nk, Ctrl = ctrl, Serial = ++_s.Serials, Still = still, W = _s.PendingW, H = _s.PendingH,
                StandinName = _s.PendingStandin, StandinRect = Policy(_s.PendingKey, "standinrect", ""),
            });
            return;
        }
        _s.Views.Add(new ViewData
        {
            Key = _s.PendingKey, Slot = slot, Nk = nk, Ctrl = ctrl, Serial = ++_s.Serials,
            W = _s.PendingW, H = _s.PendingH, Standin = _s.PendingPixels, StandinName = _s.PendingStandin,
        });
    }

    private static void SayCap(ViewState s, string key)
    {
        if (s.CapSaid) return;
        s.CapSaid = true;
        s.Log?.Always($"NuiModelView: '{key}' not shown -- {NuiModelDoll.MaxViews} model views are alive already, which is the most there is");
    }

    /// <summary>Is this expired? A card's or the held image's view whose last asking frame was <paramref name="seen"/> ms ago is done.</summary>
    internal static bool Lapsed(long now, long seen) => now - seen > LingerMs;

    /// <summary>The model <paramref name="key"/> as a texture to draw in a card or the held image: asked every frame the image is on
    /// screen. The first ask claims a slot; the doll is built on the next frame, and the texture is returned (0 until then, and while the
    /// view is not showing) once a frame of it has landed. <paramref name="w"/> and <paramref name="h"/> are the texture's size.
    /// The texture is upright in GL's terms flipped: draw it with <c>flipV</c>.</summary>
    internal static uint Show(string key, out int w, out int h)
    {
        w = h = 0;
        ViewState s = _s;
        if (!s.Ready || !NuiKnobs.Enabled.V || !NuiKnobs.ModelView.V || key.Length == 0) return 0;
        if (key.Length > MaxKey) key = key[..MaxKey];
        ViewData? v = null;
        foreach (ViewData c in s.Views) if (c.Owned && c.Key == key) { v = c; break; }
        if (v == null)
        {
            StillData? st = null;
            foreach (StillData c in s.Stills) if (c.Owned && c.Key == key) { st = c; break; }
            if (st == null)
            {
                bool still = IsStill(key);
                NuiModelDoll.ModelSlot? slot = still ? null : NuiModelDoll.Claim();
                TrySize(key, out int sw, out int sh);
                if (slot != null)
                {
                    v = new ViewData { Key = key, Slot = slot, Owned = true, W = sw, H = sh };
                    s.Views.Add(v);
                }
                else
                {
                    if (!still) SayCap(s, key);
                    st = new StillData { Key = key, Owned = true, Still = still, WantsLive = !still, W = sw, H = sh };
                    AddStill(s, st);
                }
            }
            if (st != null)
            {
                st.Seen = Environment.TickCount64;
                w = st.W; h = st.H;
                return st.Said == 0 || st.Said == StillData.Unsaid ? 0 : st.Tex;
            }
        }
        if (v == null) return 0;
        v.Seen = Environment.TickCount64;
        w = v.W; h = v.H;
        return v.Built && v.Slot.Rendered ? v.OwnTex : 0;
    }

    /// <summary>The image is alive while its shared_ptr control block counts an owner. The block outlives the image,
    /// because nk_loadimg's name map keeps a weak reference to it, until that name is loaded again (<see cref="DropExpired"/>).</summary>
    private static bool Alive(IntPtr ctrl) => ctrl != IntPtr.Zero && new SharedPtrBlock(ctrl).UseCount > 0;

    private static void Frame()
    {
        ViewState s = _s;
        long span = 0;
        CX.Services.Perf.FrameProbe.Lap(ref span, true);
        for (int i = s.Views.Count - 1; i >= 0; i--) Serve(s, s.Views[i]);
        if (s.StillsUsed) ServeStills(s, Environment.TickCount64);
        foreach (NuiModelDoll.ModelSlot slot in NuiModelDoll.Slots) NuiModelDoll.KeepShown(slot);
        CX.Services.Perf.FrameProbe.Lap(ref span, false);
    }

    /// <summary>A view is done: its doll is taken down, its watch and (a card's or the held image's) texture dropped, its slot given back.</summary>
    private static void Release(ViewState s, ViewData v)
    {
        if (v.Built) s.Log?.Always($"NuiModelView: '{v.Key}' closed -- doll taken down");
        if (v.Dragging) EndDrag(v);
        NuiImageSpot.Watch(v.Slot, 0);
        NuiModelDoll.Free(v.Slot);
        if (v.OwnTex != 0) { Queue(s, new TexJob(TexOp.Delete, null, v.OwnTex, null, 0, 0)); v.OwnTex = 0; }
        v.Gone = true;
        v.Built = false;
        s.Views.Remove(v);
    }

    /// <summary>Ask for the texture CX makes for a card's or the held image's view, once; true when it exists.</summary>
    private static bool MakeTexture(ViewState s, ViewData v)
    {
        if (v.OwnTex != 0) return true;
        if (!v.TexQueued) { v.TexQueued = true; Queue(s, new TexJob(TexOp.Make, v, 0, null, v.W, v.H)); }
        return v.OwnTex != 0;
    }

    private static void Serve(ViewState s, ViewData v)
    {
        uint tex;
        if (v.Owned)
        {
            if (Lapsed(Environment.TickCount64, v.Seen)) { Release(s, v); return; }
            if (!MakeTexture(s, v)) return;
            tex = v.OwnTex;
        }
        else
        {
            if (v.Stale || !Alive(v.Ctrl)) { Release(s, v); return; }
            tex = new NkImage(v.Nk).GlTexture;
            if (tex == 0) return;
            Supersede(s, v.Serial, tex);
        }
        NuiModelDoll.ModelSlot slot = v.Slot;
        if (v.Built && !NuiModelDoll.Alive(slot)) { Teardown(s, v, tex); return; }
        int epoch = ServerPolicy.Epoch;
        if (epoch != v.Epoch)
        {
            if (IsStill(v.Key)) { ToStill(s, v); return; }
            v.Epoch = epoch;
            Read(s, v);
        }
        IntPtr who = Resolve(v.Tgt);
        bool idle = v.Pose == PoseMode.Idle;
        if (v.Built && (v.BuiltTgt != v.Tgt || v.BuiltIdle != idle)) Teardown(s, v, tex);
        if (v.Tgt.Kind == TargetKind.None || (v.Tgt.FollowsCreature && who == IntPtr.Zero))
        {
            if (v.Built) { Teardown(s, v, tex); }
            return;
        }
        NuiModelGear.Plan(slot.Gear, v.Wear, Environment.TickCount64);
        if (NuiModelGear.TakeRefusal(slot.Gear, out string wearItem, out string wearWhy)) Refuse(v.Key, "wear", wearItem, wearWhy);
        if (!v.Built)
        {
            if (v.BuildFailed) return;
            if (!Raise(v, who, idle, tex))
            {
                v.BuildFailed = true;
                s.Log?.Always($"NuiModelView: '{v.Key}' -- no doll could be built for the target; not tried again until the policy changes");
                return;
            }
            s.Log?.Always($"NuiModelView: '{v.Key}' -- doll {slot.Index} drawing into texture {tex} ({v.W}x{v.H}), scene 0x{slot.Doll.Scene:x}");
        }
        else if (v.Target != tex) NuiModelDoll.SetTarget(slot, tex, v.W, v.H);
        else if (slot.Doll.Creature != IntPtr.Zero)
        {
            NuiModelGear.Sync(slot.Gear, slot.Doll.Creature, who);
            ReadOnlySpan<byte> now = NuiModelDoll.InfoOf(who);
            bool dressed = NuiModelGear.TakeDirty(slot.Gear), restyled = v.Restyled;
            v.Restyled = false;
            bool moved = v.Tgt.FollowsCreature && !now.IsEmpty && v.Info.Length == now.Length && !now.SequenceEqual(v.Info);
            if (dressed || moved || restyled)
            {
                if (Redress(v, who))
                {
                    WearVfx(v, who);
                    RePose(v);
                    v.HasBox = false;
                    NuiModelGear.Settled(slot.Gear);
                    s.Log?.Always($"NuiModelView: '{v.Key}' -- the {(dressed ? "previewed gear" : moved ? "creature's appearance" : "server's parts or colours")} changed, the doll follows");
                }
                if (moved) v.Info = now.ToArray();
            }
        }
        if (v.VfxAll && v.Tgt.FollowsCreature) NuiModelVfx.Follow(slot.Doll.Creature, who, v.Mirror, false, v.MuteVfx);
        if (v.Tgt.FollowsCreature && slot.Doll.Creature != IntPtr.Zero && NuiModelDoll.FollowValues(who, slot.Doll.Creature, ref v.Values))
            s.Log?.Always($"NuiModelView: '{v.Key}' -- the doll takes {v.Values.Length / EngineLayout.MaterialParamStride} material value(s) from its creature");
        NuiModelHelm.FollowValues(slot.Gear.Helm);
        PlayPose(s, v);
        FitCamera(s, v);
        if (v.Dragging) Turn(v);
        NuiModelDoll.Orbit(slot, Distance(v), Centre(v), ModelTurn(v), v.Yaw + v.DragYaw, v.Pitch);
        v.Target = tex;
        if (!v.Owned) NuiImageSpot.Watch(slot, v.Drag > 0f || v.ZoomMax > 0f ? tex : 0);
        if (slot.Rendered) v.WasRendered = true;
    }

    /// <summary>A later image than those numbered below <paramref name="serial"/> has GL name <paramref name="tex"/>: the older ones that had it are done.</summary>
    private static void Supersede(ViewState s, int serial, uint tex)
    {
        foreach (ViewData o in s.Views) if (!o.Owned && o.Serial < serial && o.Target == tex) o.Stale = true;
        foreach (StillData o in s.Stills)
        {
            if (o.Owned || o.Stale || o.Serial >= serial || o.Tex != tex) continue;
            o.Stale = true;
            Untell(s, o);
        }
    }

    /// <summary>Build the view's doll, dress and arm it, and have it drawn into <paramref name="tex"/>. False = no doll could be built.</summary>
    private static bool Raise(ViewData v, IntPtr who, bool idle, uint tex)
    {
        NuiModelDoll.ModelSlot slot = v.Slot;
        if (!BuildDoll(v, who, idle)) return false;
        v.Built = true;
        v.BuiltTgt = v.Tgt;
        v.BuiltIdle = idle;
        v.HasBox = false;
        RePose(v);
        NuiModelGear.TakeDirty(slot.Gear);
        v.Restyled = false;
        if (v.Tgt.FollowsCreature) v.Info = NuiModelDoll.InfoOf(who).ToArray();
        v.Values = Array.Empty<byte>();
        if (slot.Doll.Creature != IntPtr.Zero)
        {
            NuiModelGear.Sync(slot.Gear, slot.Doll.Creature, who);
            WearVfx(v, who);
        }
        NuiModelDoll.SetTarget(slot, tex, v.W, v.H);
        ApplyCamera(v);
        return true;
    }

    /// <summary>Put the view's effects on its doll: the listed rows, or with <c>vfx=all</c> what the target shows now.</summary>
    private static void WearVfx(ViewData v, IntPtr who)
    {
        if (v.VfxAll) NuiModelVfx.Follow(v.Slot.Doll.Creature, who, v.Mirror, true, v.MuteVfx);
        else
        {
            RefuseVfx(v);
            NuiModelVfx.Wear(v.Slot.Doll.Creature, v.VfxRows, v.MuteVfx);
        }
    }

    /// <summary>Record the part of the view's <c>vfx</c> the client will not wear. Run when the line is read and again when the doll is dressed, since the effects table can be unread at the first.</summary>
    private static void RefuseVfx(ViewData v)
    {
        if (v.Vfx.Length > 0 && NuiModelVfx.Problem(v.Vfx, NuiModelTarget.VisualEffectRows(), out string part, out string why)) Refuse(v.Key, "vfx", v.Vfx, $"{part}: {why}");
    }

    /// <summary>The built NUI view the pointer is over, among those <paramref name="wants"/> accepts, or null.</summary>
    private static ViewData? Under(Func<ViewData, bool> wants)
    {
        foreach (ViewData v in _s.Views)
            if (!v.Owned && v.Built && wants(v) && NuiImageSpot.PointerOn(v.Slot)) return v;
        return null;
    }

    /// <summary>How far the camera stands now: where the player scrolled it to, else the server's <c>dist</c>.</summary>
    private static float Distance(ViewData v) => float.IsNaN(v.ZoomAt) ? v.Dist ?? (v.Fit ? v.FitDist : DefaultDist) : v.ZoomAt;

    /// <summary>The point the camera looks at now: the framed one, its height replaced by the server's <c>height</c> when it set one.</summary>
    private static System.Numerics.Vector3 Centre(ViewData v) => new(v.FitCentre.X, v.FitCentre.Y, v.Height ?? v.FitCentre.Z);

    /// <summary>The model's own turn: an item stood up, then the server's <c>rot</c>.</summary>
    private static System.Numerics.Quaternion ModelTurn(ViewData v) => System.Numerics.Quaternion.Concatenate(v.Stand, v.Rot);

    /// <summary>A scroll landed on NUI (from the input hook): one over a model view whose server allows zoom moves the camera
    /// <see cref="ViewData.ZoomStep"/> metres a notch, nearer for a scroll up, inside the server's range. True = the view took it.</summary>
    internal static bool OnWheel(int notches)
    {
        ViewData? v = Under(static c => c.ZoomMax > 0f);
        if (v == null || notches == 0) return false;
        v.ZoomAt = NuiModelLook.ZoomTo(Distance(v), notches, v.ZoomStep, v.ZoomMin, v.ZoomMax);
        return true;
    }

    /// <summary>A left press landed on NUI (from the input hook): one on a model view whose server allows a drag starts turning its doll.</summary>
    internal static void OnPress()
    {
        ViewData? v = Under(static c => c.Drag > 0f);
        if (v == null || EngineFn.SdlGetMouseState == null) return;
        int mx = 0, my = 0;
        EngineFn.SdlGetMouseState(&mx, &my);
        v.Dragging = true;
        v.LastX = mx;
        if (EngineFn.SdlCaptureMouse != null) EngineFn.SdlCaptureMouse(1);
        _s.Log?.Info($"NuiModelView: '{v.Key}' turns with the pointer from x {mx}, the doll {NuiModelDoll.Pose(v.Slot)}");
    }

    /// <summary>True while the pointer is dragging any live 3D model view to rotate its doll.</summary>
    internal static bool AnyDragging()
    {
        for (int i = 0; i < _s.Views.Count; i++)
            if (_s.Views[i].Dragging) return true;
        return false;
    }

    /// <summary>The left button came up (from the input hook), wherever the pointer is: a drag ends.</summary>
    internal static void OnRelease()
    {
        foreach (ViewData v in _s.Views) if (v.Dragging) EndDrag(v);
    }

    /// <summary>The press is over: the doll stops following the pointer and SDL stops tracking it outside the window.</summary>
    private static void EndDrag(ViewData v)
    {
        v.Dragging = false;
        if (EngineFn.SdlCaptureMouse != null) EngineFn.SdlCaptureMouse(0);
    }

    /// <summary>While the press that began on the image is held, wherever the pointer has gone, the doll turns
    /// <see cref="ViewData.Drag"/> degrees a pixel of sideways travel.</summary>
    private static void Turn(ViewData v)
    {
        int mx = 0, my = 0;
        uint buttons = EngineFn.SdlGetMouseState(&mx, &my);
        if ((buttons & SdlLeftMask) == 0) { EndDrag(v); return; }
        if (mx == v.LastX) return;
        v.DragYaw = NuiModelLook.TurnBy(v.DragYaw, mx - v.LastX, v.Drag, v.HasTurnRange, v.TurnMin, v.TurnMax);
        v.LastX = mx;
    }

    /// <summary>The creature the server named, or zero while it names none or the client does not know it yet. The name was parsed
    /// when the policy last moved, so a frame composes no key.</summary>
    private static IntPtr Resolve(Target t) => t.Kind switch
    {
        TargetKind.Player => NuiModelDoll.Player(),
        TargetKind.Creature => NuiModelDoll.Creature(t.Id | ImageNames.ServerIdBit),
        _ => IntPtr.Zero,
    };

    /// <summary>Dress the doll again from its target's record: the creature's own, or an appearance row's blank one.</summary>
    private static bool Redress(ViewData v, IntPtr who)
    {
        if (v.Tgt.Kind != TargetKind.Appearance) return NuiModelDoll.Refresh(v.Slot, NuiModelDoll.InfoOf(who));
        Span<byte> record = stackalloc byte[NuiModelDoll.RecordMax];
        NuiModelTarget.Blank(v.Tgt.Row, record);
        return NuiModelDoll.Refresh(v.Slot, record);
    }

    /// <summary>Make the view's doll for its target. <paramref name="who"/> is the creature a creature target copies.</summary>
    private static bool BuildDoll(ViewData v, IntPtr who, bool idle)
    {
        NuiModelDoll.ModelSlot slot = v.Slot;
        switch (v.Tgt.Kind)
        {
            case TargetKind.Appearance:
                if (!NuiModelTarget.AppearanceKnown(v.Tgt.Row)) return false;
                Span<byte> record = stackalloc byte[NuiModelDoll.RecordMax];
                NuiModelTarget.Blank(v.Tgt.Row, record);
                return NuiModelDoll.BuildFromInfo(slot, record, 0, 0, v.W, v.H, idle);
            case TargetKind.Model:
            {
                IntPtr m = NuiModelTarget.NewModel(v.Tgt.Text);
                return m != IntPtr.Zero && NuiModelDoll.BuildModel(slot, m, IntPtr.Zero, 0, 0, v.W, v.H);
            }
            case TargetKind.Item:
            {
                IntPtr m = NuiModelTarget.NewItemModel(v.Tgt.Text, out IntPtr item);
                return m != IntPtr.Zero && NuiModelDoll.BuildModel(slot, m, item, 0, 0, v.W, v.H);
            }
            default:
                return NuiModelDoll.Build(slot, who, 0, 0, v.W, v.H, idle);
        }
    }

    /// <summary>Is the named animation due: a new name, speed or loop, or a doll built since it last played? Due once: it is then marked played.</summary>
    private static bool PoseDue(ViewData v)
    {
        if (v.Pose != PoseMode.Named) return false;
        var want = new PoseForm(v.PoseName, v.PoseSpeed, v.PoseLoop);
        if (v.Played == want) return false;
        v.Played = want;
        return true;
    }

    /// <summary>The doll was built again: its animation is due again.</summary>
    private static void RePose(ViewData v) => v.Played = null;

    /// <summary>Play the named animation the server asked for, once per change of name, speed, loop or doll.</summary>
    private static void PlayPose(ViewState s, ViewData v)
    {
        if (!PoseDue(v)) return;
        if (!NuiModelPose.Play(v.Slot.Doll.Model, v.PoseName, v.PoseSpeed, v.PoseLoop))
            s.Log?.Always($"NuiModelView: '{v.Key}' -- the model has no animation '{v.PoseName}'");
    }

    /// <summary>The box of the geometry the doll draws, in the model's own space, from the model files and <c>appearance.2da</c>, not the engine's bounds (which
    /// also hold dummies and emitters, and are empty or a unit cube for a body built from parts): a model by name, an item's parts, a creature built from parts
    /// from its row's height and width, any other creature from its model. False when none of them can say, and the engine's bounds are used.</summary>
    private static bool MeasuredBox(ViewData v, out System.Numerics.Vector3 min, out System.Numerics.Vector3 max)
    {
        min = max = default;
        switch (v.BuiltTgt.Kind)
        {
            case TargetKind.Model:
                return NuiModelBounds.Of(v.BuiltTgt.Text, out min, out max);
            case TargetKind.Item:
            {
                var names = new string[3];
                int n = NuiItemIcons.ModelNamesOf(v.Slot.Doll.Item, names);
                bool any = false;
                var lo = new System.Numerics.Vector3(float.MaxValue);
                var hi = new System.Numerics.Vector3(float.MinValue);
                for (int i = 0; i < n; i++)
                {
                    if (!NuiModelBounds.Of(names[i], out System.Numerics.Vector3 a, out System.Numerics.Vector3 b)) continue;
                    lo = System.Numerics.Vector3.Min(lo, a);
                    hi = System.Numerics.Vector3.Max(hi, b);
                    any = true;
                }
                min = lo; max = hi;
                return any;
            }
            default:
            {
                if (v.Slot.Doll.Creature == IntPtr.Zero) return false;
                CPathfindInformation pf = new CNWCCreature(v.Slot.Doll.Creature).Pathfind;
                int row = pf.IsNull ? -1 : pf.Appearance;
                if (row < 0) return false;
                if (NuiModelFrame.BodyBox(NuiModelTarget.AppearanceCell(row, "MODELTYPE"), NuiModelTarget.AppearanceCell(row, "HEIGHT"),
                                          NuiModelTarget.AppearanceCell(row, "PERSPACE"), out min, out max)) return true;
                string model = (NuiModelTarget.AppearanceCell(row, "RACE") ?? "").Trim().ToLowerInvariant();
                return NuiModelTarget.ValidResRef(model) && NuiModelBounds.Of(model, out min, out max);
            }
        }
    }

    /// <summary>The engine's slot for a body-part creature's head model, a separate object attached to the body.</summary>
    private const byte HeadPart = 0xfe;   // not-an-offset: CNWCAnimBase model slot of the head

    /// <summary>The head a body built from parts wears as an object of its own, or zero.</summary>
    private static IntPtr HeadObject(ViewData v)
        => v.Slot.Doll.Creature == IntPtr.Zero || v.Slot.Doll.Model == IntPtr.Zero ? IntPtr.Zero : new CNWCCreature(v.Slot.Doll.Creature).GetModel(HeadPart, 1);

    /// <summary>Find the face the server asked for. A body built from parts wears its head as an object, which is followed; any other is measured once, when
    /// its body is in the scene.</summary>
    private static void FindFace(ViewState s, ViewData v)
    {
        IntPtr head = HeadObject(v);
        if (head != IntPtr.Zero)
        {
            System.Numerics.Vector3 mid = HeadMiddle(v, new Gob(head), out System.Numerics.Vector3 size);
            v.HasFace = NuiModelFace.Around(mid, size, out v.FaceMin, out v.FaceMax);
            return;
        }
        if (!v.FaceDue) return;
        if (v.Slot.Doll.Creature == IntPtr.Zero) { v.FaceDue = false; return; }
        CPathfindInformation pf = new CNWCCreature(v.Slot.Doll.Creature).Pathfind;
        if (NuiModelFace.Of(v.Slot.Doll.Model, pf.IsNull ? -1 : pf.Appearance, out v.FaceMin, out v.FaceMax) is not { } found) return;
        v.FaceDue = false;
        v.HasFace = found;
        s.Log?.Info($"NuiModelView: '{v.Key}' {(found ? $"has its face in {v.FaceMin}..{v.FaceMax}" : "has no head to frame")}");
    }

    /// <summary>A head and shoulders view looks along the head's own axis, which is not the body's: the head's middle, from its object's place and bounds,
    /// replaces the sideways part of <paramref name="centre"/>. Nothing changes for a creature with no separate head.</summary>
    private static void HeadAxis(ViewData v, ref System.Numerics.Vector3 centre)
    {
        IntPtr head = HeadObject(v);
        if (head == IntPtr.Zero) return;
        System.Numerics.Vector3 local = HeadMiddle(v, new Gob(head), out _);
        if (!float.IsFinite(local.X) || !float.IsFinite(local.Y)) return;
        centre.X = local.X;
        centre.Y = local.Y;
    }

    /// <summary>The middle of the head object <paramref name="h"/> in the doll's own space, and its size, 0 while the engine has no bounds for it.</summary>
    private static System.Numerics.Vector3 HeadMiddle(ViewData v, Gob h, out System.Numerics.Vector3 size)
    {
        var body = new Gob(v.Slot.Doll.Model);
        bool sized = h.BoundsMin.X <= h.BoundsMax.X;
        size = sized ? h.BoundsMax - h.BoundsMin : default;
        System.Numerics.Vector3 mid = sized ? (h.BoundsMin + h.BoundsMax) * 0.5f : default;
        return System.Numerics.Vector3.Transform(h.Position - body.Position, System.Numerics.Quaternion.Inverse(body.Rot)) + mid;
    }

    /// <summary>Frame the doll from the size of what it draws, unless the server fixed the camera or turned fitting off. The camera looks at the middle of
    /// that box, which an item is first stood up in (its longest side vertical, its thinnest toward the viewer) and every doll is then turned by the
    /// server's <c>rot</c>; a creature built from parts is framed on its row's height, a slice of it for <c>fitzone</c>.</summary>
    private static void FitCamera(ViewState s, ViewData v)
    {
        bool creature = v.BuiltTgt.Kind is TargetKind.Player or TargetKind.Creature or TargetKind.Appearance;
        bool first = !v.HasBox;
        if (first)
        {
            v.Measured = MeasuredBox(v, out v.BoxMin, out v.BoxMax);
            if (v.Measured) v.Stand = v.BuiltTgt.Kind == TargetKind.Item ? NuiModelFrame.Upright(v.BoxMax - v.BoxMin) : System.Numerics.Quaternion.Identity;
        }
        if (!v.Measured)
        {
            var g = new Gob(v.Slot.Doll.Model);
            System.Numerics.Vector3 lo = g.BoundsMin, hi = g.BoundsMax;
            v.BoxMin = v.HasBox ? System.Numerics.Vector3.Min(v.BoxMin, lo) : lo;
            v.BoxMax = v.HasBox ? System.Numerics.Vector3.Max(v.BoxMax, hi) : hi;
        }
        v.HasBox = true;
        if (!v.Fit || (v.Dist != null && v.Height != null)) return;
        if (first) { v.HasFace = false; v.FaceDue = creature && v.FitFace; }
        if (creature && v.FitFace) FindFace(s, v);
        System.Numerics.Vector3 min = v.HasFace ? v.FaceMin : v.BoxMin, max = v.HasFace ? v.FaceMax : v.BoxMax;
        if (creature && !v.Measured && !v.HasFace) { max.Z -= min.Z; min.Z = 0f; }
        if (!NuiModelFrame.Frame(min, max, creature && !v.HasFace, v.ZoneLo, v.ZoneHi, ModelTurn(v), v.Angle, v.W, v.H, v.Yaw, v.Drag > 0f && !v.HasFace, v.FitPad, out System.Numerics.Vector3 centre, out float dist)) return;
        if (creature && !v.HasFace && v.ZoneLo < v.ZoneHi) HeadAxis(v, ref centre);
        v.FitDist = dist;
        v.FitCentre = centre;
        if (first) s.Log?.Info($"NuiModelView: '{v.Key}' framed {(v.Measured ? "from the model" : "from the engine's bounds")}: box {min}..{max}, zone {v.ZoneLo}..{v.ZoneHi}, looks at {centre} from {dist:0.##} m, image {v.W}x{v.H}");
    }

    private static void Read(ViewState s, ViewData v)
    {
        string target = Policy(v.Key, "target", "");
        v.BuildFailed = false;
        v.Tgt = NuiModelTarget.Parse(target);
        if (v.Tgt.Kind == TargetKind.None) Refuse(v.Key, "target", target, "names no one: player, an object id, app:<row>, model:<resref> or item:<look>");
        float fit = F(v.Key, "fit", 1f);
        v.Fit = fit != 0f;
        Zone(v.Key, out v.ZoneLo, out v.ZoneHi);
        v.FitFace = F(v.Key, "fitface", 0f) != 0f;
        v.FitPad = fit > 0f ? Math.Clamp(fit, MinFitPad, MaxFitPad) : 1f;
        v.HasBox = false;
        v.FitDist = DefaultDist;
        v.FitCentre = new System.Numerics.Vector3(0f, 0f, DefaultHeight);
        CheckTriple(v.Key, "rot", -NuiModelLook.MaxTurn, NuiModelLook.MaxTurn);
        v.Rot = NuiModelLook.Rotation(Policy(v.Key, "rot", ""));
        v.Angle = Number(v.Key, "angle", DefaultAngle, 1f, MaxAngle);
        v.Dist = Optional(v.Key, "dist", 0f, MaxDist);
        v.Height = Optional(v.Key, "height", -MaxHeight, MaxHeight);
        v.Yaw = Yaw(v.Key);
        v.Pitch = Number(v.Key, "pitch", 0f, -NuiModelLook.MaxPitch, NuiModelLook.MaxPitch);
        Clip(v.Key, out v.ClipNear, out v.ClipFar);
        bool zoom = PairOf(v.Key, "zoom", NuiModelLook.MinZoom, MaxDist, out v.ZoomMin, out v.ZoomMax);
        v.ZoomStep = Number(v.Key, "zoomstep", NuiModelLook.DefaultZoomStep, NuiModelLook.MinZoomStep, NuiModelLook.MaxZoomStep);
        v.ZoomAt = NuiModelLook.ZoomAfterPolicy(v.ZoomAt, zoom, v.ZoomMin, v.ZoomMax);
        v.HasTurnRange = PairOf(v.Key, "dragrange", -NuiModelLook.MaxTurn, NuiModelLook.MaxTurn, out v.TurnMin, out v.TurnMax);
        v.DragYaw = NuiModelLook.TurnAfterPolicy(v.DragYaw, v.HasTurnRange, v.TurnMin, v.TurnMax);
        v.MuteVfx = F(v.Key, "vfxmute", 0f) != 0f;
        CheckLight(v.Key);
        NuiModelDoll.SetLight(v.Slot, NuiModelLook.Light(Policy(v.Key, "light", ""), Policy(v.Key, "lightcolor", ""), Policy(v.Key, "lightdir", ""), Policy(v.Key, "lightambient", "")));
        v.Drag = Number(v.Key, "drag", 0f, 0f, MaxDrag);
        string anim = Policy(v.Key, "anim", "");
        v.Pose = NuiModelPose.Parse(anim, out v.PoseName);
        if (v.Pose == PoseMode.Idle && !float.TryParse(anim.Trim(), NumberStyles.Float, CultureInfo.InvariantCulture, out _))
            Refuse(v.Key, "anim", anim, "not a number or an animation name (letters, digits, underscore)");
        v.PoseSpeed = Number(v.Key, "animspeed", 1f, NuiModelPose.MinSpeed, NuiModelPose.MaxSpeed);
        v.PoseLoop = F(v.Key, "animloop", 1f) != 0f;
        v.Wear = Policy(v.Key, "wear", "");
        int wearStamp = ServerPolicy.Stamp($"{KeyRoot}{v.Key}.wear");
        if (wearStamp != v.WearStamp) { v.WearStamp = wearStamp; NuiModelGear.Resend(v.Slot.Gear); }
        string vfx = Policy(v.Key, "vfx", "");
        if (vfx != v.Vfx || v.MuteVfx != v.WornMuted)
        {
            v.Vfx = vfx;
            v.VfxAll = NuiModelVfx.IsAll(vfx);
            v.VfxRows = v.VfxAll ? Array.Empty<NuiModelVfx.VfxRow>() : NuiModelVfx.Parse(vfx);
            v.WornMuted = v.MuteVfx;
            if (v.Built) WearVfx(v, Resolve(v.Tgt));
        }
        RefuseVfx(v);
        ReadBody(v);
        string bgRaw = Policy(v.Key, "bg", "");
        Span<float> bg = stackalloc float[4];
        if (!NuiModelLook.Background(bgRaw, bg)) Refuse(v.Key, "bg", bgRaw, "needs '#RRGGBB', '#RRGGBBAA' or numbers 'r,g,b,a'");
        NuiModelDoll.SetBackground(v.Slot, bg[0], bg[1], bg[2], bg[3]);
        if (v.Built) ApplyCamera(v);
        string standin = Policy(v.Key, "standin", "");
        string rect = Policy(v.Key, "standinrect", "");
        if (!v.Owned && (standin != v.StandinName || rect != v.StandinRect))
        {
            v.StandinName = standin;
            v.StandinRect = rect;
            if (!v.Slot.Rendered && v.Target != 0) UploadStandin(s, v);
        }
    }

    /// <summary>Read <c>parts</c> and <c>colors</c>. The doll is dressed again, in place, only when what they name changed.</summary>
    private static void ReadBody(ViewData v)
    {
        string parts = Policy(v.Key, "parts", ""), colors = Policy(v.Key, "colors", "");
        NuiModelParts body = NuiModelParts.Read(parts, colors, out string partsWhy, out string colorsWhy);
        if (partsWhy.Length > 0) Refuse(v.Key, "parts", parts, partsWhy);
        if (colorsWhy.Length > 0) Refuse(v.Key, "colors", colors, colorsWhy);
        if (body.Same(v.Slot.Body)) return;
        v.Slot.Body = body;
        v.Restyled = true;
    }

    private static void ApplyCamera(ViewData v)
    {
        IntPtr c = v.Slot.Doll.Camera;
        if (c == IntPtr.Zero) return;
        var cam = new CAurCamera(c);
        cam.SetViewAngle(v.Angle);
        cam.SetClipDist(v.ClipNear, v.ClipFar);
        NuiModelDoll.Orbit(v.Slot, Distance(v), Centre(v), ModelTurn(v), v.Yaw + v.DragYaw, v.Pitch);
        _s.Log?.Info($"NuiModelView: '{v.Key}' camera at yaw {v.Yaw}, the doll {NuiModelDoll.Pose(v.Slot)}");
    }

    /// <summary>The doll is gone (the server named no one, or the creature left): put the stand-in back in the texture.</summary>
    private static void Teardown(ViewState s, ViewData v, uint tex)
    {
        NuiModelDoll.Destroy(v.Slot);
        NuiImageSpot.Watch(v.Slot, 0);
        v.Built = false;
        v.Target = tex;
        s.Log?.Always($"NuiModelView: '{v.Key}' -- doll taken down{(v.Owned ? "" : ", stand-in restored")}");
        if (!v.Owned) UploadStandin(s, v);
    }

    /// <summary><paramref name="w"/> x <paramref name="h"/> scaled down to fit <paramref name="max"/> on both sides, aspect kept, each side at least 1.</summary>
    internal static void FitInside(int w, int h, int max, out int fw, out int fh)
    {
        if (w <= max && h <= max) { fw = w; fh = h; return; }
        long big = Math.Max(w, h);
        fw = (int)Math.Max(1, (long)w * max / big);
        fh = (int)Math.Max(1, (long)h * max / big);
    }

    /// <summary>The TGA pixels for the stand-in resref <paramref name="standin"/> cut to <paramref name="rect"/>, or a transparent one.</summary>
    private static void StandinImage(string standin, int w, int h, bool sized, string rect, string key, out uint[] px, out int pw, out int ph)
    {
        Span<byte> name = stackalloc byte[RadialIcons.ResRefLen + 1];
        name.Clear();
        NuiModelTarget.AsciiZ(standin.Length > RadialIcons.ResRefLen ? standin[..RadialIcons.ResRefLen] : standin, name);
        NuiItemIcons.ModelImage(name, w, h, sized, StandinRect.Parse(rect), key, out px, out pw, out ph);
    }

    /// <summary>The stand-in's pixels into the view's texture, in the context that draws the views.</summary>
    private static void UploadStandin(ViewState s, ViewData v)
    {
        if (v.StandinName.Length > 0)
        {
            StandinImage(v.StandinName, v.W, v.H, true, v.StandinRect, v.Key, out uint[] fresh, out int fw, out int fh);
            if (fw != v.W || fh != v.H) { s.Log?.Always($"NuiModelView: stand-in '{v.StandinName}' is {fw}x{fh}, the view {v.W}x{v.H} -- not applied"); return; }
            v.Standin = fresh;
        }
        else v.Standin = new uint[v.W * v.H];
        if (v.Standin is { } px && v.Target != 0) Queue(s, new TexJob(TexOp.Standin, null, v.Target, px, v.W, v.H));
    }

    /// <summary>Oracle: hand-written names. Which strings are model views' and what key each carries.</summary>
    internal static void SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log);
        byte* b = stackalloc byte[64];
        bool Is(string v)
        {
            for (int i = 0; i < v.Length; i++) b[i] = (byte)v[i];
            b[v.Length] = 0;
            return IsModelName(b);
        }
        check.Expect(Is("@model:me") && Is("@model:player.1"), "an @model: name with a key is a model view's");
        check.Expect(!Is("@model:") && !Is("@models:me") && !Is("@item:1a") && !Is("model:me") && !Is("@look:0001"), "a bare prefix or another family is not");
        for (int i = 0; i < 9; i++) b[i] = (byte)"@model:me"[i];
        b[9] = 0;
        check.Expect(KeyOf(b) == "me", "the key is what follows the prefix");
        FitInside(4096, 2048, MaxSize, out int fw, out int fh);
        FitInside(300, 200, MaxSize, out int kw, out int kh);
        check.Expect(fw == MaxSize && fh == MaxSize / 2 && kw == 300 && kh == 200, $"an unsized 4096x2048 stand-in fits as {fw}x{fh}, a 300x200 one as {kw}x{kh}");
        ServerPolicy.Clear();
        ServerPolicy.Set("model.t.fitzone", "0.9,0.1");
        ServerPolicy.Set("model.t.dragrange", "x");
        check.Expect(!PairOf("t", "fitzone", 0f, 1f, out _, out _) && !PairOf("t", "dragrange", -360f, 360f, out _, out _), "a fitzone with min above max and a dragrange of text are not read");
        PolicyRefusal[] got = PolicyRefusals.All();
        check.Expect(got.Length == 2 && got[0].Kind == RefusalKind.Model && got[0].Key == "model.t.fitzone" && got[0].Value == "0.9,0.1"
                     && got[1].Key == "model.t.dragrange" && got[1].Value == "x", "both are recorded under their model keys");
        ServerPolicy.Set("model.t.fitzone", "0.1,0.9");
        check.Expect(PolicyRefusals.All().Length == 1, "a good re-send of one clears its refusal");
        ServerPolicy.Set("model.t.size", "wide");
        TrySize("t", out _, out _);
        ServerPolicy.Set("model.t.vfx", "147,abc");
        var data = new ViewData { Key = "t", Vfx = "147,abc" };
        RefuseVfx(data);
        got = PolicyRefusals.All();
        check.Expect(got.Length == 3 && got[1].Key == "model.t.size" && got[2].Key == "model.t.vfx" && got[2].Value == "147,abc" && got[2].Reason.StartsWith("abc: "),
                     "a size and a vfx part that are not readable are recorded");
        ServerPolicy.Apply("model.t.*=");
        check.Expect(PolicyRefusals.All().Length == 0, "releasing the view's keys clears its refusals");
        ServerPolicy.Apply("model.t.angle=NaN\nmodel.t.pitch=-Infinity\nmodel.t.dist=NaN\nmodel.t.height=12");
        check.Expect(Number("t", "angle", 30f, 1f, 170f) == 30f && Number("t", "pitch", 0f, -89f, 89f) == 0f, "a non-finite number is the default");
        check.Expect(Optional("t", "dist", 0f, 1000f) == null && Optional("t", "height", -1000f, 1000f) == 12f && Optional("t", "fit", 0f, 1f) == null,
                     "a non-finite dist is as if unset, so the framing decides; a good one is kept and an absent one is unset");
        got = PolicyRefusals.All();
        check.Expect(got.Length == 3 && got[0].Key == "model.t.angle" && got[0].Kind == RefusalKind.Model && got[2].Key == "model.t.dist", "each non-finite number is recorded");
        ServerPolicy.Apply("model.t.yaw=3e38");
        check.Expect(Yaw("t") is > -360f and < 360f, "a huge finite yaw still lands inside one turn");
        ServerPolicy.Apply("model.t.yaw=-450");
        check.Expect(Yaw("t") == -90f, "a yaw past a full turn wraps");
        ServerPolicy.Apply("model.t.clip=5,5");
        check.Expect(!Clip("t", out float near, out float far) && near == NuiModelLook.DefaultNear && far == NuiModelLook.DefaultFar
                     && PolicyRefusals.All()[^1].Key == "model.t.clip", "a clip with near not below far is the default and recorded");
        ServerPolicy.Apply("model.t.clip=0.0001,5");
        check.Expect(Clip("t", out near, out far) && near == 0.001f && far == 5f, "a clip end out of range is clamped");
        ServerPolicy.Apply("model.t.fitzone=0.5,0.5");
        check.Expect(!Zone("t", out _, out _) && PolicyRefusals.All()[^1].Key == "model.t.fitzone", "a fitzone with no height is recorded");
        ServerPolicy.Apply("model.t.light=sun");
        CheckLight("t");
        check.Expect(PolicyRefusals.All()[^1].Key == "model.t.light", "a light that is neither engine nor server is recorded");
        ServerPolicy.Apply("model.t.*=");
        var styled = new ViewData { Key = "t", Slot = new NuiModelDoll.ModelSlot(0) };
        ReadBody(styled);
        check.Expect(!styled.Restyled, "a view with no parts and no colours is not dressed again");
        ServerPolicy.Apply("model.t.parts=head=12,ears=3\nmodel.t.colors=hair=40");
        ReadBody(styled);
        got = PolicyRefusals.All();
        check.Expect(styled.Restyled && got.Length == 1 && got[0].Key == "model.t.parts" && got[0].Value == "head=12,ears=3" && got[0].Reason == "ears=3: no such part",
                     "a named head and hair colour dress the doll again, and a name that is no part is recorded");
        styled.Restyled = false;
        ServerPolicy.Apply("model.t.parts= HEAD=12\nmodel.t.colors=hair=40");
        ReadBody(styled);
        check.Expect(!styled.Restyled && PolicyRefusals.All().Length == 0, "the same body sent again changes nothing");
        ServerPolicy.Apply("model.t.*=");
        ReadBody(styled);
        check.Expect(styled.Restyled && styled.Slot.Body.Same(NuiModelParts.None), "releasing the keys gives the doll its target's body back");
        var pose = new ViewData { Pose = PoseMode.Named, PoseName = "ctaunt", PoseSpeed = 1.5f };
        check.Expect(PoseDue(pose) && !PoseDue(pose), "a named animation is due once");
        AllocMark before = AllocMark.Start();
        for (int i = 0; i < 10; i++) PoseDue(pose);
        check.Expect(before.Delta() == 0, "asking again each frame allocates nothing");
        pose.PoseSpeed = 2f;
        check.Expect(PoseDue(pose), "a new speed is due again");
        RePose(pose);
        check.Expect(PoseDue(pose), "a rebuilt doll plays it again");
        ServerPolicy.Clear();
        StillCheck(check);
        check.Expect(Lapsed(10000, 8000) && !Lapsed(10000, 9000) && !Lapsed(10000, 10000), "a card's view lapses after a second and a half unasked, not before");
    }
}
