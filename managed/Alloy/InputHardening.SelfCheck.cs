using System;
using System.Numerics;
using CX.Alloy.Db;
using CX.Alloy.Mdl;
using CX.Framework;
using CX.Ui;

namespace CX.Alloy;

/// <summary>Off-device self-checks for untrusted-input hardening across logging, identities, SFNT/VarFont
/// validation, MDL face bounds, and PLT RLE pre-validation.</summary>
internal static unsafe class InputHardeningSelfCheck
{
    [SelfCheckSuite(SuitePhase.BeforeServices)]
    internal static bool SelfCheck(ExtenderLog log)
    {
        var check = new Checker(log, "InputHardening.SelfCheck");

        // Log line forging defense (#19)
        string escaped = ExtenderLog.SanitizeLine("ok\nforged\r\t\x1b[31m\u0085end");
        check.Expect(escaped == @"ok\nforged\r\t\x1b[31m\x85end", $"ExtenderLog.SanitizeLine escapes CR/LF/C0/C1 ({escaped})");
        var heard = new System.Collections.Generic.List<string>();
        var tapLog = new ExtenderLog { Tap = heard.Add };
        tapLog.Always("line1\nline2");
        check.Expect(heard.Count == 1 && !heard[0].Contains('\n'), "ExtenderLog.Always sanitizes before emitting");

        // Identity sanitization and privacy tag (#2, #18)
        check.Expect(PlayerIdentity.SanitizePart("1.2.3.4:5121|Hero\r\nabout.updates=0\x1b") == "1.2.3.4:5121|Heroabout.updates=0",
            "PlayerIdentity.SanitizePart strips control characters");
        string tag = PlayerIdentity.LogTag("1.2.3.4:5121|Hero");
        check.Expect(tag.Length == 8 && !tag.Contains("Hero", StringComparison.Ordinal) && tag == PlayerIdentity.LogTag("1.2.3.4:5121|Hero"),
            $"PlayerIdentity.LogTag emits stable 8-hex digest ({tag})");

        // SFNT validation & VarFont exception containment (#3, #6)
        check.Expect(!Sfnt.ValidateForStb(Array.Empty<byte>()), "Sfnt.ValidateForStb rejects empty bytes");
        check.Expect(!Sfnt.ValidateForStb(new byte[32]), "Sfnt.ValidateForStb rejects zeroed header");
        check.Expect(!Sfnt.ValidateUntrustedForStb(Array.Empty<byte>()) && !Sfnt.ValidateUntrustedForStb(BuildStubSfnt("head", "hhea")),
            "Sfnt.ValidateUntrustedForStb rejects empty bytes and a font with tables missing");
        // Variable font stub with fvar/gvar/glyf/loca/hmtx but missing head/hhea/maxp must return null, not throw KeyNotFoundException
        byte[] missingTablesVarFont = BuildStubSfnt("fvar", "gvar", "glyf", "loca", "hmtx");
        check.Expect(VarFont.Instance(missingTablesVarFont, 0, 700) == null,
            "VarFont.Instance returns null cleanly when required tables are missing");

        // MDL face index bounds check (#17)
        var mesh = new MeshDef
        {
            Positions = [new Vector3(0, 0, 0), new Vector3(1, 0, 0), new Vector3(0, 1, 0)],
            Faces =
            [
                new FaceDef { V0 = 0, V1 = 1, V2 = 2 },
                new FaceDef { V0 = 0, V1 = 1, V2 = 99 },
            ],
        };
        check.Expect(MdlBinaryPayload.SanitizeFaces(mesh) && mesh.Faces.Length == 1 && mesh.Faces[0].V2 == 2,
            "MdlBinaryPayload.SanitizeFaces drops out-of-range face indices");

        // A bad draw index can survive even when every face passed SanitizeFaces.
        ReadOnlySpan<byte> corners = [2, 0, 0, 0, 1, 0, 0, 0, 3, 0, 2, 0, 1, 0];
        check.Expect(MdlBinaryPayload.RenderIndices(corners, 0, 3, mesh, primary: true) is [2, 0, 1],
            "Keep a valid draw order even when it differs from face order");
        check.Expect(MdlBinaryPayload.RenderIndices(corners, 0, 6, mesh, primary: true) is [0, 1, 2],
            "Restore the primary index list from validated faces when a corner equals the vertex count");
        check.Expect(MdlBinaryPayload.RenderIndices(corners, 0, 7, mesh, primary: false) is [2, 0, 1],
            "Secondary groups keep only complete valid triangles without expanding to the whole mesh");
        mesh.Faces = Array.Empty<FaceDef>();
        check.Expect(MdlBinaryPayload.RenderIndices(corners, 0, 6, mesh, primary: true) is [2, 0, 1],
            "Without a face table discard only the broken triangle");
        check.Expect(MdlBinaryPayload.RenderIndices(corners, 6, 3, mesh, primary: true).Length == 0,
            "An unusable list with no faces yields no triangles");

        // Corrupted binary skin weights/bone slots and disconnected fallback
        const ushort UnusedSlot = 0xFFFF; // not-an-offset: signed -1 unused bone slot sentinel
        var skinMesh = new MeshDef
        {
            Positions =
            [
                new Vector3(0f, 0f, 0f), // 0: valid single-bone slot 0
                new Vector3(1f, 0f, 0f), // 1: valid non-unit 3-bone (0, 1, 2)
                new Vector3(0.1f, 0f, 0f), // 2: huge weight garbage
                new Vector3(0.1f, 0.1f, 0f), // 3: sub-epsilon garbage
                new Vector3(0.1f, 0.2f, 0f), // 4: negative weight garbage
                new Vector3(0.1f, 0.3f, 0f), // 5: zero weight garbage
                new Vector3(0.1f, 0.4f, 0f), // 6: negative active bone slot (-1)
                new Vector3(0.1f, 0.5f, 0f), // 7: bogus single-bone non-unit weight
            ],
            Indices =
            [
                0, 2, 1, 0, 3, 1, 0, 4, 1, 0, 5, 1, 0, 6, 1, 0, 7, 1,
            ],
        };
        var skin = new SkinDef
        {
            BoneNodes = [0, 1, 2],
            BoneNodesAreMap = true,
            Weights =
            [
                new Vector4(1f, 0f, 0f, 0f),
                new Vector4(0.3844f, 0.1686f, 0.0077f, 0f),
                new Vector4(1.98e29f, 0f, 0f, 0f),
                new Vector4(4e-11f, 0f, 0f, 0f),
                new Vector4(-0.979f, 0f, 0f, 0f),
                Vector4.Zero,
                new Vector4(1f, 0f, 0f, 0f),
                new Vector4(0.43f, 0f, 0f, 0f),
            ],
            BoneIndices =
            [
                0, UnusedSlot, UnusedSlot, UnusedSlot,
                0, 1, 2, UnusedSlot,
                1, UnusedSlot, UnusedSlot, UnusedSlot,
                1, UnusedSlot, UnusedSlot, UnusedSlot,
                0, UnusedSlot, UnusedSlot, UnusedSlot,
                UnusedSlot, UnusedSlot, UnusedSlot, UnusedSlot,
                UnusedSlot, UnusedSlot, UnusedSlot, UnusedSlot,
                1, UnusedSlot, UnusedSlot, UnusedSlot,
            ],
            Bones = new uint[8],
        };
        MdlBinaryNative.SkinSanitizeStats skinStats = MdlBinaryPayload.SanitizeSkin(skinMesh, skin);
        bool allPackedValid = true;
        for (int i = 0; i < skin.Bones.Length; i++)
        {
            uint pw = skin.Bones[i];
            allPackedValid &= (pw & 0xFFu) < 64u && ((pw >> 8) & 0xFFu) < 64u
                           && ((pw >> 16) & 0xFFu) < 64u && ((pw >> 24) & 0xFFu) < 64u;
        }
        bool repairedToSlot0 = true;
        ReadOnlySpan<ushort> boneRows = skin.BoneIndices;
        for (int i = 2; i < 8; i++)
        {
            ReadOnlySpan<ushort> row = boneRows.Slice(i << 2, 4);
            repairedToSlot0 &= skin.Weights[i] == new Vector4(1f, 0f, 0f, 0f)
                            && row[0] == 0 && skin.Bones[i] == 0u;
        }
        float mbSum = skin.Weights[1].X + skin.Weights[1].Y + skin.Weights[1].Z + skin.Weights[1].W;
        check.Expect(skinStats.Repaired == 6 && skinStats.Normalized == 1 && skinStats.Fallback == 0
                     && repairedToSlot0 && allPackedValid
                     && MathF.Abs(mbSum - 1f) < 1e-4f && skin.Weights[1].X > skin.Weights[1].Y && skin.Weights[1].Y > skin.Weights[1].Z,
            $"MdlBinaryPayload.SanitizeSkin repairs garbage, normalizes multi-bone, and packs slots < 64 "
            + $"(repaired={skinStats.Repaired}, normalized={skinStats.Normalized}, fallback={skinStats.Fallback})");

        var isoMesh = new MeshDef { Positions = [Vector3.Zero], Indices = Array.Empty<uint>() };
        var isoSkin = new SkinDef
        {
            BoneNodes = [0, 1],
            BoneNodesAreMap = true,
            Weights = [Vector4.Zero],
            BoneIndices = [UnusedSlot, UnusedSlot, UnusedSlot, UnusedSlot],
            Bones = [0xFFFFFFFFu], // not-an-offset: deliberately invalid packed bone bytes
        };
        MdlBinaryNative.SkinSanitizeStats isoStats = MdlBinaryPayload.SanitizeSkin(isoMesh, isoSkin);
        check.Expect(isoStats.Repaired == 1 && isoStats.Fallback == 1
                     && isoSkin.Weights[0] == new Vector4(1f, 0f, 0f, 0f)
                     && isoSkin.BoneIndices[0] == 0 && isoSkin.Bones[0] == 0u,
            "MdlBinaryPayload.SanitizeSkin falls back to slot 0 weight 1.0 for disconnected corrupt vertices");

        // PLT RLE pre-validation before allocating full mip chain (#23)
        byte[] badPlt = new byte[PltImage.HeaderBytes + 2];
        System.Buffers.Binary.BinaryPrimitives.WriteUInt32LittleEndian(badPlt.AsSpan(0, 4), PltImage.Magic);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(badPlt.AsSpan(PltImage.OffLayers, 4), 1);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(badPlt.AsSpan(PltImage.OffCompressed, 4), 1);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(badPlt.AsSpan(PltImage.OffWidth, 4), 256);
        System.Buffers.Binary.BinaryPrimitives.WriteInt32LittleEndian(badPlt.AsSpan(PltImage.OffHeight, 4), 256);
        badPlt[PltImage.HeaderBytes] = 0x7f; // not-an-offset: 128-byte literal run with only 1 byte available
        byte* pltPtr = PltImage.Decode(badPlt, out _, out _, out _, out string? pltWhy);
        check.Expect(pltPtr == null && pltWhy != null, $"PltImage.Decode refuses truncated RLE cleanly ({pltWhy})");

        log.Info(check.Ok ? "InputHardening.SelfCheck: passed" : "InputHardening.SelfCheck: FAILED");
        return check.Ok;
    }

    private static byte[] BuildStubSfnt(params string[] tags)
    {
        int n = tags.Length;
        byte[] buf = new byte[12 + n * 16 + n * 8];
        System.Buffers.Binary.BinaryPrimitives.WriteUInt32BigEndian(buf.AsSpan(0, 4), 0x00010000u); // not-an-offset: TrueType tag
        System.Buffers.Binary.BinaryPrimitives.WriteUInt16BigEndian(buf.AsSpan(4, 2), (ushort)n);
        int dataAt = 12 + n * 16;
        for (int i = 0; i < n; i++)
        {
            int rec = 12 + i * 16;
            for (int c = 0; c < 4; c++) buf[rec + c] = (byte)tags[i][c];
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32BigEndian(buf.AsSpan(rec + 8, 4), (uint)(dataAt + i * 8));
            System.Buffers.Binary.BinaryPrimitives.WriteUInt32BigEndian(buf.AsSpan(rec + 12, 4), 8u);
        }
        return buf;
    }
}
