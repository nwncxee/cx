using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Alloy.Mdl;
using CX.Framework;

namespace CX.Alloy.Db;

public static unsafe partial class DbAnim
{
    /// <summary>What a step asks here on its way, and what becomes of one that ends in the middle. Oracle: what the stand-ins were called with and
    /// answered, and the columns after it.</summary>
    private static void StepAnswers(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        SceneDb.SceneIsWorld[scene.Index] = true;
        SetSceneGate(scene, true);
        ModelDef heir = Chain();
        heir.Super = Chain();
        heir.Anims = [];
        heir.AnimScale = 2.5f;
        DbId obj = Subject(Chain(), scene, out _), child = Subject(heir, scene, out _);
        SceneDb.ObjFlags[obj.Index] |= ObjFlag.Creature;
        var before = PoseBefore;
        var after = PoseAfter;
        var rests = Layer.Rests;
        Layer.Rests = null;
        try
        {
            PlayAnimation(obj, "wave", 1f, RunFlags.Loop | RunFlags.NoFadeIn, 0f);
            Animate(scene, 0.125f);
            PoseAfter = &LayerQuiet;

            // the corrections are taken back by as much time as the step takes, and what that wrote is composed
            PoseBefore = &LayerNotes;
            _layerNoted.Answers = true;
            Animate(scene, 0.0625f);
            check.Expect(_layerNoted.Dt == 0.0625f, $"the pose layer hears of the step's own time ({_layerNoted.Dt})");
            int composed = ComposeCount[obj.Index];
            (_rRate[Slot(obj.Index, 0)], _layerNoted.Answers) = (0f, false);
            Animate(scene, 0.0625f); Settle();
            int still = ComposeCount[obj.Index] - composed;
            _layerNoted.Answers = true;
            Animate(scene, 0.0625f); Settle();
            check.Expect(ComposeCount[obj.Index] - composed - still > still, $"...and has whom it wrote to composed ({still} composed when it wrote nothing, {ComposeCount[obj.Index] - composed - still} when it did)");
            _rRate[Slot(obj.Index, 0)] = 1f;

            // one that throws ends the walk it is in, and the next is none the worse for it
            PoseBefore = &LayerThrows;
            bool threw = false;
            try { Animate(scene, 0.0625f); }
            catch (InvalidOperationException) { threw = true; }
            int left = _steps.Head->Depth;
            Layer.Rests = &LayerRests;
            bool asked = false;
            try { Animate(scene, 0.0625f); }
            catch (InvalidOperationException) { asked = true; }
            check.Expect(!asked, "a pose layer that has nothing to correct is not asked");
            Layer.Rests = null;
            PoseBefore = null;
            check.Expect(threw && left == 0, $"what throws in a step leaves nothing under way ({left} left)");
            float was = _rTime[Slot(obj.Index, 0)];
            Animate(scene, 0.0625f);
            check.Expect(MathF.Abs(_rTime[Slot(obj.Index, 0)] - was - 0.0625f) < 1e-4f, "...and the next step goes on from there");
            check.Expect(StepsAuditedNow().Length == 0, $"...with nobody forgotten, not{StepsAudited()}");

            // what is inherited is played at the heir's scale, also when it is found again
            PlayAnimation(child, "wave", 1f, RunFlags.Loop, 0f);
            float scale = _rPosScale[Slot(child.Index, 0)];
            RebindActiveRuns(child);
            check.Expect(scale != 1f && _rPosScale[Slot(child.Index, 0)] == scale, $"an animation that is bound anew keeps its scale ({_rPosScale[Slot(child.Index, 0)]}, want {scale})");

            // whoever goes looks at nobody
            LookAtBegin(child, obj, "leaf", "leaf", 60f, 30f, 0f);
            int row = child.Index;
            (_stepRows[row].Dangly, _stepRows[row].Skin, _stepRows[row].SpeedRate, _stepRows[row].VisRate) = (true, true, 1f, 1f);
            Drop(child);
            StepRow gone = _stepRows[row];
            check.Expect(!gone.Dangly && !gone.Skin && gone.SpeedRate == 0f && gone.VisRate == 0f, "...and leaves nothing to whoever has its row next");
            check.Expect(_stepRows[row].Look == StepLooks.None && StepsAuditedNow().Length == 0, $"an object that is gone neither plays nor looks, not{StepsAudited()}");
        }
        finally
        {
            PoseBefore = before;
            PoseAfter = after;
            Layer.Rests = rests;
            Drop(obj);
            SetSceneGate(scene, false);
            SceneDb.Scenes.Free(scene);
        }
    }

    /// <summary>Whoever is told to walk walks, whatever lies over it, and nothing is lost before an object has as many as it can: then the oldest
    /// add-in makes room. The engine's list has no end.</summary>
    private static void WalksUnderAddIns(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        SceneDb.SceneIsWorld[scene.Index] = true;
        SetSceneGate(scene, true);
        ModelDef m = Chain();
        DbId obj = Subject(m, scene, out _), other = Subject(m, scene, out _);
        (int full, bool said) = (_queueFull, _fullSaid.Queue);
        _fullSaid.Queue = true;
        try
        {
            PlayAnimation(other, "wave", 1f, RunFlags.Loop | RunFlags.NoFadeIn, 0f);
            for (int k = 0; k < BlockRuns; k++) PlayAnimation(obj, "wave", 1f + k, RunFlags.Loop | RunFlags.AddIn | RunFlags.NoReuse, 0f);
            int block = _block[obj.Index];
            PlayAnimation(obj, "wave", 1f + BlockRuns, RunFlags.Loop | RunFlags.AddIn | RunFlags.NoReuse, 0f);
            check.Expect(_runN[obj.Index] == BlockRuns + 1 && _block[obj.Index] != block && _rRate[Slot(obj.Index, 0)] == 1f + BlockRuns && _rRate[Slot(obj.Index, BlockRuns)] == 1f && _queueFull == full,
                         $"one more than a block has room for has a longer one ({_runN[obj.Index]} in {_block[obj.Index]}, not {block})");
            for (int k = BlockRuns + 1; k < MaxRuns; k++) PlayAnimation(obj, "wave", 1f + k, RunFlags.Loop | RunFlags.AddIn | RunFlags.NoReuse, 0f);
            check.Expect(_runN[obj.Index] == MaxRuns && _queueFull == full, $"as many add-ins as there is room for ({_runN[obj.Index]}) push nobody out ({_queueFull - full})");
            PlayAnimation(obj, "wave", 0.5f, RunFlags.Loop | RunFlags.NoFadeIn | RunFlags.NoReuse, 0f);
            int last = Slot(obj.Index, MaxRuns - 1);
            check.Expect(_runN[obj.Index] == MaxRuns && _rRate[last] == 0.5f && (_rFlags[last] & RunFlags.AddIn) == 0 && _rRate[last - 1] == 2f && _queueFull == full + 1,
                         $"a walk under them plays, and the oldest of them is gone (speeds {_rRate[last]} and {_rRate[last - 1]}, {_queueFull - full} counted)");
            PlayAnimation(obj, "wave", 99f, RunFlags.Loop | RunFlags.AddIn | RunFlags.NoReuse, 0f);
            check.Expect(_rRate[Slot(obj.Index, 0)] == 99f && _rRate[last] == 0.5f && _rRate[last - 1] == 3f, "...and goes on when one more is laid over it");
            float was = _rTime[last];
            Animate(scene, 0.0625f);
            check.Expect(MathF.Abs(_rTime[last] - was - 0.03125f) < 1e-5f, $"...and it moves ({was} to {_rTime[last]})");
            check.Expect(_runN[other.Index] == 1 && _rRate[Slot(other.Index, 0)] == 1f, "nobody else's animations are touched");
            check.Expect(StepsAuditedNow().Length == 0, $"nobody is forgotten, not{StepsAudited()}");
        }
        finally
        {
            (_queueFull, _fullSaid.Queue) = (full, said);
            Drop(other);
            Drop(obj);
            SetSceneGate(scene, false);
            SceneDb.Scenes.Free(scene);
        }
    }

    /// <summary>What the game changes as it hears of an event counts for the rest of the walk, and a step within it that throws ends alone.</summary>
    private static void InTheMiddleOfAWalk(Checker check, ExtenderLog log)
    {
        DbId scene = SceneDb.Scenes.Alloc();
        SceneDb.SceneIsWorld[scene.Index] = true;
        SetSceneGate(scene, true);
        ModelDef m = Chain();
        DbId other = Subject(m, scene, out _), obj = Subject(m, scene, out _);
        SceneDb.ObjFlags[other.Index] |= ObjFlag.Creature;
        var before = PoseBefore;
        var after = PoseAfter;
        var rests = Layer.Rests;
        nint shell = EventShell(check, log, obj, out bool freshTables);
        try
        {
            PoseBefore = null;
            PoseAfter = null;
            Layer.Rests = null;
            PlayAnimation(other, "wave", 1f, RunFlags.Loop | RunFlags.NoFadeIn, 0f);
            PlayAnimation(obj, "wave", 1f, RunFlags.Loop | RunFlags.NoFadeIn, 0f);
            byte* any = stackalloc byte[2] { (byte)'*', 0 };
            Listen(shell, (nint)(delegate* unmanaged<nint, byte*, nint, void>)&OnEventDoes, any);

            // the last who began is the first who is stepped
            int heard = 0;
            _eventDoes.What = () => { heard++; PoseBefore = &LayerNotes; };
            (_layerNoted.Dt, _layerNoted.Answers) = (0f, false);
            Animate(scene, 0.5f);
            check.Expect(heard == 1 && _layerNoted.Dt == 0.5f, $"a pose layer that comes in while an event is heard ({heard}) is asked of the next in the same walk ({_layerNoted.Dt})");

            int within = 0, left = 0;
            bool threw = false;
            heard = 0;
            PoseBefore = &LayerThrows;
            _eventDoes.What = () =>
            {
                if (heard++ != 0) return;
                within = _steps.Head->Depth;
                try { AnimateObject(other, 0.0625f); }
                catch (InvalidOperationException) { threw = true; }
                left = _steps.Head->Depth;
                PoseBefore = null;
            };
            float was = _rTime[Slot(other.Index, 0)];
            Animate(scene, 1.375f);
            check.Expect(threw && within > 0 && left == within, $"a step within a step that throws leaves the outer one under way ({left} of {within} jobs)");
            check.Expect(heard == 2 && _rTime[Slot(obj.Index, 0)] == 1.875f - 1e-5f, $"...which hears of its other marks too ({heard}) and comes to its end ({_rTime[Slot(obj.Index, 0)]})");
            check.Expect(_steps.Head->Depth == 0 && StepsAuditedNow().Length == 0, $"...with nothing left and nobody forgotten, not{StepsAudited()}");
            _eventDoes.What = null;
            Animate(scene, 0.0625f);
            check.Expect(_rTime[Slot(other.Index, 0)] != was, "...and the other plays on");
        }
        finally
        {
            _eventDoes.What = null;
            PoseBefore = before;
            PoseAfter = after;
            Layer.Rests = rests;
            DropEventShell(obj.Index, shell, freshTables);
            Drop(obj);
            Drop(other);
            SetSceneGate(scene, false);
            SceneDb.Scenes.Free(scene);
        }
    }

    private sealed class EventDoesState { internal Action? What; }
    private static readonly EventDoesState _eventDoes = new();
    [UnmanagedCallersOnly] private static void OnEventDoes(nint self, byte* name, nint data) => _eventDoes.What?.Invoke();

    /// <summary>Whoever was left without a box by what was told before is not looked at again.</summary>
    private static void CarriedOutOfReach(Checker check)
    {
        DbId scene = SceneDb.Scenes.Alloc(), obj = Subject(Chain(), scene, out int first);
        int i = obj.Index;
        (Vector3 lo, Vector3 hi) = (SceneDb.HitPartBMin[first], SceneDb.HitPartBMax[first]);
        try
        {
            HitFeed.NoteObject(obj);
            (SceneDb.HitPartBMin[first], SceneDb.HitPartBMax[first]) = (-Vector3.One, Vector3.One);
            var carried = new StepTold { What = Told.Carried, Obj = i };
            foreach (float none in (float[])[0f, float.NaN])
            {
                SceneDb.HitObjSphereR[i] = none;
                Do(in carried);
                check.Expect(!(SceneDb.HitObjSphereR[i] > 0f), $"one without a box ({none}) is given none ({SceneDb.HitObjSphereR[i]})");
            }
            SceneDb.HitObjSphereR[i] = 0.5f;
            Do(in carried);
            check.Expect(MathF.Abs(SceneDb.HitObjSphereR[i] - MathF.Sqrt(3f)) < 1e-4f, $"...and one with a box has it where it is now ({SceneDb.HitObjSphereR[i]})");
        }
        finally
        {
            (SceneDb.HitPartBMin[first], SceneDb.HitPartBMax[first]) = (Vector3.One, -Vector3.One);
            HitBounds.Refresh(i);
            (SceneDb.HitPartBMin[first], SceneDb.HitPartBMax[first]) = (lo, hi);
            Drop(obj);
            SceneDb.Scenes.Free(scene);
        }
    }

    private sealed class LayerNoteState { internal float Dt; internal bool Answers; }
    private static readonly LayerNoteState _layerNoted = new();
    private static bool LayerNotes(DbId obj, float dt) { _layerNoted.Dt = dt; return _layerNoted.Answers; }
    private static bool LayerRests() => true;
    private static bool LayerThrows(DbId obj, float dt) => throw new InvalidOperationException("a check");
}
