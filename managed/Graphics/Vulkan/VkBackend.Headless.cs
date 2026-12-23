using System;
using System.Collections.Generic;
using CX.Framework;
using CX.Rhi;

namespace CX.Graphics.Rhi;

/// <summary>The self-checks' device: no GPU behind it, so nothing is made. Each create answers an id of its own and keeps the
/// name it was asked under, an upload succeeds and goes nowhere, and a call that reaches Rust finds a null device and is
/// refused. What a pass fills and binds can then be read where no driver is installed.</summary>
internal sealed unsafe partial class VkBackend
{
    /// <summary>What a <see cref="Headless"/> device hands out, null on a real one.</summary>
    internal sealed class HeadlessIds
    {
        private readonly List<string> _names = ["null"];

        /// <summary>The next id, under <paramref name="name"/>. No two kinds of object share one.</summary>
        public uint Make(string? name)
        {
            if (name is not { Length: > 0 }) name = "unnamed";
            string own = name;
            for (int k = 2; Numbered && _names.Contains(own); k++) own = $"{name} #{k}";
            _names.Add(own);
            return (uint)_names.Count - 1;
        }

        /// <summary>A name asked for again gets a number, so two objects made under one can be told apart.</summary>
        public bool Numbered;

        /// <summary>The name <paramref name="id"/> was made under.</summary>
        public string Name(uint id) => id < _names.Count ? _names[(int)id] : $"foreign {id}";

        /// <summary>The sky view's map, which is Rust's on a device; 0 before one is baked.</summary>
        public uint SkyMap;

        /// <summary>What a program that was built, and handed to the check instead of a device, declares.</summary>
        public Func<ProgGot, ProgView?>? Program;

        /// <summary>Handed each loose block a fill staged, with its members.</summary>
        public Action<LooseMember[], byte[]>? Filled;

        /// <summary>Handed the frame of each world pass in place of Rust, and answers whether it was recorded; with none Rust
        /// is asked, which refuses a device that is not there.</summary>
        public Func<RustAlloyWorldFrame, bool>? World;

        /// <summary>The members of a block handed to Rust without some of them, by its handle there.</summary>
        public readonly Dictionary<ulong, LooseMember[]> Whole = [];
    }

    /// <summary>Set on the self-checks' device alone.</summary>
    internal HeadlessIds? Fake { get; }

    /// <summary>A device for a check that reads what is filled and bound, with uniform offsets on
    /// <paramref name="uniformAlign"/> bytes and mesh shaders offered.</summary>
    internal static VkBackend Headless(ExtenderLog log, int uniformAlign) => new(log, uniformAlign);

    private VkBackend(ExtenderLog log, int uniformAlign)
    {
        _log = log;
        _thread = Environment.CurrentManagedThreadId;
        Caps = new DeviceCaps(16384, 2048, 8, 4, 48, 192, 32, 16, 1024, uniformAlign, 64, 16f);
        _feat = new VkNative.DeviceFeaturesFfi { DepthClamp = 1, MeshShaders = 1 };
        Fake = new HeadlessIds();
    }

    private static string FakeName(in SamplerDesc d)
        => $"smp {d.Min}/{d.Mag}/{d.Mip}/{d.Wrap}{(d.WrapT is { } t ? $"-{t}" : "")}{(d.Compare is { } c ? $"/{c}" : "")}";
}
