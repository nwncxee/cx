using System.Runtime.CompilerServices;
using System.Runtime.InteropServices;
using System.Text;
using CX.Framework;

namespace CX.Services.Update;

/// <summary>A release-signing key: the principal an allowed-signers file names it by, its Ed25519 public half, and its
/// fingerprint as <c>ssh-keygen</c> prints it (<c>SHA256:</c> and unpadded base64 of its wire blob's SHA-256).</summary>
internal readonly record struct ReleaseKey(string Name, byte[] Public, string Fingerprint);

/// <summary>The keys a release notice may be signed with, read from allowed-signers text via <c>cxrs</c>.</summary>
internal static unsafe class ReleaseKeys
{
    /// <summary>The one key kind release keys and signatures are made with.</summary>
    internal const string Ed25519 = "ssh-ed25519";

    [DllImport("cxrs")]
    private static extern int cxrs_ssh_parse_key_b64(
        byte* b64, nuint b64Len, byte* blobOut, nuint blobCap, nuint* blobLen, byte* pkOut);

    /// <summary>Each <c>name ssh-ed25519 base64</c> line of <paramref name="text"/>; any other line is skipped.</summary>
    public static ReleaseKey[] Parse(string text)
    {
        var keys = new List<ReleaseKey>();
        Span<byte> blob = stackalloc byte[256];
        foreach (string raw in text.Split('\n'))
        {
            string[] f = raw.Trim().Split(' ', StringSplitOptions.RemoveEmptyEntries);
            if (f.Length < 3 || f[0].StartsWith('#') || f[1] != Ed25519) continue;
            byte[] b64 = Encoding.ASCII.GetBytes(f[2]);
            var pk = new byte[32];
            nuint blobLen = 0;
            int ok;
            fixed (byte* bp = b64, bo = blob, kp = pk)
                ok = cxrs_ssh_parse_key_b64(bp, (nuint)b64.Length, bo, (nuint)blob.Length, &blobLen, kp);
            if (ok != 0)
                keys.Add(new ReleaseKey(f[0], pk, "SHA256:" + Convert.ToBase64String(Sha256.HashData(blob[..(int)blobLen])).TrimEnd('=')));
        }
        return [.. keys];
    }
}

/// <summary>Checks an OpenSSH signature (<c>ssh-keygen -Y sign</c>) over a message against a list of keys.
/// Armor/wire parsing and payload framing run in <c>cxrs</c>; SHA-512 and Ed25519 run in <c>cxsig</c>.</summary>
internal static unsafe class SshSig
{
    /// <summary>The namespace release notices are signed under.</summary>
    public const string Namespace = "cx-update";

    [InlineArray(32)]
    private struct PubKey32 { private byte _e0; }
    [InlineArray(64)]
    private struct EdSig64 { private byte _e0; }

    [StructLayout(LayoutKind.Sequential)]
    private struct NativeSshSig
    {
        public PubKey32 Pubkey;
        public EdSig64 Sig;
        public nuint ReservedLen, DiagLen;
        public byte Err;
    }

    [DllImport("cxsig")]
    private static extern void crypto_sha512(byte* hash, byte* message, nuint size);
    [DllImport("cxsig")]
    private static extern int crypto_ed25519_check(byte* signature, byte* publicKey, byte* message, nuint size);
    [DllImport("cxrs")]
    private static extern int cxrs_sshsig_parse(
        byte* armored, nuint armoredLen, byte* ns, nuint nsLen,
        byte* reservedOut, nuint reservedCap, byte* diagOut, nuint diagCap, NativeSshSig* result);
    [DllImport("cxrs")]
    private static extern nuint cxrs_sshsig_frame(
        byte* ns, nuint nsLen, byte* reserved, nuint reservedLen, byte* digest, byte* outBuf, nuint outCap);

    /// <summary>The name of the key in <paramref name="keys"/> that signed <paramref name="message"/> under
    /// <see cref="Namespace"/>, or null with <paramref name="why"/> saying what failed.</summary>
    public static string? Verify(ReadOnlySpan<byte> message, string armored, ReleaseKey[] keys, out string why)
        => Verify(message, armored, keys, Namespace, out why);

    /// <summary>As <see cref="Verify(ReadOnlySpan{byte}, string, ReleaseKey[], out string)"/>, signed under <paramref name="space"/>.</summary>
    public static string? Verify(ReadOnlySpan<byte> message, string armored, ReleaseKey[] keys, string space, out string why)
    {
        byte[] armBytes = Encoding.UTF8.GetBytes(armored);
        byte[] nsBytes = Encoding.UTF8.GetBytes(space);
        Span<byte> reserved = stackalloc byte[256];
        Span<byte> diag = stackalloc byte[128];
        NativeSshSig parsed = default;
        int ok;
        fixed (byte* ap = armBytes, np = nsBytes, rp = reserved, dp = diag)
            ok = cxrs_sshsig_parse(ap, (nuint)armBytes.Length, np, (nuint)nsBytes.Length,
                                   rp, (nuint)reserved.Length, dp, (nuint)diag.Length, &parsed);
        if (ok == 0)
        {
            string bad = "";
            if (parsed.Err is 4 or 5)
            {
                int diagLen = (int)Math.Min(parsed.DiagLen, (nuint)diag.Length);
                bad = PlayerIdentity.SanitizePart(Encoding.UTF8.GetString(diag[..diagLen]));
            }
            why = parsed.Err switch
            {
                1 => "not an SSH signature",
                2 => "not an SSHSIG v1 blob",
                3 => "not an Ed25519 signature",
                4 => $"signed for '{bad}', not '{space}'",
                5 => $"hash '{bad}' is not sha512",
                _ => "malformed signature",
            };
            return null;
        }
        ReadOnlySpan<byte> pk = parsed.Pubkey;
        ReadOnlySpan<byte> sig = parsed.Sig;
        ReleaseKey? key = null;
        foreach (ReleaseKey k in keys) if (k.Public.AsSpan().SequenceEqual(pk)) { key = k; break; }
        if (key == null) { why = "signed by a key CX does not know"; return null; }

        Span<byte> digest = stackalloc byte[64];
        fixed (byte* d = digest, m = message) crypto_sha512(d, m, (nuint)message.Length);
        Span<byte> signed = stackalloc byte[512];
        nuint signedLen;
        fixed (byte* np = nsBytes, rp = reserved, dp = digest, sp = signed)
            signedLen = cxrs_sshsig_frame(np, (nuint)nsBytes.Length, rp, parsed.ReservedLen, dp, sp, (nuint)signed.Length);
        if (signedLen == 0) { why = "malformed signature"; return null; }
        fixed (byte* s = sig, k = pk, mp = signed)
            if (crypto_ed25519_check(s, k, mp, signedLen) != 0)
            { why = "the signature does not match"; return null; }
        why = "";
        return key.Value.Name;
    }

    /// <summary>The SHA-512 of <paramref name="message"/>: what a plugin index vouches a file by.</summary>
    public static byte[] Sha512(ReadOnlySpan<byte> message)
    {
        byte[] digest = new byte[64];
        fixed (byte* d = digest, m = message) crypto_sha512(d, m, (nuint)message.Length);
        return digest;
    }
}
