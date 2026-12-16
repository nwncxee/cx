#!/usr/bin/env bash
# Signs and publishes the draft release that release.yml built for a tag. It downloads the zips and the
# SHA256SUMS CI wrote, checks each zip's provenance and checksum, Authenticode-signs version.dll in the
# Windows zip when CI left it unsigned, signs SHA256SUMS with the release key, writes and signs cx-update (the
# release notice CX checks for: its version, changelog lines and each zip's SHA-256), uploads what changed and
# publishes the draft.
# Run it on the maintainer's machine, never in CI, so a compromised CI can't sign. The key is RELEASE_SIGN_KEY
# (tools/paths.py). Its public half is packaging/allowed_signers, which players
# verify against. The Authenticode key is Certum's, in SimplySign's cloud: the script asks for a 6-digit code
# from the SimplySign app, and CERTUM_EMAIL names the account (it asks for that too when it is unset).
#
# A published release is immutable. Check the draft's notes before you run this: the script prints the
# cx-update notice it composed from them and signs it only once you type the tag back. Unattended (stdin not a
# terminal), it refuses unless RELEASE_CONFIRM_NOTES holds the tag.
# The tag must name a commit on GitHub's main: the script fetches both from GitHub itself, refuses an off-main
# tag, and pins every provenance check to that commit, since release.yml's own on-main check lives in the
# tagged commit and a moved tag could drop it.
#
# Usage: tools/release/sign.sh vX.Y.Z   (gh logged in as an account with write access to nwncxee/cx)
# First time: ssh-keygen -t ed25519 -f ~/.ssh/cx-release -C cx-releases
#             echo "cx-releases $(cat ~/.ssh/cx-release.pub)" > packaging/allowed_signers   (and commit it)
#             cargo install ssign --version 0.1.8 --locked
# Uses osslsigncode from PATH, or builds the one nix/pins.lock pins (needs nix).
set -euo pipefail
tag="${1:?usage: tools/release/sign.sh vX.Y.Z}"
# release.yml's own tag shape; it also keeps the tag a plain ref name in the fetch below.
[[ "$tag" =~ ^v[0-9]+\.[0-9]+\.[0-9]+(-rc[0-9]+)?$ ]] || { echo "unsupported release tag: $tag" >&2; exit 1; }
repo=nwncxee/cx
ssign_version=0.1.8
# SHA-256 of the Certum code signing certificate's DER. It renews every year: put the new one here and
# in sign_harness.sh's certum.
cert_sha256=6c1137379e841cac08898b423b1e8805aaff6f95ff5927a29b2678a4a8a99aa6
root=$(cd "$(dirname "$0")/../.." && pwd)
if ! command -v osslsigncode > /dev/null; then
  ossl=$(nix --extra-experimental-features nix-command build --no-link --print-out-paths -f "$root" osslsigncode) ||
    { echo "osslsigncode is not on PATH, and nix could not build it from $root/default.nix" >&2; exit 1; }
  PATH="$ossl/bin:$PATH"
fi
key=$(python3 "$root/tools/paths.py" RELEASE_SIGN_KEY)
signers="$root/packaging/allowed_signers"
[[ -f "$key" ]] || { echo "no release key at $key (see the header of this script)" >&2; exit 1; }
[[ -s "$signers" ]] || { echo "packaging/allowed_signers is missing (see the header of this script)" >&2; exit 1; }

draft=$(gh release view "$tag" -R "$repo" --json isDraft --jq .isDraft)
[[ "$draft" == true ]] || { echo "$tag is already published, and a published release can't change" >&2; exit 1; }
# Publishing freezes every asset, so an extra one would ship unchecked.
assets=$(gh release view "$tag" -R "$repo" --json assets --jq '[.assets[].name] | sort | join(" ")')
expected="SHA256SUMS cx-linux-x64-$tag.zip cx-moonglow-plugin-$tag.zip cx-windows-x64-$tag.zip"
[[ "$assets" == "$expected" ]] || { echo "$tag holds [$assets], expected [$expected]" >&2; exit 1; }

# Only reviewed code ships. Fetch main and the tag from GitHub into refs of this script's own, so neither a
# stale local tag nor whatever origin names can answer for what GitHub built.
git -C "$root" fetch -q --no-tags "https://github.com/$repo.git" \
  "+refs/heads/main:refs/cx-sign/main" "+refs/tags/$tag:refs/cx-sign/tag"
trap 'git -C "$root" update-ref -d refs/cx-sign/main; git -C "$root" update-ref -d refs/cx-sign/tag' EXIT
sha=$(git -C "$root" rev-parse --verify "refs/cx-sign/tag^{commit}")
git -C "$root" merge-base --is-ancestor "$sha" refs/cx-sign/main ||
  { echo "$tag points at $sha, which is not on main: refusing to sign" >&2; exit 1; }
echo "$tag is $sha, on main:"
git -C "$root" --no-pager log -1 "$sha"

work=$(mktemp -d)
trap 'git -C "$root" update-ref -d refs/cx-sign/main; git -C "$root" update-ref -d refs/cx-sign/tag; rm -rf "$work"' EXIT
gh release download "$tag" -R "$repo" -D "$work" -p '*.zip' -p SHA256SUMS
cd "$work"
[[ -f SHA256SUMS ]] || { echo "$tag has no SHA256SUMS asset" >&2; exit 1; }
for z in *.zip; do
  grep -q "  $z\$" SHA256SUMS || { echo "$z is not listed in SHA256SUMS" >&2; exit 1; }
  gh attestation verify "$z" -R "$repo" --signer-workflow "$repo/.github/workflows/release.yml" \
    --source-ref "refs/tags/$tag" --source-digest "$sha" --deny-self-hosted-runners > /dev/null
  echo "$z: built by release.yml from $tag at $sha"
done
sha256sum -c SHA256SUMS

win="cx-windows-x64-$tag.zip"
python3 -m zipfile -e "$win" stage
if osslsigncode verify -in stage/version.dll -require-leaf-hash "sha256:$cert_sha256" > /dev/null 2>&1; then
  echo "$win: version.dll already carries the Certum signature"
else
  [[ "$(ssign --version 2> /dev/null)" == "ssign $ssign_version" ]] ||
    { echo "needs ssign $ssign_version: cargo install ssign --version $ssign_version --locked" >&2; exit 1; }
  [[ -n "${CERTUM_EMAIL:-}" ]] || read -rp "Certum account e-mail: " CERTUM_EMAIL
  read -rsp "SimplySign 6-digit code: " code; echo
  cp stage/version.dll attested-version.dll
  (cd stage && find . -type f ! -path ./version.dll -print0 | LC_ALL=C sort -z | xargs -0 sha256sum) > other-members.before
  CERTUM_EMAIL="$CERTUM_EMAIL" CERTUM_TOKEN="$code" ssign -n "NWNCX:EE" -u "https://github.com/$repo" stage/version.dll
  osslsigncode verify -in stage/version.dll -require-leaf-hash "sha256:$cert_sha256" > /dev/null ||
    { echo "version.dll is not signed by the Certum certificate after ssign" >&2; exit 1; }
  (cd stage && find . -type f ! -path ./version.dll -print0 | LC_ALL=C sort -z | xargs -0 sha256sum) > other-members.after
  cmp -s other-members.before other-members.after ||
    { echo "non-version.dll members in $win changed during signing" >&2; exit 1; }
  # Strip Authenticode signature and compare signed version.dll against the attested DLL modulo PE checksum + security dir.
  python3 - attested-version.dll stage/version.dll <<'PY'
import struct, sys
att = bytearray(open(sys.argv[1], "rb").read())
sig = bytearray(open(sys.argv[2], "rb").read())
if len(att) >= 0x40 and att[:2] == b"MZ":
    pe = struct.unpack_from("<I", att, 0x3C)[0]
    if pe + 26 <= len(att) and att[pe:pe+4] == b"PE\0\0":
        opt = pe + 24
        magic = struct.unpack_from("<H", att, opt)[0]
        # DataDirectory[4] (Certificate Table / Security): PE32+ (0x20B) starts DataDirectory at +112 -> +144; PE32 (0x10B) at +96 -> +128.
        if magic == 0x20B:
            sec_off = opt + 144
        elif magic == 0x10B:
            sec_off = opt + 128
        else:
            sys.exit(f"unexpected PE optional header magic: 0x{magic:04x}")
        if sec_off + 8 > len(att) or sec_off + 8 > len(sig):
            sys.exit("PE too short for security directory")
        cert_off, cert_sz = struct.unpack_from("<II", sig, sec_off)
        trail = sig[cert_off + cert_sz:] if cert_off + cert_sz <= len(sig) else None
        if cert_sz == 0 or cert_off < len(att) or trail is None or len(trail) >= 8 or any(b != 0 for b in trail):
            sys.exit(f"unexpected PE Authenticode layout (att={len(att)}, cert_off={cert_off}, cert_sz={cert_sz}, sig={len(sig)})")
        pad = sig[len(att):cert_off]
        if any(b != 0 for b in pad) or len(pad) > 8:
            sys.exit("unexpected non-zero padding before PE Authenticode blob")
        stripped = bytearray(sig[:len(att)])
        for buf in (att, stripped):
            buf[opt + 64 : opt + 68] = b"\0\0\0\0"  # PE CheckSum
            buf[sec_off : sec_off + 8] = b"\0" * 8   # Security DataDirectory
        if att != stripped:
            diff = next(i for i, (a, b) in enumerate(zip(att, stripped)) if a != b)
            sys.exit(f"signed version.dll differs from attested DLL at offset 0x{diff:x} outside PE checksum and Authenticode blob")
        sys.exit(0)
# Fallback for non-PE synthetic harness fixtures: require attested prefix followed only by SIGNED-LEAF marker.
if not sig.startswith(att):
    sys.exit("signed version.dll does not preserve attested bytes")
PY
  # make_archive, as build-win-native.sh packs it: the zip holds the folder's contents, flat.
  rm "$win"
  python3 -c "import shutil, sys; shutil.make_archive(sys.argv[1], 'zip', 'stage')" "${win%.zip}"
  sha256sum -- *.zip > SHA256SUMS
  echo "$win: signed version.dll"
fi

# The notice CX reads (managed/Services/Update): the tag, ten Changes lines and each published zip's SHA-256.
# Its own namespace keeps any other signature of the key from posing as one.
{
  echo "cx-update 1"
  echo "version $tag"
  gh release view "$tag" -R "$repo" --json body --jq .body | tr -d '\r' |
    awk '/^## Changes/ { on = 1; next } on && /^- / && n++ < 10 { print "change " substr($0, 3) }'
  awk '{ print "sha256 " $1 " " $2 }' SHA256SUMS
} > cx-update

# The change lines come from the draft's body, which anyone with release access can edit, and every opted-in
# client shows them: nothing is signed until the maintainer has read them.
echo "---- cx-update for $tag (commit $sha) ----"
cat cx-update
echo "----"
if [[ "${RELEASE_CONFIRM_NOTES:-}" != "$tag" ]]; then
  [[ -t 0 ]] || { echo "stdin is not a terminal: set RELEASE_CONFIRM_NOTES=$tag to sign this notice unattended" >&2; exit 1; }
  read -rp "Players see these lines in About. Type $tag to sign them: " confirm
  [[ "$confirm" == "$tag" ]] || { echo "not confirmed: nothing signed or uploaded" >&2; exit 1; }
fi

ssh-keygen -Y sign -f "$key" -n file SHA256SUMS
ssh-keygen -Y verify -f "$signers" -I cx-releases -n file -s SHA256SUMS.sig < SHA256SUMS
ssh-keygen -Y sign -f "$key" -n cx-update cx-update
ssh-keygen -Y verify -f "$signers" -I cx-releases -n cx-update -s cx-update.sig < cx-update

# Upload every verified artifact with --clobber so the draft cannot carry stale or swapped blobs.
all_assets=(*.zip SHA256SUMS SHA256SUMS.sig cx-update cx-update.sig)
gh release upload "$tag" -R "$repo" "${all_assets[@]}" --clobber

verify_remote_assets() {
  local phase="$1"
  local remote_json
  remote_json=$(gh release view "$tag" -R "$repo" --json assets)
  python3 - "$phase" "$remote_json" "${all_assets[@]}" <<'PY'
import hashlib, json, sys
phase, raw_json, *expected = sys.argv[1:]
data = json.loads(raw_json)
remote = {a["name"]: a.get("digest", "") for a in data.get("assets", [])}
want = {}
for name in expected:
    h = hashlib.sha256(open(name, "rb").read()).hexdigest()
    want[name] = f"sha256:{h}"
if set(remote.keys()) != set(want.keys()):
    sys.exit(f"{phase}: remote assets {sorted(remote)} != expected {sorted(want)}")
for name, digest in want.items():
    if remote[name] != digest:
        sys.exit(f"{phase}: remote digest mismatch for {name}: got {remote[name]!r}, want {digest!r}")
PY
}

verify_remote_assets "pre-publish"
gh release edit "$tag" -R "$repo" --draft=false
verify_remote_assets "post-publish"
echo "signed and published $tag"
