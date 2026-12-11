# The NixOS module's two checks.
#
# `eval` evaluates configurations without building anything: production mode
# and the HTTPS origin cannot be lowered, the sandbox and limits reach the
# unit, the removed `implementation` option is refused, and `machineLearning`
# adds what it should to the server and as a unit.
#
# `vm` boots services.alloy-server in a VM and uploads and transcodes a clip
# through the API, so the sandbox in module.nix is exercised by the server,
# Postgres over its socket, and the ffmpeg children that inherit it. It also
# gates the unit's systemd-analyze exposure score. A second instance from
# the flake's named module (lib.nixosModule) runs on the same host with its
# own user, group, port, state, storage and database, to check that two
# instances merge and stay apart. That instance also runs the game
# classifier unit, without a model bundle: the unit must start, and the
# server must report game identification as configured.
{
  nixpkgs,
  pkgs,
  self,
  system,
}:

let
  inherit (pkgs) lib;
  alloyModule = self.nixosModules.default;
  alloyNextModule = self.lib.nixosModule { name = "alloy-next"; };

  # A host with one instance of the module at services.<name>. Evaluated
  # only; the package's attributes are read, never built.
  evaluate =
    module: name: settings:
    (nixpkgs.lib.nixosSystem {
      inherit system;
      modules = [
        module
        {
          system.stateVersion = "26.05";
          services.${name} = {
            enable = true;
            database.enable = false;
            environmentFile = "/run/secrets/alloy.env";
            publicServerUrl = "https://alloy.example";
          }
          // settings;
        }
      ];
    }).config;
  # Stands in for the server and checks what the start wrapper hands it.
  stubPackage = pkgs.writeShellScriptBin "alloy-test" ''
    test "$ALLOY_ENV" = production
    test "$PUBLIC_SERVER_URL" = https://alloy.example
  '';
  server = settings: evaluate alloyModule "alloy-server" ({ package = stubPackage; } // settings);
  next = settings: evaluate alloyNextModule "alloy-next" ({ package = stubPackage; } // settings);
  holds =
    message: config:
    (lib.findFirst (
      item: item.message == message
    ) (throw "Alloy assertion not found: ${message}") config.assertions).assertion;
  refusesImplementation =
    config: name:
    lib.any (
      item: !item.assertion && lib.hasInfix "services.${name}.implementation" item.message
    ) config.assertions;

  requiresPublicUrl = "Set services.alloy-server.publicServerUrl or services.alloy-server.environment.PUBLIC_SERVER_URL for production deployments.";
  requiresHttps = "The effective services.alloy-server PUBLIC_SERVER_URL must use https:// in production.";
  environmentUrl = server {
    publicServerUrl = null;
    environment = {
      PUBLIC_SERVER_URL = "https://alloy.example";
      ALLOY_UPLOAD_TTL_SEC = "123";
    };
  };

  defaultPackage =
    (evaluate alloyModule "alloy-server" { ffmpegPackage = pkgs.ffmpeg; })
    .services.alloy-server.package;
  unit = (server { }).systemd.services.alloy-server.serviceConfig;
  limited =
    (server {
      tasksMax = 256;
      memoryHigh = "1G";
      memoryMax = "2G";
    }).systemd.services.alloy-server.serviceConfig;
  accelerated =
    (server { accelerationDevices = [ "/dev/dri/renderD128" ]; })
    .systemd.services.alloy-server.serviceConfig;

  # Game identification is off unless asked for. A URL alone points the
  # server at a classifier that runs elsewhere; enable adds the local unit,
  # which the server wants but does not require.
  mlOff = (server { }).systemd.services;
  mlRemote = (server { machineLearning.url = "http://ml.example:3003"; }).systemd.services;
  mlLocalConfig = server { machineLearning.enable = true; };
  mlLocal = mlLocalConfig.systemd.services;
  mlLocalUnit = mlLocal.alloy-server-ml;
  # The named module, with the classifier on every interface.
  mlNamed =
    (next {
      machineLearning = {
        enable = true;
        host = "0.0.0.0";
        port = 3004;
        model = "other-model";
      };
    }).systemd.services;
  mlNamedUnit = mlNamed.alloy-next-ml;

  checks = {
    httpsAccepted = holds requiresHttps (server { });
    httpRejected =
      !holds requiresHttps (server {
        publicServerUrl = "http://alloy.example";
      });
    overrideRejected =
      !holds requiresHttps (server {
        environment.PUBLIC_SERVER_URL = "http://override.example";
      });
    environmentUrlAccepted =
      holds requiresPublicUrl environmentUrl && holds requiresHttps environmentUrl;
    environmentOverridesApplied =
      environmentUrl.systemd.services.alloy-server.environment.ALLOY_UPLOAD_TTL_SEC == "123";
    trustedOriginFollowsOverride =
      (server {
        publicServerUrl = "https://old.example";
        environment.PUBLIC_SERVER_URL = "https://alloy.example";
      }).systemd.services.alloy-server.environment.TRUSTED_ORIGINS == "https://alloy.example";
    developmentModeRejected =
      !holds "services.alloy-server.environment.ALLOY_ENV must be production." (server {
        environment.ALLOY_ENV = "development";
      })
      && !holds "services.alloy-server.environment.NODE_ENV must be production." (server {
        environment.NODE_ENV = "development";
      });

    # A configuration from before the Go server replaced the Node one.
    implementationRefused =
      refusesImplementation (server { implementation = "node"; }) "alloy-server"
      && refusesImplementation (next { implementation = "go"; }) "alloy-next"
      && !refusesImplementation (server { }) "alloy-server";
    migrationsDirWarned =
      (server { }).warnings == [ ]
      &&
        lib.any (lib.hasInfix "ALLOY_MIGRATIONS_DIR")
          (server {
            environment.ALLOY_MIGRATIONS_DIR = "/var/lib/alloy/migrations";
          }).warnings;

    defaultPackageIsTheServer =
      defaultPackage.pname == "alloy-server" && defaultPackage.ffmpegPackage == pkgs.ffmpeg;
    sandboxApplied =
      unit.SystemCallFilter == [
        "@system-service"
        "~@privileged"
      ]
      && unit.CapabilityBoundingSet == ""
      && unit.MemoryDenyWriteExecute
      && unit.ProcSubset == "pid"
      && unit.ProtectProc == "invisible"
      && unit.PrivateDevices;
    # The options GPU drivers cannot run under stay off with acceleration
    # devices.
    acceleratedKeepsDriverAccess =
      accelerated ? SystemCallFilter
      && !(accelerated ? MemoryDenyWriteExecute)
      && !(accelerated ? ProcSubset)
      && !accelerated.PrivateDevices
      && accelerated.DeviceAllow == [ "/dev/dri/renderD128 rw" ];
    limitsApplied =
      !(unit ? TasksMax)
      && !(unit ? MemoryHigh)
      && limited.TasksMax == 256
      && limited.MemoryHigh == "1G"
      && limited.MemoryMax == "2G";

    mlOffByDefault =
      !(mlOff.alloy-server.environment ? ALLOY_ML_URL)
      && !(mlOff.alloy-server.environment ? ALLOY_ML_MODEL)
      && !(mlOff ? alloy-server-ml);
    mlUrlAloneSetsEnvironment =
      mlRemote.alloy-server.environment.ALLOY_ML_URL == "http://ml.example:3003"
      && mlRemote.alloy-server.environment.ALLOY_ML_MODEL == "alloy-game-v1"
      && !(mlRemote ? alloy-server-ml)
      && !(builtins.elem "alloy-server-ml.service" mlRemote.alloy-server.wants);
    mlEnableAddsLocalUnit =
      mlLocal.alloy-server.environment.ALLOY_ML_URL == "http://127.0.0.1:3003"
      && mlLocal.alloy-server.environment.ALLOY_ML_MODEL == "alloy-game-v1"
      && builtins.elem "alloy-server-ml.service" mlLocal.alloy-server.wants
      && builtins.elem "alloy-server-ml.service" mlLocal.alloy-server.after
      && !(builtins.elem "alloy-server-ml.service" mlLocal.alloy-server.requires)
      && mlLocalConfig.services.alloy-server.machineLearning.package.pname == "alloy-ml"
      && mlLocalUnit.environment.MACHINE_LEARNING_HOST == "127.0.0.1"
      && mlLocalUnit.environment.MACHINE_LEARNING_PORT == "3003"
      && mlLocalUnit.environment.MACHINE_LEARNING_CACHE_FOLDER == "/var/lib/alloy-server-ml/models"
      && mlLocalUnit.environment.HF_HUB_OFFLINE == "true"
      && !(mlLocalUnit.environment ? MACHINE_LEARNING_PRELOAD_MODEL);
    mlUnitSandboxed =
      mlLocalUnit.serviceConfig.DynamicUser
      && mlLocalUnit.serviceConfig.StateDirectory == "alloy-server-ml::ro"
      && mlLocalUnit.serviceConfig.Restart == "on-failure"
      && mlLocalUnit.serviceConfig.CapabilityBoundingSet == ""
      && mlLocalUnit.serviceConfig.PrivateDevices
      && mlLocalUnit.serviceConfig.ProtectSystem == "strict"
      && mlLocalUnit.serviceConfig.SystemCallFilter == unit.SystemCallFilter
      && !(builtins.elem "AF_UNIX" mlLocalUnit.serviceConfig.RestrictAddressFamilies)
      && mlLocalUnit.serviceConfig.IPAddressDeny == "any"
      && mlLocalUnit.serviceConfig.IPAddressAllow == "localhost";
    mlFollowsInstanceName =
      mlNamed.alloy-next.environment.ALLOY_ML_URL == "http://127.0.0.1:3004"
      && mlNamed.alloy-next.environment.ALLOY_ML_MODEL == "other-model"
      && builtins.elem "alloy-next-ml.service" mlNamed.alloy-next.wants
      && mlNamedUnit.environment.MACHINE_LEARNING_CACHE_FOLDER == "/var/lib/alloy-next-ml/models"
      && mlNamedUnit.environment.MACHINE_LEARNING_DEFAULT_MODEL == "other-model"
      && mlNamedUnit.serviceConfig.StateDirectory == "alloy-next-ml::ro"
      # The loopback-only filter would drop remote clients.
      && !(mlNamedUnit.serviceConfig ? IPAddressDeny);
  };
  failed = lib.attrNames (lib.filterAttrs (_: passed: !passed) checks);

  publicServerUrl = "https://alloy.test";
  nextStateDir = "/var/lib/alloy-next";
  # The highest exposure the unit may report, in the tenths --threshold
  # takes (systemd-analyze shows 0.0 for fully sandboxed to 10.0 for not at
  # all). Lower it when the sandbox tightens.
  exposureThreshold = 15;
in
{
  # The start wrappers run with a hostile environment: the stub fails unless
  # production mode and the asserted origin still reach it.
  eval =
    assert lib.assertMsg (failed == [ ]) "module checks failed: ${toString failed}";
    pkgs.runCommand "alloy-nixos-module-eval-test" { } ''
      ALLOY_ENV=development PUBLIC_SERVER_URL=http://override.example \
        ${(server { }).systemd.services.alloy-server.serviceConfig.ExecStart}
      ALLOY_ENV=development PUBLIC_SERVER_URL=http://override.example \
        ${environmentUrl.systemd.services.alloy-server.serviceConfig.ExecStart}
      touch "$out"
    '';

  vm = pkgs.testers.runNixOSTest {
    name = "alloy-module";

    nodes.machine = {
      imports = [
        alloyModule
        alloyNextModule
      ];

      virtualisation = {
        memorySize = 3072;
        cores = 2;
      };

      services.alloy-server = {
        enable = true;
        inherit publicServerUrl;
        environment.ALLOY_STEAMGRIDDB_API_KEY = "vm-test";
        tasksMax = 512;
        memoryHigh = "1G";
        memoryMax = "1536M";
      };

      services.alloy-next = {
        enable = true;
        user = "alloy-next";
        group = "alloy-next";
        port = 2553;
        stateDir = nextStateDir;
        storage.fs = {
          clipsPath = "${nextStateDir}/media/clips";
          thumbnailsPath = "${nextStateDir}/media/thumbnails";
          assetsPath = "${nextStateDir}/media/assets";
        };
        database = {
          name = "alloy-next";
          user = "alloy-next";
        };
        publicServerUrl = "https://next.alloy.test";
        environment.ALLOY_STEAMGRIDDB_API_KEY = "vm-test";
        machineLearning.enable = true;
      };

      environment.systemPackages = [
        pkgs.curl
        pkgs.jq
        # The same ffmpeg the service runs, to make the test clip.
        pkgs.ffmpeg-headless
      ];
    };

    testScript = ''
      import base64
      import hashlib
      import json
      import shlex

      machine.wait_for_unit("alloy-server.service")
      machine.wait_for_unit("alloy-next.service")
      machine.wait_until_succeeds("curl --fail --silent http://127.0.0.1:2552/health", timeout=120)
      machine.wait_until_succeeds("curl --fail --silent http://127.0.0.1:2553/health", timeout=120)

      with subtest("two instances"):
          for unit, port, user in [("alloy-server", 2552, "alloy"), ("alloy-next", 2553, "alloy-next")]:
              pid = machine.succeed(f"systemctl show --value -p MainPID {unit}.service").strip()
              owner = machine.succeed(f"ps -o user= -p {pid}").strip()
              assert owner == user, f"{unit} runs as {owner}, not {user}"
              machine.succeed(f"curl --fail --silent http://127.0.0.1:{port}/api/v1/setup")
              # The packaged web app, not an API-only 404.
              shell = machine.succeed(f"curl --fail --silent --location http://127.0.0.1:{port}/")
              assert 'id="boot-splash"' in shell and "/assets/" in shell, shell
          # Each instance migrated its own database and writes its own state.
          machine.succeed("runuser -u postgres -- psql -v ON_ERROR_STOP=1 -d alloy-next -c 'select 1 from \"user\" limit 1'")
          machine.succeed("test \"$(stat -c %U ${nextStateDir})\" = alloy-next")
          machine.succeed("test \"$(stat -c %U /var/lib/alloy)\" = alloy")

      with subtest("game identification"):
          machine.wait_for_unit("alloy-next-ml.service")
          machine.wait_until_succeeds(
              "test \"$(curl --fail --silent http://127.0.0.1:3003/ping)\" = pong", timeout=120
          )
          # Only alloy-next enables it; the first instance has neither the
          # unit nor the URL.
          machine.fail("systemctl cat alloy-server-ml.service")
          for port, enabled in [(2552, False), (2553, True)]:
              instance = json.loads(machine.succeed(f"curl --fail --silent http://127.0.0.1:{port}/api/v1/instance"))
              assert instance["gameIdentificationEnabled"] is enabled, f"port {port}: {instance}"

      with subtest("exposure score"):
          print(machine.succeed("systemd-analyze security --no-pager alloy-server.service"))
          machine.succeed(
              "systemd-analyze security --no-pager --threshold=${toString exposureThreshold} alloy-server.service"
          )

      with subtest("limits applied"):
          props = machine.succeed("systemctl show alloy-server.service -p TasksMax -p MemoryHigh -p MemoryMax -p MemoryDenyWriteExecute")
          print(props)
          assert "TasksMax=512" in props, props
          assert "MemoryHigh=1073741824" in props, props
          assert "MemoryMax=1610612736" in props, props
          assert "MemoryDenyWriteExecute=yes" in props, props

      # A user and a live session, the way the server stores them: the cookie
      # holds the token, the table its unpadded base64url SHA-256.
      token = "alloy-vm-test-session-token-0123456789"
      token_hash = base64.urlsafe_b64encode(hashlib.sha256(token.encode()).digest()).decode().rstrip("=")
      seed = f"""
        with u as (
          insert into "user" (username, display_name, role, status)
          values ('vmtest', 'VM test', 'user', 'active') returning id
        )
        insert into auth_session (token_hash, user_id, expires_at, last_seen_at)
        select '{token_hash}', id, now() + interval '1 day', now() from u;
      """
      machine.succeed(f"echo {shlex.quote(seed)} | runuser -u postgres -- psql -v ON_ERROR_STOP=1 alloy")

      headers = (
          f"--header 'Cookie: alloy_session={token}' "
          "--header 'Sec-Fetch-Site: same-origin' "
          "--header 'Origin: ${publicServerUrl}'"
      )
      api = "http://127.0.0.1:2552/api/v1"

      def call(method, path, *args):
          return machine.succeed(
              f"curl --fail-with-body --silent --show-error --request {method} {headers} {' '.join(args)} {api}{path}"
          )

      with subtest("upload and transcode"):
          machine.succeed(
              "ffmpeg -hide_banner -loglevel error -y "
              "-f lavfi -i testsrc=size=1280x720:rate=30:duration=4 "
              "-f lavfi -i sine=frequency=440:duration=4 "
              "-c:v libx264 -pix_fmt yuv420p -c:a aac -shortest -movflags +faststart /tmp/clip.mp4"
          )
          size = int(machine.succeed("stat -c %s /tmp/clip.mp4"))
          created = json.loads(call(
              "POST", "/clips", "--header 'Content-Type: application/json'",
              "--data " + shlex.quote(json.dumps({"contentType": "video/mp4", "sizeBytes": size, "title": "VM test"})),
          ))
          clip_id = created["clipId"]
          call("PUT", f"/clips/{clip_id}/upload/parts/1",
               "--header 'Content-Type: application/octet-stream'", "--data-binary @/tmp/clip.mp4")
          call("POST", f"/clips/{clip_id}/upload/complete")
          call("POST", f"/clips/{clip_id}/finalize")

          # The clip turns ready once probed, with a poster, waveform and
          # BlurHash (all ffmpeg runs); the renditions encode after that.
          def encoded(_):
              clip = json.loads(call("GET", f"/clips/{clip_id}"))
              if clip["status"] == "failed" or clip["failureReason"] is not None:
                  print(machine.succeed("journalctl -u alloy-server.service --no-pager | tail -n 50"))
                  raise Exception(f"transcode failed: {clip}")
              return clip["status"] == "ready" and not clip["encodeActive"]

          with machine.nested("waiting for the renditions"):
              retry(encoded, timeout_seconds=600)
          clip = json.loads(call("GET", f"/clips/{clip_id}"))
          print(json.dumps(clip, indent=2))
          assert clip["renditions"], f"no renditions: {clip}"

      # A system call outside the filter kills the caller with SIGSYS; make
      # sure no ffmpeg child died that way while the clip still succeeded.
      machine.fail("journalctl --no-pager -k | grep -i 'audit.*type=1326'")
      machine.fail("journalctl -u alloy-server.service --no-pager | grep -i 'bad system call\\|SIGSYS'")
    '';
  };
}
