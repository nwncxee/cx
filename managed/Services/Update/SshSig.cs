using System;
using CX.Framework;

namespace CX.Services.Update;

/// <summary>A release-signing key: the principal an allowed-signers file names it by, its Ed25519 public half, and its
/// fingerprint as <c>ssh-keygen</c> prints it (<c>SHA256:</c> and unpadded base64 of its wire blob's SHA-256).</summary>
internal readonly record struct ReleaseKey(string Name, byte[] Public, string Fingerprint);

/// <summary>The keys a release notice may be signed with, read from allowed-signers text via Rust <c>cx_host::services::update</c>.</summary>
internal static class ReleaseKeys
{
    /// <summary>The one key kind release keys and signatures are made with.</summary>
    internal const string Ed25519 = "ssh-ed25519";

    /// <summary>Each <c>name ssh-ed25519 base64</c> line of <paramref name="text"/>; any other line is skipped.</summary>
    public static ReleaseKey[] Parse(string text)
    {
        RustParsedSigner[] parsed = RustHost.UpdateParseSigners(text);
        if (parsed.Length == 0) return [];
        var keys = new ReleaseKey[parsed.Length];
        for (int i = 0; i < parsed.Length; i++)
        {
            RustParsedSigner k = parsed[i];
            string fp = "SHA256:" + Convert.ToBase64String(Sha256.HashData(k.WireBlob)).TrimEnd('=');
            keys[i] = new ReleaseKey(k.Name, k.PublicKey, fp);
        }
        return keys;
    }
}

/// <summary>Checks an OpenSSH signature (<c>ssh-keygen -Y sign</c>) over a message against a list of keys.
/// Armor/wire parsing, key-trust matching, and payload framing run in Rust (<c>cx_host::services::update</c> +
/// <c>cx_core::sshsig</c>); SHA-512 and Ed25519 run through <c>RustHost.ServiceClosure</c>'s <c>cxsig</c> bridge.</summary>
internal static class SshSig
{
    /// <summary>The namespace release notices are signed under.</summary>
    public const string Namespace = "cx-update";

    /// <summary>The name of the key in <paramref name="keys"/> that signed <paramref name="message"/> under
    /// <see cref="Namespace"/>, or null with <paramref name="why"/> saying what failed.</summary>
    public static string? Verify(ReadOnlySpan<byte> message, string armored, ReleaseKey[] keys, out string why)
    {
        var tuples = new (string Name, byte[] PublicKey)[keys.Length];
        for (int i = 0; i < keys.Length; i++)
            tuples[i] = (keys[i].Name, keys[i].Public);

        byte err = RustHost.UpdateVerifySig(message, armored, "cx-update"u8, tuples, out string signer, out string diag);
        if (err == 0)
        {
            why = "";
            return signer;
        }
        string bad = err is 4 or 5 ? PlayerIdentity.SanitizePart(diag) : "";
        why = err switch
        {
            1 => "not an SSH signature",
            2 => "not an SSHSIG v1 blob",
            3 => "not an Ed25519 signature",
            4 => $"signed for '{bad}', not '{Namespace}'",
            5 => $"hash '{bad}' is not sha512",
            8 => "signed by a key CX does not know",
            9 => "the signature does not match",
            _ => "malformed signature",
        };
        return null;
    }
}
