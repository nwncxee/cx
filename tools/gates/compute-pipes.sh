#!/usr/bin/env bash
# reaches: managed/* tools/gates/*
# A compute pipeline is VkBackend.CreateCompute (VkBackend.Resources.cs), from GLSL or from SPIR-V: it hands Rust
# the SPIR-V, and Rust builds the stage and the pipeline and frees the module. A compute stage built by hand -- a
# ShaderDesc or the SPIR-V CreateShader overload -- is a copy of that, and a copy is what leaks the module. No file
# is exempt: CreateCompute itself builds neither.
cd "$(dirname "$0")/../.." || exit 2
hits=$(git -c color.grep=never grep --untracked -nIE '(ShaderDesc|CreateShader)\(\s*ShaderStage\.Compute' -- managed)
[ -z "$hits" ] && exit 0
echo "$hits" >&2
echo "!! compute-pipes: a compute stage built by hand (above); call VkBackend.CreateCompute" >&2
exit 1
