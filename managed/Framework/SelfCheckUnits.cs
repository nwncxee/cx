using System.Diagnostics.CodeAnalysis;
using System.Globalization;
using System.Reflection;

namespace CX.Framework;

/// <summary>Discovers <see cref="SelfCheckSuiteAttribute"/> methods by phase and runs each in a <see cref="SelfCheckGuard.Isolate"/> scope.</summary>
public static partial class SelfCheckUnits
{
    /// <summary>A registered suite: its unit name and its method.</summary>
    public readonly record struct Suite(string Name, MethodInfo Method);

    /// <summary>Every method marked <see cref="SelfCheckSuiteAttribute"/> for <paramref name="phase"/>, by name, since
    /// <c>GetTypes()</c> order is unstable.</summary>
    [UnconditionalSuppressMessage("Trimming", "IL2026", Justification = "cx_managed.csproj roots this assembly (TrimmerRootAssembly), so no type is trimmed.")]
    [UnconditionalSuppressMessage("Trimming", "IL2070", Justification = "cx_managed.csproj roots this assembly (TrimmerRootAssembly), so no method is trimmed.")]
    [UnconditionalSuppressMessage("Trimming", "IL2075", Justification = "cx_managed.csproj roots this assembly (TrimmerRootAssembly), so no method is trimmed.")]
    public static List<Suite> Discover(SuitePhase phase) =>
        Assembly.GetExecutingAssembly().GetTypes()
            .SelectMany(t => t.GetMethods(BindingFlags.Static | BindingFlags.Public | BindingFlags.NonPublic | BindingFlags.DeclaredOnly))
            .Where(m => m.GetCustomAttribute<SelfCheckSuiteAttribute>()?.Phase == phase)
            .Select(m => new Suite(m.DeclaringType!.FullName!.Replace('+', '.') + "." + m.Name, m))
            .OrderBy(s => s.Name, StringComparer.Ordinal)
            .ToList();

    /// <summary>Runs each of <paramref name="suites"/> as its own isolated unit, and in no language: what a suite writes of a number is held
    /// to recorded tables, and infinity has another name on a machine without language data.</summary>
    public static void RunAll(List<Suite> suites, ExtenderLog log)
    {
        if (!SelfCheckGuard.Enabled) return;
        CultureInfo users = CultureInfo.CurrentCulture;
        try
        {
            foreach (Suite s in suites)
            {
                CultureInfo.CurrentCulture = CultureInfo.InvariantCulture;
                SelfCheckGuard.Isolate(s.Name, log, () => s.Method.Invoke(null, [log]));
            }
        }
        finally { CultureInfo.CurrentCulture = users; }
    }
}
