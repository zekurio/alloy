# Evaluates `programs.alloy-desktop`, which nothing else does: enabling it
# installs the flake's `alloy-desktop`, as the system's nixpkgs builds it, and
# game capture adds obs-vkcapture's variable. The package is evaluated, not
# built; the `nix desktop` workflow builds it.
{
  nixpkgs,
  pkgs,
  self,
  system,
}:

let
  evaluated = nixpkgs.lib.nixosSystem {
    inherit system;
    modules = [
      self.nixosModules.desktop
      {
        system.stateVersion = "26.05";
        programs.alloy-desktop.enable = true;
      }
    ];
  };
  inherit (evaluated.config) environment programs;
in
assert programs.alloy-desktop.package.drvPath == self.packages.${system}.alloy-desktop.drvPath;
assert builtins.elem programs.alloy-desktop.package environment.systemPackages;
assert environment.sessionVariables.OBS_VKCAPTURE == "1";
pkgs.runCommand "alloy-nixos-module-desktop-test" { } ''
  touch "$out"
''
