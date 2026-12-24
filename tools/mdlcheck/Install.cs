using System;
using System.Buffers.Binary;
using System.Collections.Generic;
using System.IO;
using System.Text;

namespace CX.MdlCheck;

/// <summary>Every model of a folder, whatever holds it: the archives a <c>.key</c> names, <c>.hak</c>, <c>.erf</c>, <c>.mod</c>
/// and <c>.nwm</c> files, and loose files. Reads only, one model in memory at a time.</summary>
internal sealed class Install(string root)
{
    private const ushort MdlResType = 2002;

    /// <summary>One model: the container's file name, its own name, and its bytes when asked for.</summary>
    internal readonly record struct Found(string Container, string Name, long Bytes, Func<byte[]?> Read);

    /// <summary>What could not be opened or is not what its name says, in words.</summary>
    internal readonly List<string> Unread = [];

    internal IEnumerable<Found> Models()
    {
        List<string> keys = [], archives = [], loose = [];
        foreach (string f in Files())
        {
            switch (Path.GetExtension(f).ToLowerInvariant())
            {
                case ".key": keys.Add(f); break;
                case ".hak" or ".erf" or ".mod" or ".nwm": archives.Add(f); break;
                case ".mdl": loose.Add(f); break;
            }
        }
        foreach (string k in keys)
        {
            KeyBif? kb = Try(k, () => new KeyBif(k));
            if (kb == null) continue;
            using (kb)
                foreach ((string name, ushort type) in kb.Resources)
                    if (type == MdlResType)
                        yield return new Found(Path.GetFileName(k), name, 0, () => Try(k, () => kb.Read(name, type)));
        }
        foreach (string a in archives)
        {
            FileStream? fs = Try(a, () => File.OpenRead(a));
            if (fs == null) continue;
            using (fs)
                foreach ((string name, long at, int size) in Try(a, () => Listed(fs)) ?? [])
                    yield return new Found(Path.GetFileName(a), name, size, () => Try(a, () => Bytes(fs, at, size)));
        }
        foreach (string f in loose)
            yield return new Found("loose", Path.GetFileNameWithoutExtension(f), new FileInfo(f).Length, () => Try(f, () => File.ReadAllBytes(f)));
    }

    /// <summary>Every file under the folder; a folder linked in twice, or into itself, is walked once.</summary>
    private IEnumerable<string> Files()
    {
        var seen = new HashSet<string>();
        var left = new Stack<string>([root]);
        while (left.TryPop(out string? dir))
        {
            string real = Try(dir, () => new DirectoryInfo(dir).ResolveLinkTarget(true)?.FullName) ?? Path.GetFullPath(dir);
            if (!seen.Add(real)) continue;
            string[] files = Try(dir, () => Directory.GetFiles(dir)) ?? [], below = Try(dir, () => Directory.GetDirectories(dir)) ?? [];
            Array.Sort(files, StringComparer.Ordinal);
            foreach (string f in files) yield return f;
            foreach (string d in below) left.Push(d);
        }
    }

    private T? Try<T>(string what, Func<T?> read) where T : class
    {
        try { return read(); }
        catch (Exception e) when (e is IOException or UnauthorizedAccessException or InvalidDataException or ArgumentException or IndexOutOfRangeException or OverflowException)
        {
            Unread.Add($"{Path.GetFileName(what)}: {e.GetType().Name}");
            return null;
        }
    }

    private static byte[] Bytes(FileStream fs, long at, int size)
    {
        if (at < 0 || size < 0 || at + size > fs.Length) throw new InvalidDataException("an entry lies outside its archive");
        var data = new byte[size];
        fs.Position = at;
        fs.ReadExactly(data);
        return data;
    }

    /// <summary>The models of an archive. Layout as <c>cx_core::formats::erf_index</c> reads it (which lists names and not places):
    /// a 160-byte header, keys of 24 bytes (44 in an E1.0 file), and eight bytes of offset and size for each resource.</summary>
    private static List<(string Name, long At, int Size)> Listed(FileStream fs)
    {
        byte[] head = Bytes(fs, 0, 160);
        string version = Encoding.ASCII.GetString(head, 4, 4);
        if (version is not ("V1.0" or "E1.0")) throw new InvalidDataException("no archive this reads");
        int each = version == "E1.0" ? 44 : 24;
        int count = Int(head, 16), keysAt = Int(head, 24), placesAt = Int(head, 28);
        byte[] keys = Bytes(fs, keysAt, checked(count * each)), places = Bytes(fs, placesAt, checked(count * 8));
        List<(string, long, int)> all = [];
        for (int i = 0; i < count; i++)
        {
            ReadOnlySpan<byte> k = keys.AsSpan(i * each, each);
            if (BinaryPrimitives.ReadUInt16LittleEndian(k[20..]) != MdlResType) continue;
            int id = BinaryPrimitives.ReadInt32LittleEndian(k[16..]);
            if (id < 0 || id >= count) throw new InvalidDataException("a key names a resource that is not there");
            all.Add((Encoding.Latin1.GetString(k[..16]).TrimEnd('\0').ToLowerInvariant(), BinaryPrimitives.ReadUInt32LittleEndian(places.AsSpan(id * 8)), Int(places, id * 8 + 4)));
        }
        return all;
    }

    private static int Int(byte[] b, int at) => BinaryPrimitives.ReadInt32LittleEndian(b.AsSpan(at));
}
