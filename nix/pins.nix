# The inputs nix/pins.lock pins. `tools/update-pins.sh` runs this as a flake in a scratch
# directory; it is never a flake.nix here, where Nix would copy the repository.
{
  inputs.nixpkgs.url = "github:NixOS/nixpkgs/nixos-26.05";
  outputs = _: { };
}
