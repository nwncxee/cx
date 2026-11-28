using System;

namespace CX.Alloy;

/// <summary>Marks a layer input the composite takes: CX0012 refuses building one but through its own factories, each of
/// which undoes the layer's jitter one way.</summary>
[AttributeUsage(AttributeTargets.Struct)]
internal sealed class ComposedLayerAttribute : Attribute;
