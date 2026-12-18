#!/usr/bin/env bash
# reaches: default.nix managed/cx_managed.csproj tools/gates/*
# shaderc and VMA are fetched twice, from the same two NuGet packages: by default.nix, which stages them for every
# build inside a Nix shell (CX_VK_NATIVE), and by managed/cx_managed.csproj, whose publish stages them where there
# is no Nix -- the release runners. PR CI only runs the first, so a version bumped in one file alone, or a VMA
# download whose copy path still names the old version and so matches no file, would first fail on a tag. This
# gate holds the versions equal; tools/nuget-native.sha256 pins the bytes on both paths.
cd "$(dirname "$0")/../.." || exit 2
nix_version() { # <attr>: the version in default.nix's `<attr> = { id = "..."; version = "..."; };`
  awk -v a="$1" '$1 == a && $2 == "=" { on = 1 } on && $1 == "version" { gsub(/[";]/, "", $3); print $3; exit }' default.nix
}
proj=managed/cx_managed.csproj
rc=0
same() { # <what> <default.nix's value> <the csproj's value>
  if [ -z "$2" ] || [ -z "$3" ]; then
    echo "!! vk-native-versions: $1 was not found (default.nix: '$2', $proj: '$3') -- did a declaration change shape?" >&2; rc=1
  elif [ "$2" != "$3" ]; then
    echo "!! vk-native-versions: $1 is $2 in default.nix and $3 in $proj; bump both, with new digests in tools/nuget-native.sha256" >&2; rc=1
  fi
}
shaderc_nix=$(nix_version nugetShaderc)
vma_nix=$(nix_version nugetVma)
shaderc_ref=$(sed -n 's/.*<PackageReference Include="Silk\.NET\.Shaderc\.Native" Version="\([^"]*\)".*/\1/p' "$proj")
vma_download=$(sed -n 's/.*<PackageDownload Include="Vortice\.VulkanMemoryAllocator" Version="\[\([^]"]*\)\]".*/\1/p' "$proj")
vma_path=$(sed -n 's|.*vortice\.vulkanmemoryallocator/\([^/]*\)/runtimes/.*|\1|p' "$proj")
same "the shaderc package version" "$shaderc_nix" "$shaderc_ref"
same "the VMA package version" "$vma_nix" "$vma_download"
same "the VMA version in the path the csproj copies the library from" "$vma_nix" "$vma_path"
exit $rc
