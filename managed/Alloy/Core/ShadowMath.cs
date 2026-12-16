using System;
using System.Numerics;
using System.Runtime.InteropServices;
using CX.Framework;

namespace CX.Alloy;

/// <summary>
/// Pure light-space matrix math for the shadow-map pipeline. No engine or GL deps -- exercised headless by
/// <see cref="SelfCheck"/>. Built with System.Numerics (row-vector, row-major, RH); NWN's world is Z-up, and
/// the GL-facing layout and handedness reconciliation happens where these feed a shader.
/// </summary>
public static partial class ShadowMath
{
    /// <summary>
    /// Light view-projection for a directional light along unit <paramref name="lightDir"/>, fitted to the
    /// sphere (<paramref name="center"/>, <paramref name="radius"/>). <paramref name="upstreamMargin"/>
    /// extends the frustum TOWARD the light, so a caster between light and sphere clears the near plane.
    /// </summary>
    /// <param name="upX">the caller's <see cref="LatchUpX"/> verdict; null picks by the bare threshold.</param>
    public static Matrix4x4 DirectionalLightViewProj(Vector3 lightDir, Vector3 center, float radius, float upstreamMargin, int mapSize = 0,
                                                     bool? upX = null)
        => RustHost.P19TailsShadowDirectionalVp(lightDir, center, radius, upstreamMargin, mapSize, upX);

    /// <summary>
    /// Half-extent of sun cascade <paramref name="i"/> of <paramref name="count"/>, out to
    /// <paramref name="maxDist"/> world units. The cascades are CONCENTRIC on the shadow focus, not fitted to
    /// camera-frustum corners: a fit that does not depend on camera orientation cannot re-shape as the camera
    /// orbits, which is what keeps the texel snap locked to the world. Radii halve inward.
    /// </summary>
    public static float CascadeRadius(int i, int count, float maxDist)
        => RustHost.P19TailsShadowCascadeRadius(i, count, maxDist);

    /// <summary>The sun's penumbra scale -- shadow-map TEXELS of penumbra radius per unit of STORED depth
    /// between receiver and blocker, for a sun of angular diameter <paramref name="angleDeg"/> over a
    /// <paramref name="mapSize"/>-texel cascade. One number for every cascade, since a cascade's depth range
    /// over its texel is always the map size. 0 for a non-positive input: the receiver reads that as no search.</summary>
    public static float SunPenumbraScale(float angleDeg, int mapSize)
        => RustHost.P19TailsShadowSunPenumbraScale(angleDeg, mapSize);

    /// <summary>
    /// One face of a point light's depth cube: a 90&deg; perspective from <paramref name="lightPos"/> along
    /// face <paramref name="face"/> (0..5 = +X,-X,+Y,-Y,+Z,-Z), fitted to [<paramref name="near"/>,
    /// <paramref name="far"/>]. The standard GL cube-map face basis, so the face round-trips with a
    /// <c>samplerCube</c> sampled by <c>fragWorld - lightPos</c>. RH lookAt * D3D [0,1] * GL clip-z remap.
    /// </summary>
    public static Matrix4x4 PointLightFaceViewProj(Vector3 lightPos, int face, float near, float far)
        => RustHost.P19TailsShadowPointFaceVp(lightPos, face, near, far);

    /// <summary>Inverse of the point-light face projection's stored depth: a device depth <paramref name="sd"/>
    /// -&gt; the view-space distance along that face's major axis (<c>sd=0</c> near, <c>sd=1</c> far). The
    /// receiver compares with the SAME formula against <c>max(|dx|,|dy|,|dz|)</c> of
    /// <c>fragWorld-lightPos</c>: raw device depth is nearly all ~1.0 and compares badly.</summary>
    public static float LinearizeFaceDepth(float sd, float near, float far)
        => RustHost.P19TailsShadowLinearizeFaceDepth(sd, near, far);

    /// <summary>The VIEW half of <see cref="PointLightFaceViewProj"/> alone -- what the probe capture
    /// hands the cluster build, which needs the face's view without its projection. Shares the one face
    /// basis rather than restating it: a duplicated up vector would mis-bin exactly one face's lights.</summary>
    public static Matrix4x4 CubeFaceView(Vector3 eye, int face)
        => RustHost.P19TailsShadowCubeFaceView(eye, face);

    /// <summary>Look direction of cube face <paramref name="face"/> -- the caster cull's "is this in front of
    /// the face" axis. Exposed rather than duplicated at the call site: a face axis that disagreed with the
    /// matrix it culls for would drop exactly the casters that face actually sees.</summary>
    public static Vector3 CubeFaceForward(int face)
        => RustHost.P19TailsShadowCubeFaceFwd(face);

    /// <summary>Radius slack every caller of <see cref="SphereInCameraFrustum"/> applies: covers the
    /// mirrored reflection-subframe camera and one frame of camera-turn latency without re-introducing pop.
    /// One constant on purpose -- the light cull and the cube-bake cull must give the same answer to "is this
    /// light visible", or a light one keeps is starved by the other.</summary>
    public const float FrustumCullSlack = 1.25f;

    /// <summary>Sphere-vs-camera-frustum visibility (conservative: the per-plane tests never cull a visible
    /// sphere, and may keep a corner-outside one). The camera basis is built from a LOOK-AT point (the chase
    /// camera has no roll; world is Z-up), deliberately NOT from the captured view quaternion.
    /// <paramref name="fovy"/> is degrees as SetPerspective delivers it; a degenerate look-at keeps it.</summary>
    public static bool SphereInCameraFrustum(Vector3 p, float r, Vector3 camPos, Vector3 lookAt,
                                             float fovy, float aspect, float near, float far)
        => RustHost.P19TailsShadowSphereInFrustum(p, r, camPos, lookAt, fovy, aspect, near, far);

    /// <summary>The camera frustum as six inward-facing planes from the same roll-free basis
    /// <see cref="SphereInCameraFrustum"/> builds, each pushed OUT by <paramref name="slack"/> world units.
    /// Order: near, far, left, right, bottom, top. A degenerate forward keeps everything.</summary>
    internal static void ReceiverPlanes(Vector3 camPos, Vector3 camFwd, float fovy, float aspect, float near,
                                      float far, float slack, Span<CullPlane> planes)
        => RustHost.P19TailsShadowReceiverPlanes(
            camPos, camFwd, fovy, aspect, near, far, slack, MemoryMarshal.Cast<CullPlane, float>(planes));

    /// <summary>Can a caster's shadow reach the receiver frustum? The C# twin of the gather dispatch's test,
    /// term for term: the shadow volume is bounded by the convex hull of two spheres -- the caster's own and
    /// the extrusion's end -- and that hull misses the frustum only if BOTH spheres sit wholly outside ONE
    /// plane. Conservative: a caster this rejects casts on no visible pixel; one it keeps may still not.</summary>
    internal static bool ShadowReaches(ReadOnlySpan<CullPlane> planes, Vector3 p0, float r0, Vector3 p1, float r1)
        => RustHost.P19TailsShadowReaches(MemoryMarshal.Cast<CullPlane, float>(planes), p0, r0, p1, r1);

    /// <summary>The sun extrusion -- the caster swept along the light to the fit's far extent
    /// (<paramref name="along"/> from <paramref name="focus"/>), radius unchanged.</summary>
    internal static bool SunShadowReaches(ReadOnlySpan<CullPlane> planes, Vector3 c, float r, Vector3 dir, Vector3 focus, float along)
        => RustHost.P19TailsShadowSunReaches(MemoryMarshal.Cast<CullPlane, float>(planes), c, r, dir, focus, along);

    /// <summary>The local-light extrusion -- the tangent cone from the light through the caster, out
    /// to the light's reach. The cone is wider than the caster at the caster's own depth
    /// (<c>dist * tan(a) &gt; r</c>), so both end radii are inflated by <c>dist / (dist - r)</c>; a light
    /// inside the caster keeps it.</summary>
    internal static bool CubeShadowReaches(ReadOnlySpan<CullPlane> planes, Vector3 c, float r, Vector3 light, float reach)
        => RustHost.P19TailsShadowCubeReaches(MemoryMarshal.Cast<CullPlane, float>(planes), c, r, light, reach);

    /// <summary>A ground-ish focus point for the shadow map: march from the camera along its forward until it
    /// has descended <paramref name="dist"/> world units, so the map centres on the visible ground rather
    /// than on the elevated camera position. Camera forward is the view-space -Z axis rotated into world by
    /// the camera quaternion (SetViewTransform treats it as camera-&gt;world); <paramref name="dist"/>&lt;=0 = off.</summary>
    public static Vector3 CameraGroundFocus(Vector3 camPos, Quaternion camRot, float dist)
        => RustHost.P19TailsShadowCameraGroundFocus(camPos, camRot, dist);

    /// <summary>View-space forward (into the screen) = -Z (OpenGL). Rotated by the camera quaternion it gives
    /// the world direction the camera looks along.</summary>
    private static readonly Vector3 ViewForward = new(0f, 0f, -1f);

    /// <summary>World point -> light NDC (x,y in [-1,1] across the map; z the stored depth). For sampling/tests.</summary>
    public static Vector3 WorldToLightNdc(Matrix4x4 lightViewProj, Vector3 world)
        => RustHost.P19TailsShadowWorldToNdc(in lightViewProj, world);

    private static Vector3 Normalize(Vector3 v) => RustHost.P19TailsShadowNormalizeDir(v);

    /// <summary>An up vector not parallel to the light, so LookAt doesn't degenerate. Prefers world up (+Z,
    /// NWN Z-up); falls back to +X when the light is near-vertical.</summary>
    private static Vector3 PerpendicularUp(Vector3 dir) => RustHost.P19TailsShadowPerpUp(dir);

    /// <summary>Hysteresis on the +Z/+X up switch, one latch per light. The switch turns the basis 90 degrees,
    /// which moves the texel snap grid and re-keys every bake, so a light hovering at the threshold (near-vertical
    /// rain under a gusting wind, the sun at zenith) must not flip on every frame it crosses it.</summary>
    public static bool LatchUpX(ref bool upX, Vector3 lightDir)
    {
        upX = RustHost.P19TailsShadowLatchUpX(upX, lightDir);
        return upX;
    }
}
