#!/usr/bin/env bash
# The jittered-layer compiler rule's approved examples: planted passes that hand the final composite a layer, compiled
# against tools/analyzers/, the CX0012 lines the compiler printed read back. The composite, its layer input and the
# marker on it are planted stand-ins with the real names, which is all the rule reads. Oracle: the planted files and
# the lines written by hand below. Needs the .NET SDK, so tools/approved-examples.sh (CI's examples job) runs it, not tools/gates/run.sh.
cd "$(dirname "$0")/../.."
repo=$PWD
rc=0
tmp=$(mktemp -d)
trap 'rm -rf "$tmp"' EXIT

cat > "$tmp/fixture.csproj" <<EOF
<Project Sdk="Microsoft.NET.Sdk">
  <PropertyGroup>
    <TargetFramework>net10.0</TargetFramework>
    <Nullable>enable</Nullable>
    <OutputType>Library</OutputType>
  </PropertyGroup>
  <ItemGroup>
    <ProjectReference Include="$repo/tools/analyzers/cx_analyzers.csproj" OutputItemType="Analyzer" ReferenceOutputAssembly="false" />
  </ItemGroup>
</Project>
EOF
printf '%s\n' '[*.cs]' 'dotnet_diagnostic.CX0012.severity = error' > "$tmp/.editorconfig"
mkdir -p "$tmp/planted"

cat > "$tmp/planted/Shim.cs" <<'EOF'
using System;
using System.Numerics;
namespace Planted;
public struct ImageId { public uint Value; public bool IsNull => Value == 0; }
public sealed class VkBackend { }
[AttributeUsage(AttributeTargets.Struct)]
internal sealed class ComposedLayerAttribute : Attribute { }
internal static class PostChain
{
    internal static float JitterX, JitterY;
    internal static Vector2 JitterUv => new(JitterX * 0.5f, JitterY * 0.5f);
}
internal static class PostChainVk
{
    [ComposedLayer]
    internal readonly record struct GlowInput(ImageId Layer, Vector2 Uv = default)
    {
        internal static GlowInput Resolved(ImageId held) => new(held);
        internal static GlowInput Shifted(ImageId raw) => new(raw, PostChain.JitterUv);
        internal static GlowInput None => default;
    }
    internal static bool Record(VkBackend vk, GlowInput glow, ImageId into) => vk != null && !glow.Layer.IsNull && !into.IsNull;
}
EOF

# E28
# Given a new pass that hands the final composite a layer drawn with the jitter, with nothing undoing it
# When ./build.sh runs
# Then the build fails, and the error says to resolve the layer over frames or shift it by the jitter
cat > "$tmp/planted/E28.cs" <<'EOF'
namespace Planted;
internal static class E28
{
    internal static bool Draw(VkBackend vk, ImageId sparks, ImageId into) =>
        PostChainVk.Record(vk, new PostChainVk.GlowInput(sparks), into);
}
EOF
cat > "$tmp/planted/E28With.cs" <<'EOF'
namespace Planted;
internal static class E28With
{
    internal static bool Draw(VkBackend vk, ImageId sparks, ImageId into) =>
        PostChainVk.Record(vk, PostChainVk.GlowInput.Resolved(sparks) with { Uv = default }, into);
}
EOF
cat > "$tmp/planted/E28Default.cs" <<'EOF'
namespace Planted;
internal static class E28Default
{
    internal static bool Draw(VkBackend vk, ImageId into) =>
        PostChainVk.Record(vk, default, into);
}
EOF

# E29
# Given the same pass, with the layer resolved over frames or shifted by the jitter first
# When ./build.sh runs
# Then it builds, and the layer joins the frame
cat > "$tmp/planted/E29.cs" <<'EOF'
namespace Planted;
internal static class E29
{
    internal static bool Draw(VkBackend vk, ImageId sparks, ImageId held, ImageId into) =>
        PostChainVk.Record(vk, held.IsNull ? PostChainVk.GlowInput.Shifted(sparks) : PostChainVk.GlowInput.Resolved(held), into);
}
EOF

out=$(dotnet build "$tmp/fixture.csproj" -nologo -v q -clp:NoSummary 2>&1)
cx=$(printf '%s\n' "$out" | grep -o '[A-Za-z0-9.]*\.cs([0-9]*,[0-9]*): error CX0012.*' | sed 's# \[/.*##' | sort -u)
# The only error this fixture is MEANT to print is CX0012; anything else is the fixture's own failure.
other=$(printf '%s\n' "$out" | grep -oE 'error [A-Z]+[0-9]+' | grep -vx 'error CX0012' | sort -u)
if [ -n "$other" ] || printf '%s\n' "$out" | grep -q 'MSB9008'; then
  echo "!! jittered layer approved examples: the fixture project did not restore, load or compile" \
       "(${other:-MSB9008}) -- $out" >&2; exit 2
fi
printf '%s\n' "$cx" | grep -q "^E28.cs(5,.*resolve the layer over frames or shift it by the jitter" \
  || { echo "!! E28: no CX0012 at E28.cs line 5 saying to resolve the layer over frames or shift it by the jitter -- the compiler printed: ${cx:-no CX0012 at all}"; rc=1; }
for f in E28With E28Default; do
  printf '%s\n' "$cx" | grep -q "^$f.cs(5," || { echo "!! E28: no CX0012 at $f.cs line 5 -- the compiler printed: ${cx:-no CX0012 at all}"; rc=1; }
done
! printf '%s\n' "$cx" | grep -q "^E29.cs(" || { echo "!! E29: CX0012 refused the resolved or shifted layer -- $cx"; rc=1; }
! printf '%s\n' "$cx" | grep -q "^Shim.cs(" || { echo "!! the layer's own factories were refused -- $cx"; rc=1; }

[ $rc = 0 ] || echo "!! jittered layer approved examples: FAILED (above)" >&2
exit $rc
