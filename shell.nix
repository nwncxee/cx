# The dev shell: `direnv` opens it, or `nix-shell`, or `nix develop -f shell.nix -c <cmd>`.
(import ./default.nix { }).shell
