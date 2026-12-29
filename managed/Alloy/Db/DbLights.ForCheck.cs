using System;
using System.Numerics;
using CX.Framework;

namespace CX.Alloy.Db;

internal static partial class DbLights
{
    /// <summary>The lights and inputs of a session put aside for a scene that brings its own: the three tables they are read from, the
    /// registries, the kept rig, the sun's colours, the fades, the knobs and the terms of the frame.</summary>
    internal sealed class ForCheck : IDisposable
    {
        private readonly nint _lights = SceneDb.Lights.FreshForCheck(), _tiles = SceneDb.Tiles.FreshForCheck(), _cameras = SceneDb.Cameras.FreshForCheck();
        private readonly (Vector3, Vector3, bool, bool) _sunWas = (_sun.Ambient, _sun.Diffuse, _sun.AmbientSet, _sun.DiffuseSet);
        private readonly (float, float, float, int) _knobs = (Lighting.Flicker.V, Lighting.FlickerSpeed.V, Lighting.Overbright.V, Lighting.Fadeout.V);
        private readonly TileBuild.GridSnapshot _grid = TileBuild.SnapshotGridState();
        private readonly DbId _blind = SceneDb.BlindLights;
        private readonly DbChannelWrite? _sink = DbAnim.ChannelSink;
        private long _reusedWas = LightRig.Now.Reused;

        internal ForCheck()
        {
            Fresh();
            (_sun.Ambient, _sun.Diffuse, _sun.AmbientSet, _sun.DiffuseSet) = (default, default, false, false);
            (Lighting.Flicker.V, Lighting.FlickerSpeed.V, Lighting.Overbright.V, Lighting.Fadeout.V) = (1f, 1f, 0f, SceneInputs.FadeFramesBoot);
            SceneDb.BlindLights = default;
            DbInputs.TimeForCheck = 0f;
            DbEmitterChannels.Attach();
        }

        private static void Fresh()
        {
            DbInputs.Reset();
            SceneInputs.Revoke();
            LightRig.ForgetForCheck(all: true);
            FrameInputs.BeginAreaLights();
            FrameInputs.ResetLocalLights();
            (FrameInputs.HasAreaAmbient, FrameInputs.HasAreaDiffuse, FrameInputs.HasSun, FrameInputs.Blind, FrameInputs.HasFocus) = (false, false, false, false, false);
            (FrameInputs.AreaAmbient, FrameInputs.AreaDiffuse, FrameInputs.AreaDiffuseDir, FrameInputs.SunDir, FrameInputs.Focus) = (default, default, default, default, default);
            (FrameInputs.HasCamera, FrameInputs.HasSceneCam, FrameInputs.HasPerspective, FrameInputs.FogOn, FrameInputs.HasAreaFogAmount) = (false, false, false, false, false);
            (FrameInputs.Interior, FrameInputs.Night, FrameInputs.AreaPtr, FrameInputs.AreaExtent, FrameInputs.SkyLight, FrameInputs.ChanceLightning) = (false, false, 0, default, default, 0);
            (FrameInputs.CameraPos, FrameInputs.CameraRot, FrameInputs.SceneCamPos, FrameInputs.SceneCamFwd, FrameInputs.LightsWithCube) = (default, default, default, default, 0);
        }

        public void Dispose()
        {
            TileBuild.ResetAll();
            TileBuild.RestoreGridState(_grid);
            Fresh();
            (_sun.Ambient, _sun.Diffuse, _sun.AmbientSet, _sun.DiffuseSet) = _sunWas;
            (Lighting.Flicker.V, Lighting.FlickerSpeed.V, Lighting.Overbright.V, Lighting.Fadeout.V) = _knobs;
            SceneDb.BlindLights = _blind;
            DbInputs.TimeForCheck = null;
            DbAnim.ChannelSink = _sink;
            SceneDb.Cameras.PutBackForCheck(_cameras);
            SceneDb.Tiles.PutBackForCheck(_tiles);
            SceneDb.Lights.PutBackForCheck(_lights);
        }

        /// <summary>Whether the last frame took the rig it had, and what the last walk counted.</summary>
        internal string Counted()
        {
            bool kept = LightRig.Now.Reused != _reusedWas;
            _reusedWas = LightRig.Now.Reused;
            ref LightRig.Counts n = ref LightRig.Now.Counts;
            return $"{(kept ? "kept" : "walked")} {n.Walked} ({n.Tile} {n.Deduped}), in {n.Admitted} ({n.Fixed}), out {n.Skipped} ({n.Off} {n.NoReach} {n.NoStrength} {n.Black} {n.Posed}), area {n.Ambient} {n.Diffuse}";
        }
    }
}
