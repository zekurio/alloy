{
  description = "Open-source and self-hostable alternative to Medal.tv";

  nixConfig = {
    extra-substituters = [ "https://zekurio.cachix.org" ];
    extra-trusted-public-keys = [
      "zekurio.cachix.org-1:mv0mACvSLZtBkXXh5YDPPXmFBJ/eO+VkSzep6LJZrAg="
    ];
  };

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
  };

  outputs =
    {
      self,
      nixpkgs,
      ...
    }:
    let
      system = "x86_64-linux";
      pkgs = import nixpkgs { inherit system; };
      pnpmDeps = pkgs.callPackage ./nix/pnpm-deps.nix { };
      alloy = pkgs.callPackage ./nix/package.nix { inherit pnpmDeps; };
      # The SolidJS web app (web/), which speaks the Go server's /api/v1.
      alloy-web = pkgs.callPackage ./nix/web-package.nix { inherit pnpmDeps; };
      # The Go server (server/), built next to the Node one until it
      # replaces it. `.override { webDist = null; }` serves the API only.
      alloy-server = pkgs.callPackage ./nix/server-package.nix { webDist = alloy-web; };
      # The game classifier service (machine-learning/runtime) the Go server
      # calls when ALLOY_ML_URL is set.
      alloy-ml = pkgs.callPackage ./nix/ml-package.nix { };
      dockerImage = pkgs.dockerTools.buildLayeredImage {
        name = "alloy";
        tag = alloy.version;
        contents = [ alloy ];
        config = {
          Cmd = [ "${pkgs.lib.getExe alloy}" ];
          ExposedPorts."2552/tcp" = { };
          # Uploads live under /data, a volume, so that they outlive the
          # container. Without these the server writes below its working
          # directory, the image's root.
          Env = [
            "ALLOY_STORAGE_FS_CLIPS_PATH=/data/clips"
            "ALLOY_STORAGE_FS_THUMBNAILS_PATH=/data/thumbnails"
            "ALLOY_STORAGE_FS_ASSETS_PATH=/data/assets"
          ];
          Volumes."/data" = { };
        };
      };
      # The Go server's image with the web app, separate from the published
      # one above until it replaces it.
      serverDockerImage = pkgs.dockerTools.buildLayeredImage {
        name = "alloy-server";
        tag = alloy-server.version;
        # Node bundles its CA store; Go reads the system one for outbound
        # HTTPS (SteamGridDB, OIDC, webhooks).
        contents = [
          alloy-server
          pkgs.cacert
        ];
        # os.TempDir() is /tmp, which the image would otherwise lack.
        extraCommands = "mkdir -m 1777 tmp";
        config = {
          Cmd = [ "${pkgs.lib.getExe alloy-server}" ];
          ExposedPorts."2552/tcp" = { };
          Env = [
            "ALLOY_STORAGE_FS_CLIPS_PATH=/data/clips"
            "ALLOY_STORAGE_FS_THUMBNAILS_PATH=/data/thumbnails"
            "ALLOY_STORAGE_FS_ASSETS_PATH=/data/assets"
          ];
          Volumes."/data" = { };
        };
      };
    in
    {
      packages.${system} = {
        default = alloy;
        inherit
          alloy
          alloy-ml
          alloy-server
          alloy-web
          dockerImage
          serverDockerImage
          ;
      };

      checks.${system} = {
        default = alloy;
        inherit alloy-ml alloy-server alloy-web;
        alloy-server-tests = pkgs.callPackage ./nix/server-tests.nix { inherit alloy-server; };
        nixos-module-security = import ./nix/module-security-test.nix {
          inherit
            nixpkgs
            pkgs
            self
            system
            ;
        };
        nixos-module-go = import ./nix/module-go-vm-test.nix {
          inherit
            nixpkgs
            pkgs
            self
            system
            ;
        };
      };

      devShells.${system}.default = pkgs.callPackage ./nix/dev-shell.nix { };

      nixosModules.default = import ./nix/module.nix { inherit self; };

      # The module under another name, for a second instance on one host:
      # options at services.<name>, the unit <name>.service.
      lib.nixosModule = { name }: import ./nix/module.nix { inherit self name; };
    };
}
