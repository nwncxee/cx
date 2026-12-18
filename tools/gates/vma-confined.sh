#!/usr/bin/env bash
# reaches: managed/* tools/gates/* tools/analyzers/*
# The device is the backend's, so the Rust backend's exports (cxrs_vk_*) are called under managed/Graphics/ alone,
# and the virtual-block family among them keeps books in a named set of files. The RULE is CX0005
# (tools/analyzers/VulkanDevice.cs), which the compiler checks: it knows an extern from a managed wrapper of the
# same prefix, which a grep cannot. This gate does the one thing the compiler cannot -- refuse a name in that list that no file in
# the tree answers to, so a deleted or renamed book-keeper leaves no standing permission behind it. The list is
# read out of VulkanDevice.cs, never restated here.
cd "$(dirname "$0")/../.." || exit 2
python3 -I tools/gates/confined.py vma-confined tools/analyzers/VulkanDevice.cs CX0005 "a VMA virtual block"
