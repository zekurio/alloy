# Boots services.alloy-server with implementation = "go" in a VM and uploads
# and transcodes a clip through the API, so the Go sandbox in module.nix is
# exercised by the server, Postgres over its socket, and the ffmpeg children
# that inherit it. Also reports the unit's systemd-analyze exposure score,
# next to the sandbox the Node server runs under.
#
# A second instance from the flake's named module (lib.nixosModule) runs on
# the same host with its own user, group, port, state, storage and database,
# to check that two instances merge and stay apart. That instance also runs
# the game classifier unit, without a model bundle: the unit must start, and
# the server must report game identification as configured.
{
  nixpkgs,
  pkgs,
  self,
  system,
}:

let
  alloyModule = import ./module.nix { inherit self; };
  alloyNextModule = self.lib.nixosModule { name = "alloy-next"; };
  publicServerUrl = "https://alloy.test";
  nextStateDir = "/var/lib/alloy-next";

  # The unit as the Node server gets it, which is what the Go server ran
  # under before it had its own sandbox. A stub package keeps the Node build
  # out of this test; the sandbox does not depend on the package.
  nodeUnit =
    let
      evaluated = nixpkgs.lib.nixosSystem {
        inherit system;
        modules = [
          alloyModule
          {
            system.stateVersion = "26.05";
            services.alloy-server = {
              enable = true;
              package = pkgs.writeShellScriptBin "alloy" "true";
              inherit publicServerUrl;
              environment.ALLOY_STEAMGRIDDB_API_KEY = "vm-test";
            };
          }
        ];
      };
    in
    "${evaluated.config.systemd.units."alloy-server.service".unit}/alloy-server.service";

  # The highest exposure the Go unit may report, in the tenths --threshold
  # takes (systemd-analyze shows 0.0 for fully sandboxed to 10.0 for not at
  # all). Lower it when the sandbox tightens.
  goExposureThreshold = 15;
in
pkgs.testers.runNixOSTest {
  name = "alloy-go-server";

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
      implementation = "go";
      inherit publicServerUrl;
      environment.ALLOY_STEAMGRIDDB_API_KEY = "vm-test";
      tasksMax = 512;
      memoryHigh = "1G";
      memoryMax = "1536M";
    };

    services.alloy-next = {
      enable = true;
      implementation = "go";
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

    environment.etc."alloy-node.service".source = nodeUnit;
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
        go_online = machine.succeed("systemd-analyze security --no-pager alloy-server.service")
        go_offline = machine.succeed(
            "systemd-analyze security --no-pager --offline=true /etc/systemd/system/alloy-server.service | tail -n 1"
        )
        node_offline = machine.succeed(
            "systemd-analyze security --no-pager --offline=true /etc/alloy-node.service | tail -n 1"
        )
        print(go_online)
        print("go unit (offline): " + go_offline.strip())
        print("node unit, the Go server's previous sandbox (offline): " + node_offline.strip())
        machine.succeed(
            "systemd-analyze security --no-pager --threshold=${toString goExposureThreshold} alloy-server.service"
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
}
