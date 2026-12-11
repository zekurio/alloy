# The workspace's pnpm store, fetched once from pnpm-lock.yaml and shared by
# the Node package (package.nix) and the web app build (web-package.nix).
{
  lib,
  fetchPnpmDeps,
  pnpm_11,
  version ? (builtins.fromJSON (builtins.readFile ../package.json)).version,
  source ? import ./source.nix {
    inherit lib;
    root = ../.;
  },
  hash ? "sha256-Zd7+4gT9L9uf3FFPP4bAKd9UEKEw2R7vAPTZWyp+Wms=",
}:

fetchPnpmDeps {
  pname = "alloy";
  inherit version hash;
  src = source;
  pnpm = import ./pnpm.nix { inherit pnpm_11; };
  fetcherVersion = 4;
}
