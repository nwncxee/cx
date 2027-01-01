using System;
using System.Numerics;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

/// <summary>The run queue as the game asks for it: <c>Gob::PlayAnimation</c> @0x49a750 and what goes by an animation's name. The queue itself and
/// its advance inside <c>Gob::Animate</c> @0x49d8c0 are Rust's (<c>cx_core::alloy::db::steps</c>).
/// <para>Index 0 is the NEWEST run and the advance walks <c>n-1</c> down to 0, so it writes its pose last and
/// dominates: each lerps into the columns the run before it left, with no pose buffer.</para></summary>
public static unsafe partial class DbAnim
{
    private static int Slot(int i, int k) => _block[i] * BlockRuns + k;

    /// <summary>Has every run on <paramref name="obj"/> finished blending in, so its light values are the
    /// animation's own and not a point on the ramp? A queued run is skipped; a fading-out run or one below
    /// full weight is not settled.</summary>
    public static bool Settled(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return true;
        return SettledIndex(obj.Index);
    }

    private static bool SettledIndex(int i) => _runN[i] == 0 || cxrs_steps_is_settled(_stepper, i) != 0;

    /// <summary>The animation <paramref name="name"/> as this object resolves it: the add-in model's chain
    /// first, then its own, through the <c>ModelCache.Resolve</c> memo so a <c>PlayAnimation</c> costs no chain
    /// walk and no string compare after the first. <paramref name="root"/> is the chain that answered -- the
    /// model the pose is BOUND against -- and <paramref name="scale"/> the inherited animation scale.</summary>
    private static AnimDef? Find(int i, string name, out ModelDef? root, out float scale)
    {
        root = null;
        scale = 1f;
        ModelDef? addIn = _addIn[i];
        if (addIn != null)
        {
            ModelCache.AnimLookup a = ModelCache.Resolve(addIn, name);
            if (a.Anim != null) { root = addIn; scale = a.Scale; return a.Anim; }
        }
        ModelDef? m = SceneDb.ObjModel[i];
        if (m == null) return null;
        ModelCache.AnimLookup b = ModelCache.Resolve(m, name);
        if (b.Anim == null) return null;
        root = m;
        scale = b.Scale;
        return b.Anim;
    }

    /// <summary><c>Gob::PlayAnimation</c> @0x49a750, transcribed.</summary>
    private static int PlayAnimationCore(DbId obj, string? name, float speed, int flags, float fadeTime)
    {
        if (!SceneDb.Objects.Valid(obj)) return 0;
        int i = obj.Index;

        // A null, empty or literal "NULL" name is "stop everything", and it answers 1.
        if (string.IsNullOrEmpty(name) || string.Equals(name, "NULL", StringComparison.OrdinalIgnoreCase))
        {
            cxrs_steps_stop(_stepper, i);
            Moved(i);
            SceneDb.Objects.Mark(i, Dirty.Anim);
            return 1;
        }

        int reuse = -1;
        if ((flags & RunFlags.NoReuse) == 0)
        {
            for (int k = _runN[i] - 1; k >= 0; k--)
            {
                AnimDef? a = _rAnim[Slot(i, k)];
                if (a == null || !string.Equals(a.Name, name, StringComparison.OrdinalIgnoreCase)) continue;
                if ((flags & RunFlags.FadeNow) != 0)
                {
                    // "Fade the one that is already playing" rather than playing it again.
                    _rFlags[Slot(i, k)] |= RunFlags.FadeNow | RunFlags.FadeOut;
                    return 1;
                }
                reuse = k;
                break;
            }
        }
        if (reuse < 0 && string.Equals(name, "current", StringComparison.OrdinalIgnoreCase))
            reuse = CurrentIndex(i);

        bool ends = (flags & RunFlags.EndOnly) != 0;
        if (ends && reuse < 0) return 0;
        // The engine does not rebuild a reused run: it takes the same AnimRun out of the list and puts it back
        // at the new index, so its TIME and WEIGHT survive.
        float scale = 1f;
        AnimDef? anim = ends ? null : Find(i, name, out _, out scale);
        if (anim == null && !ends)
        {
            if (reuse < 0) return 0;
            // The name no longer resolves but a run of it exists: the engine still takes a scale, and takes it
            // for a NULL animation -- which is the whole chain's product, not 1.
            scale = ModelCache.FindAnimScale(_addIn[i] ?? SceneDb.ObjModel[i], null);
        }
        var play = new StepPlay { Speed = speed, Fade = fadeTime, Flags = flags, Reuse = reuse, Clip = anim == null ? -1 : ClipOf(anim), Scale = scale };
        int depth = _steps.Head->Depth;
        SayMoment();
        return Heard(cxrs_steps_play(_stepper, obj, &play), depth);
    }

    /// <summary><c>CurrentAnimation</c> @0x499ac0: the first run in queue order whose flags carry neither
    /// <see cref="RunFlags.AddIn"/> nor <see cref="RunFlags.Queued"/> (the engine's one <c>&amp; 0x28</c>
    /// test), or -1. A fading-out run still counts -- it is the one playing, and
    /// <c>CNWCObject::GetCurrentAnimation</c> reads this, so an add-in overlay must not shadow it.</summary>
    private static int CurrentIndex(int i)
    {
        for (int k = 0; k < _runN[i]; k++)
            if ((_rFlags[Slot(i, k)] & (RunFlags.AddIn | RunFlags.Queued)) == 0) return k;
        return -1;
    }

    /// <inheritdoc cref="CurrentIndex"/>
    private static string? CurrentName(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return null;
        int i = obj.Index;
        int k = CurrentIndex(i);
        return k < 0 ? null : _rAnim[Slot(i, k)]?.Name;
    }

    /// <summary>
    /// <c>Gob::GetAnimation(name, time, length)</c> @0x499eb0: answers the RUN, not the animation -- non-null
    /// only while <paramref name="name"/> is in the queue, else <paramref name="time"/> is <b>-1</b> and the handle NULL.
    /// <para>Load-bearing: <c>GetOverlayAnimationPlaying</c> @0xad1490 tests <c>0 &lt; time</c>, so writing
    /// LENGTH there makes <c>CNWCObject::SetAnimation</c> @0x8e4bc0 call <c>ShowEquippedItems(null)</c>.</para>
    /// </summary>
    private static nint GetAnimationCore(DbId obj, string? name, out float time, out float length)
    {
        time = -1f; length = -1f;
        if (!SceneDb.Objects.Valid(obj) || string.IsNullOrEmpty(name)) return 0;
        int i = obj.Index;
        for (int k = 0; k < _runN[i]; k++)
        {
            int s = Slot(i, k);
            AnimDef? a = _rAnim[s];
            if (a == null || !string.Equals(a.Name, name, StringComparison.OrdinalIgnoreCase)) continue;
            time = _rTime[s];
            length = a.Length;
            return Names(Run(s).Clip)?.Token ?? 0;
        }
        // Not playing. The length still answers when the chain resolves the name, which is what the engine's
        // own second half does, and the null handle is the answer the caller branches on.
        AnimDef? found = Find(i, name, out _, out _);
        if (found != null) length = found.Length;
        return 0;
    }

    private static int LoadAddIn(DbId obj, string resref)
    {
        if (!SceneDb.Objects.Valid(obj) || string.IsNullOrEmpty(resref)) return 0;
        ModelDef? m = ModelCache.LoadAddInAnimations(resref);
        if (m == null) return 0;
        RemoveAddIn(obj);
        _addIn[obj.Index] = m;
        return 1;
    }

    private static void RemoveAddIn(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        ModelDef? m = _addIn[obj.Index];
        if (m == null) return;
        _addIn[obj.Index] = null;
        ModelCache.Release(m);
    }

    /// <summary>Collect add-in animation model names whose supermodel chain intersects <paramref name="keys"/>.</summary>
    internal static bool CollectAddInSuperDependents(HashSet<string> keys)
    {
        bool added = false;
        int high = SceneDb.Objects.High;
        for (int o = 1; o < high; o++)
        {
            if (!SceneDb.Objects.LiveAt(o)) continue;
            ModelDef? m = _addIn[o];
            if (m == null || keys.Contains(m.Name)) continue;
            for (ModelDef? cur = m; cur != null; cur = cur.Super)
            {
                if ((!ReferenceEquals(cur, m) && keys.Contains(cur.Name))
                    || (cur.SuperName.Length > 0 && keys.Contains(cur.SuperName)))
                {
                    if (keys.Add(m.Name)) added = true;
                    break;
                }
            }
        }
        return added;
    }

    /// <summary>Collect every live <c>_addIn</c> model instance matching <paramref name="key"/>.</summary>
    internal static void CollectLiveAddIns(string key, HashSet<ModelDef> into)
    {
        int high = SceneDb.Objects.High;
        for (int o = 1; o < high; o++)
        {
            if (!SceneDb.Objects.LiveAt(o)) continue;
            ModelDef? m = _addIn[o];
            if (m != null && string.Equals(m.Name, key, StringComparison.OrdinalIgnoreCase))
                into.Add(m);
        }
    }

    /// <summary>Rebind every queued or add-in animation run on <paramref name="obj"/> against its current model
    /// and add-in chain after a model hot-reload, updating clip lengths and clamping/wrapping active playheads.</summary>
    internal static void RebindActiveRuns(DbId obj)
    {
        if (!SceneDb.Objects.Valid(obj)) return;
        int i = obj.Index;
        int n = _runN[i];
        if (n <= 0) return;
        for (int k = n - 1; k >= 0; k--)
        {
            int s = Slot(i, k);
            AnimDef? oldAnim = _rAnim[s];
            if (oldAnim == null) continue;
            AnimDef? next = Find(i, oldAnim.Name, out _, out float scale);
            cxrs_steps_rebind(_stepper, i, k, next == null ? -1 : ClipOf(next), scale);
        }
        _flags[i] |= ObjAnim.PoseOwed;
    }

    /// <summary>Replace every live <c>_addIn</c> holding <paramref name="oldDef"/> with <paramref name="newDef"/>
    /// and rebind active animations.</summary>
    internal static int ReloadAddIn(ModelDef oldDef, ModelDef newDef)
    {
        int high = SceneDb.Objects.High, n = 0;
        for (int o = 1; o < high; o++)
        {
            if (!SceneDb.Objects.LiveAt(o) || !ReferenceEquals(_addIn[o], oldDef)) continue;
            if (ModelCache.Holds(newDef) && !ModelCache.TryAddRef(newDef)) continue;
            _addIn[o] = newDef;
            if (ModelCache.Holds(oldDef)) ModelCache.Release(oldDef);
            DbId id = SceneDb.Objects.IdAt(o);
            TreeBumped(id);
            RebindActiveRuns(id);
            ScanTree(o);
            Moved(o);
            n++;
        }
        return n;
    }
}
