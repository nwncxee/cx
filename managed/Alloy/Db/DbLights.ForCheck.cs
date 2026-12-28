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
        private readonly (Vector3, Vector3, bool, bool) _sun = (_sunAmb, _sunDif, _sunAmbSet, _sunDifSet);
        private readonly (float, float, float, int) _knobs = (Lighting.Flicker.V, Lighting.FlickerSpeed.V, Lighting.Overbright.V, Lighting.Fadeout.V);
        private readonly TileBuild.GridSnapshot _grid = TileBuild.SnapshotGridState();
        private readonly DbId _blind = SceneDb.BlindLights;
        private readonly DbChannelWrite? _sink = DbAnim.ChannelSink;
        private long _reusedWas = _reused;

        internal ForCheck()
        {
            Fresh();
            (_sunAmb, _sunDif, _sunAmbSet, _sunDifSet) = (default, default, false, false);
            (Lighting.Flicker.V, Lighting.FlickerSpeed.V, Lighting.Overbright.V, Lighting.Fadeout.V) = (1f, 1f, 0f, SceneInputs.FadeFramesBoot);
            SceneDb.BlindLights = default;
            DbInputs.TimeForCheck = 0f;
            DbEmitterChannels.Attach();
        }

        private static void Fresh()
        {
            DbInputs.Reset();
            SceneInputs.Revoke();
            ResetForSelfCheck();
            _cache.TableValid = false;
            FrameInputs.BeginAreaLights(0);
            FrameInputs.ResetLocalLights(0);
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
            (_sunAmb, _sunDif, _sunAmbSet, _sunDifSet) = _sun;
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
            bool kept = _reused != _reusedWas;
            _reusedWas = _reused;
            return $"{(kept ? "kept" : "walked")} {_walked} ({_tile} {_deduped}), in {_admitted} ({_static}), out {_skipped} ({_skipOff} {_skipReach} {_skipMul} {_skipBlack} {_skipAnimated}), area {_areaAmb} {_areaDif}";
        }
    }
}
