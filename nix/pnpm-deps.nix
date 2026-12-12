# The workspace's pnpm store, fetched from pnpm-lock.yaml for the web app
# build (web-package.nix).
{
  lib,
  fetchPnpmDeps,
  pnpm_11,
  version ? (builtins.fromJSON (builtins.readFile ../package.json)).version,
  source ? import ./source.nix {
    inherit lib;
    root = ../.;
  },
  hash ? "sha256-KXAcJ0pgGwbOAMHgJgiIvDZ0fiLiVDP5abGqubwRvtk=",
}:

fetchPnpmDeps {
  pname = "alloy";
  inherit version hash;
  src = source;
  pnpm = import ./pnpm.nix { inherit pnpm_11; };
  fetcherVersion = 4;
}
