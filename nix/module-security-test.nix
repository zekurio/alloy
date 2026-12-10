{
  nixpkgs,
  pkgs,
  self,
  system,
}:

let
  assertionMessage = "The effective services.alloy-server PUBLIC_SERVER_URL must use https:// in production.";
  alloyModule = import ./module.nix { inherit self; };
  testPackage = pkgs.writeShellScriptBin "alloy-test" ''
    test "$NODE_ENV" = production
    test "$ALLOY_ENV" = production
    test "$PUBLIC_SERVER_URL" = https://alloy.example
  '';
  evaluate =
    publicServerUrl: environment:
    nixpkgs.lib.nixosSystem {
      inherit system;
      modules = [
        alloyModule
        {
          system.stateVersion = "26.05";
          services.alloy-server = {
            enable = true;
            package = testPackage;
            database.enable = false;
            environmentFile = "/run/secrets/alloy.env";
            inherit publicServerUrl environment;
          };
        }
      ];
    };
  # Without a package override, so the default package follows
  # implementation. Only the package's attributes are read, never built.
  evaluateDefaultPackage =
    implementation:
    (nixpkgs.lib.nixosSystem {
      inherit system;
      modules = [
        alloyModule
        {
          system.stateVersion = "26.05";
          services.alloy-server = {
            enable = true;
            inherit implementation;
            ffmpegPackage = pkgs.ffmpeg;
            database.enable = false;
            environmentFile = "/run/secrets/alloy.env";
            publicServerUrl = "https://alloy.example";
          };
        }
      ];
    }).config.services.alloy-server.package;
  findAssertion =
    message: evaluated:
    pkgs.lib.findFirst (item: item.message == message) (throw "Alloy assertion not found: ${message}")
      evaluated.config.assertions;
  publicUrlAssertion =
    evaluated:
    pkgs.lib.findFirst (
      item: item.message == assertionMessage
    ) (throw "Alloy HTTPS assertion not found") evaluated.config.assertions;
  productionModeAssertion =
    evaluated:
    pkgs.lib.findFirst (
      item: item.message == "services.alloy-server.environment.NODE_ENV must be production."
    ) (throw "Alloy production mode assertion not found") evaluated.config.assertions;
  requiredPublicUrlAssertion =
    evaluated:
    pkgs.lib.findFirst (
      item:
      item.message
      == "Set services.alloy-server.publicServerUrl or services.alloy-server.environment.PUBLIC_SERVER_URL for production deployments."
    ) (throw "Alloy required public URL assertion not found") evaluated.config.assertions;
  # The Go sandbox applies to the Go implementation only, and keeps the
  # options GPU drivers cannot run under off when acceleration devices are
  # configured.
  serviceConfigOf =
    settings:
    (nixpkgs.lib.nixosSystem {
      inherit system;
      modules = [
        alloyModule
        {
          system.stateVersion = "26.05";
          services.alloy-server = {
            enable = true;
            package = testPackage;
            database.enable = false;
            environmentFile = "/run/secrets/alloy.env";
            publicServerUrl = "https://alloy.example";
          }
          // settings;
        }
      ];
    }).config.systemd.services.alloy-server.serviceConfig;
  goService = serviceConfigOf { implementation = "go"; };
  goAcceleratedService = serviceConfigOf {
    implementation = "go";
    accelerationDevices = [ "/dev/dri/renderD128" ];
  };
  nodeService = serviceConfigOf {
    tasksMax = 256;
    memoryHigh = "1G";
    memoryMax = "2G";
  };
  goSandboxApplied =
    goService.SystemCallFilter == [
      "@system-service"
      "~@privileged"
    ]
    && goService.CapabilityBoundingSet == ""
    && goService.MemoryDenyWriteExecute
    && goService.ProcSubset == "pid"
    && goService.ProtectProc == "invisible";
  acceleratedKeepsDriverAccess =
    goAcceleratedService ? SystemCallFilter
    && !(goAcceleratedService ? MemoryDenyWriteExecute)
    && !(goAcceleratedService ? ProcSubset)
    && !goAcceleratedService.PrivateDevices
    && goAcceleratedService.DeviceAllow == [ "/dev/dri/renderD128 rw" ];
  nodeSandboxUnchanged =
    !(nodeService ? SystemCallFilter)
    && !(nodeService ? MemoryDenyWriteExecute)
    && !(goService ? TasksMax)
    && nodeService.TasksMax == 256
    && nodeService.MemoryHigh == "1G"
    && nodeService.MemoryMax == "2G";
  goPackage = evaluateDefaultPackage "go";
  nodePackage = evaluateDefaultPackage "node";
  implementationSelectsPackage =
    goPackage.pname == "alloy-server"
    && nodePackage.pname == "alloy"
    && goPackage.ffmpegPackage == pkgs.ffmpeg;
  alloyEnvDevelopmentRejected =
    !(findAssertion "services.alloy-server.environment.ALLOY_ENV must be production." (
      evaluate "https://alloy.example" {
        ALLOY_ENV = "development";
      }
    )).assertion;
  httpsConfiguration = evaluate "https://alloy.example" { };
  httpsAccepted = (publicUrlAssertion httpsConfiguration).assertion;
  httpRejected = !(publicUrlAssertion (evaluate "http://alloy.example" { })).assertion;
  overrideRejected =
    !(
      publicUrlAssertion (
        evaluate "https://alloy.example" {
          PUBLIC_SERVER_URL = "http://override.example";
        }
      )
    ).assertion;
  developmentModeRejected =
    !(
      productionModeAssertion (
        evaluate "https://alloy.example" {
          NODE_ENV = "development";
        }
      )
    ).assertion;
  environmentUrlConfiguration = evaluate null {
    PUBLIC_SERVER_URL = "https://alloy.example";
    ALLOY_UPLOAD_TTL_SEC = "123";
  };
  overriddenUrlConfiguration = evaluate "https://old.example" {
    PUBLIC_SERVER_URL = "https://alloy.example";
  };
  environmentUrlAccepted =
    (requiredPublicUrlAssertion environmentUrlConfiguration).assertion
    && (publicUrlAssertion environmentUrlConfiguration).assertion;
  environmentOverridesApplied =
    environmentUrlConfiguration.config.systemd.services.alloy-server.environment.ALLOY_UPLOAD_TTL_SEC
    == "123";
  trustedOriginFollowsOverride =
    overriddenUrlConfiguration.config.systemd.services.alloy-server.environment.TRUSTED_ORIGINS
    == "https://alloy.example";
in
assert httpsAccepted;
assert httpRejected;
assert overrideRejected;
assert developmentModeRejected;
assert environmentUrlAccepted;
assert environmentOverridesApplied;
assert trustedOriginFollowsOverride;
assert implementationSelectsPackage;
assert alloyEnvDevelopmentRejected;
assert goSandboxApplied;
assert acceleratedKeepsDriverAccess;
assert nodeSandboxUnchanged;
pkgs.runCommand "alloy-nixos-module-security-test" { } ''
  NODE_ENV=development ALLOY_ENV=development \
    PUBLIC_SERVER_URL=http://override.example \
    ${httpsConfiguration.config.systemd.services.alloy-server.serviceConfig.ExecStart}
  NODE_ENV=development ALLOY_ENV=development \
    PUBLIC_SERVER_URL=http://override.example \
    ${environmentUrlConfiguration.config.systemd.services.alloy-server.serviceConfig.ExecStart}
  touch "$out"
''
