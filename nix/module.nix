# `name` sets the option path (services.<name>) and the unit
# (<name>.service), so one host can run several instances; see README.md.
{
  self,
  name ? "alloy-server",
}:

{
  config,
  lib,
  pkgs,
  ...
}:

let
  cfg = config.services.${name};
  ml = cfg.machineLearning;
  mlUnit = "${name}-ml";

  packagesForSystem =
    self.packages.${pkgs.stdenv.hostPlatform.system}
      or (throw "alloy only packages x86_64-linux for now");
  defaultPackage =
    {
      node = packagesForSystem.default;
      go = packagesForSystem.alloy-server;
    }
    .${cfg.implementation};

  systemdDirectoryName =
    root: path:
    let
      pathString = toString path;
      prefix = "${root}/";
    in
    if lib.hasPrefix prefix pathString then
      lib.removePrefix prefix pathString
    else
      null;
  managedStateDirectory = systemdDirectoryName "/var/lib" cfg.stateDir;
  pathIsUnder =
    parent: child:
    let
      parentString = toString parent;
      childString = toString child;
    in
    childString == parentString || lib.hasPrefix "${parentString}/" childString;
  fsStoragePaths = [
    cfg.storage.fs.clipsPath
    cfg.storage.fs.thumbnailsPath
    cfg.storage.fs.assetsPath
  ];
  serverExternalWritePaths = lib.unique (
    lib.optionals (managedStateDirectory == null) [ cfg.stateDir ]
    ++ lib.filter (path: !(pathIsUnder cfg.stateDir path)) fsStoragePaths
  );
  isDatabaseUnixSocket = lib.hasPrefix "/" cfg.database.host;
  databaseConnectHost =
    if lib.hasPrefix "[" cfg.database.host then
      cfg.database.host
    else if lib.hasInfix ":" cfg.database.host then
      "[${cfg.database.host}]"
    else
      cfg.database.host;
  databaseUrl =
    if isDatabaseUnixSocket then
      "postgresql://${cfg.database.user}@localhost/${cfg.database.name}?host=${cfg.database.host}"
    else
      "postgresql://${cfg.database.user}@${databaseConnectHost}:${toString cfg.database.port}/${cfg.database.name}";
  hasEnv = name: builtins.hasAttr name cfg.environment;
  effectivePublicServerUrl =
    if hasEnv "PUBLIC_SERVER_URL" then
      cfg.environment.PUBLIC_SERVER_URL
    else
      cfg.publicServerUrl;
  hasHttpsPublicServerUrl =
    effectivePublicServerUrl != null
    && lib.hasPrefix "https://" (lib.toLower effectivePublicServerUrl);
  publicServerUrlForService =
    if effectivePublicServerUrl == null then "" else effectivePublicServerUrl;
  # Set at exec, after systemd applies environment and environmentFile, so
  # neither can lower production mode or replace the asserted HTTPS origin.
  # The Node server reads NODE_ENV; the Go server reads ALLOY_ENV first.
  serverStart = pkgs.writeShellScript "${name}-start" ''
    exec ${pkgs.coreutils}/bin/env \
      NODE_ENV=production \
      ALLOY_ENV=production \
      PUBLIC_SERVER_URL=${lib.escapeShellArg publicServerUrlForService} \
      ${lib.getExe cfg.package}
  '';
  # A wildcard listen address is not one to connect to, and an IPv6 literal
  # needs brackets in a URL.
  mlConnectHost =
    if ml.host == "0.0.0.0" then
      "127.0.0.1"
    else if ml.host == "::" then
      "[::1]"
    else if lib.hasInfix ":" ml.host then
      "[${ml.host}]"
    else
      ml.host;
  mlListensOnLoopback = lib.hasPrefix "127." ml.host || ml.host == "::1" || ml.host == "localhost";
  hasAccelerationDevices = cfg.accelerationDevices != [ ];
  # Sandboxing the Go server runs under. V8 rules some of it out for the
  # Node server, which keeps its sandbox. Everything here also holds for the
  # ffmpeg children, which inherit it; nix/module-go-vm-test.nix transcodes
  # an upload under it.
  goSandbox = {
    # Port 2552 needs no capability and the service never changes users.
    CapabilityBoundingSet = "";
    AmbientCapabilities = "";
    # TCP to clients, Postgres and outbound HTTPS; the Postgres socket.
    RestrictAddressFamilies = [
      "AF_INET"
      "AF_INET6"
      "AF_UNIX"
    ];
    RestrictNamespaces = true;
    ProtectKernelTunables = true;
    ProtectKernelModules = true;
    ProtectKernelLogs = true;
    # Read-only: the Go runtime reads its cgroup's CPU limit for GOMAXPROCS.
    ProtectControlGroups = true;
    ProtectClock = true;
    ProtectHostname = true;
    ProtectProc = "invisible";
    LockPersonality = true;
    RestrictRealtime = true;
    RestrictSUIDSGID = true;
    SystemCallArchitectures = "native";
    # @system-service includes @resources, which the media pipeline needs to
    # lower ffmpeg's priority (setpriority). Neither the server nor ffmpeg
    # changes owners, users or roots, so @privileged goes.
    SystemCallFilter = [
      "@system-service"
      "~@privileged"
    ];
    RemoveIPC = true;
  }
  # GPU drivers are the exception: the NVIDIA stack reads /proc/driver and
  # JIT-compiles kernels into writable executable memory, and the module
  # test cannot exercise any of them. With acceleration devices both stay
  # off. Go needs neither; the packaged software ffmpeg transcodes under
  # both in the module test.
  // lib.optionalAttrs (!hasAccelerationDevices) {
    ProcSubset = "pid";
    MemoryDenyWriteExecute = true;
  };
in
{
  options.services.${name} = {
    enable = lib.mkEnableOption "Alloy";

    implementation = lib.mkOption {
      type = lib.types.enum [
        "node"
        "go"
      ];
      default = "node";
      description = ''
        Which server the default package runs. "node" is the TypeScript
        server with the legacy React web app. "go" is its Go rewrite
        (packages.alloy-server), which serves the versioned /api/v1 API and
        the SolidJS web app (packages.alloy-web). Both read the same
        environment, but the two web apps use different APIs, so switching
        changes the web app too. The Go server runs under a
        stricter systemd sandbox (no capabilities, a system call filter,
        restricted address families, protected kernel interfaces, and, when
        accelerationDevices is empty, no writable executable memory). Set
        this to "go" too when package is a Go build.
      '';
    };

    package = lib.mkOption {
      type = lib.types.package;
      default = defaultPackage.override { ffmpegPackage = cfg.ffmpegPackage; };
      defaultText = lib.literalExpression ''inputs.alloy.packages.''${pkgs.stdenv.hostPlatform.system}.''${if config.services.${name}.implementation == "go" then "alloy-server" else "default"}.override { ffmpegPackage = config.services.${name}.ffmpegPackage; }'';
      description = "Alloy package to run. Overrides implementation.";
    };

    ffmpegPackage = lib.mkOption {
      type = lib.types.package;
      default = pkgs.ffmpeg-headless;
      defaultText = lib.literalExpression "pkgs.ffmpeg-headless";
      example = lib.literalExpression "pkgs.jellyfin-ffmpeg";
      description = ''
        ffmpeg package placed on Alloy's PATH. Use pkgs.jellyfin-ffmpeg for
        hardware acceleration support (NVENC, Intel Quick Sync, VA-API); the
        default ffmpeg-headless only carries software encoders. Hardware
        encoding additionally requires services.${name}.accelerationDevices
        and the matching host drivers (see that option's description).
      '';
    };

    accelerationDevices = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [ "/dev/dri/renderD128" ];
      description = ''
        Device nodes the transcoder may use for hardware-accelerated encoding,
        e.g. the DRI render node for VA-API and Intel Quick Sync. When
        non-empty, the service loses PrivateDevices isolation, is restricted
        to exactly these devices via DeviceAllow, and joins the video/render
        groups.

        For Intel Quick Sync (QSV) the host also needs the runtime drivers:

          hardware.graphics = {
            enable = true;
            extraPackages = with pkgs; [
              intel-media-driver # iHD VA-API driver
              vpl-gpu-rt # oneVPL runtime for QSV (12th gen+)
            ];
          };

        Combine with services.${name}.ffmpegPackage =
        pkgs.jellyfin-ffmpeg, which is built with QSV (libvpl) and VA-API
        support.
      '';
    };

    user = lib.mkOption {
      type = lib.types.str;
      default = "alloy";
      description = "User account the Alloy service runs as.";
    };

    group = lib.mkOption {
      type = lib.types.str;
      default = "alloy";
      description = "Group account the Alloy service runs as.";
    };

    extraGroups = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Extra groups for the Alloy service user.";
    };

    port = lib.mkOption {
      type = lib.types.port;
      default = 2552;
      description = "TCP port Alloy listens on.";
    };

    publicServerUrl = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "https://alloy.example.com";
      description = "Externally reachable HTTPS Alloy origin. Required in production.";
    };

    trustedOrigins = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      example = [ "https://alloy.example.com" ];
      description = "Additional trusted browser origins for Alloy requests.";
    };

    trustedProxies = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [
        "127.0.0.1"
        "::1"
      ];
      example = [ "10.0.0.0/8" ];
      description = ''
        IP addresses or CIDR ranges of reverse proxies allowed to report the
        client address through X-Forwarded-For. Rate limits and session IPs
        use the right-most address not listed here; requests from other peers
        are keyed on their socket address. The default trusts a TLS-terminating
        proxy on the same host. Add the proxy's address when it runs elsewhere,
        or set this to [ ] when clients connect to Alloy directly.
      '';
    };

    tasksMax = lib.mkOption {
      type = lib.types.nullOr (lib.types.either lib.types.ints.positive lib.types.str);
      default = null;
      example = 512;
      description = ''
        systemd TasksMax for the service: the most threads and processes it
        may have at once, ffmpeg children included. Unset keeps systemd's
        default (DefaultTasksMax, 15% of the kernel's limit). Each transcode
        is one ffmpeg process with up to ALLOY_TRANSCODE_THREADS threads
        (0 means one per CPU), times ALLOY_TRANSCODE_CONCURRENCY, so leave
        room for those on top of the server's own threads.
      '';
    };

    memoryHigh = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "2G";
      description = ''
        systemd MemoryHigh for the service: above it the kernel throttles
        the service and reclaims its memory aggressively, so a burst of
        transcodes slows Alloy down instead of pushing the rest of the host
        into swap. Unset means no limit. The right value depends on the
        transcoding load: each concurrent ffmpeg transcode can take several
        hundred MB at high resolutions, on top of the server itself.
      '';
    };

    memoryMax = lib.mkOption {
      type = lib.types.nullOr lib.types.str;
      default = null;
      example = "3G";
      description = ''
        systemd MemoryMax for the service: a hard limit at which the kernel
        OOM-kills inside the service (usually the largest ffmpeg) instead of
        elsewhere on the host. Unset means no limit. Set it above memoryHigh
        so throttling starts before anything is killed.
      '';
    };

    openFirewall = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Open the Alloy port in the NixOS firewall.";
    };

    stateDir = lib.mkOption {
      type = lib.types.path;
      default = "/var/lib/alloy";
      description = ''
        Mutable Alloy state directory. Paths below /var/lib are managed with
        systemd StateDirectory. Other paths must be created by the operator.
      '';
    };

    environment = lib.mkOption {
      type = lib.types.attrsOf lib.types.str;
      default = { };
      example = {
        ALLOY_DEFAULT_STORAGE_QUOTA_BYTES = "107374182400";
      };
      description = ''
        Additional environment variables for Alloy; see `.env.example` for
        the full list. Values here override the ones this module sets. The
        `ALLOY_*` admin settings (sign-in, limits, transcoding, appearance)
        are defaults: an admin can change each one in the admin UI, and a
        value saved there wins until the admin resets it.
      '';
    };

    environmentFile = lib.mkOption {
      type = lib.types.nullOr lib.types.path;
      default = null;
      example = "/run/secrets/alloy.env";
      description = ''
        Optional systemd environment file containing secret Alloy environment
        variables such as ALLOY_STEAMGRIDDB_API_KEY, DATABASE_URL,
        PGPASSWORD, ALLOY_OIDC_CLIENT_SECRET, and ALLOY_SETUP_TOKEN. The file is read by systemd
        at service start and is not copied into the Nix store.
      '';
    };

    storage = {
      fs = {
        clipsPath = lib.mkOption {
          type = lib.types.path;
          default = "${cfg.stateDir}/storage/clips";
          defaultText = lib.literalExpression ''"''${config.services.${name}.stateDir}/storage/clips"'';
          description = "Filesystem root for clip sources and derived clip media.";
        };

        thumbnailsPath = lib.mkOption {
          type = lib.types.path;
          default = "${cfg.stateDir}/storage/thumbnails";
          defaultText = lib.literalExpression ''"''${config.services.${name}.stateDir}/storage/thumbnails"'';
          description = "Filesystem root for clip thumbnails.";
        };

        assetsPath = lib.mkOption {
          type = lib.types.path;
          default = "${cfg.stateDir}/storage/assets";
          defaultText = lib.literalExpression ''"''${config.services.${name}.stateDir}/storage/assets"'';
          description = "Filesystem root for misc assets: user avatars/banners and admin-authored game assets.";
        };
      };

    };

    machineLearning = {
      enable = lib.mkEnableOption ''
        a local alloy-ml classifier (${mlUnit}.service) for upload-time game
        suggestions. The model bundle is not packaged: see modelDir
      '';

      package = lib.mkOption {
        type = lib.types.package;
        default = packagesForSystem.alloy-ml;
        defaultText = lib.literalExpression "inputs.alloy.packages.\${pkgs.stdenv.hostPlatform.system}.alloy-ml";
        description = "alloy-ml package the local classifier runs.";
      };

      host = lib.mkOption {
        type = lib.types.str;
        default = "127.0.0.1";
        description = ''
          Address the local classifier listens on. It has no authentication,
          so keep it on loopback unless an Alloy server on another host uses
          it. On a loopback address the unit is also denied all other
          network traffic.
        '';
      };

      port = lib.mkOption {
        type = lib.types.port;
        default = 3003;
        description = "TCP port the local classifier listens on.";
      };

      model = lib.mkOption {
        type = lib.types.str;
        default = "alloy-game-v1";
        description = ''
          Model bundle to classify with: the directory name below
          modelDir/game-classification, and the model Alloy asks for
          (ALLOY_ML_MODEL).
        '';
      };

      modelDir = lib.mkOption {
        type = lib.types.path;
        default = "/var/lib/${mlUnit}/models";
        description = ''
          Directory the local classifier reads model bundles from. Place
          model.onnx, model_config.json and labels.json in
          modelDir/game-classification/<model>, readable by other users: the
          unit runs as a dynamic user and gets the directory read-only. The
          default lies in the unit's state directory, which systemd keeps
          closed to everyone but root and the unit. Until the bundle is
          there the classifier runs and answers requests with 503.
        '';
      };

      environment = lib.mkOption {
        type = lib.types.attrsOf lib.types.str;
        default = { };
        example = {
          MACHINE_LEARNING_MODEL_TTL = "0";
        };
        description = ''
          Additional environment variables for the local classifier; see
          `machine-learning/runtime/README.md`. Values here override the ones
          this module sets. The unit cannot download models: modelDir is
          read-only to it, and listening on loopback it reaches loopback
          addresses only.
        '';
      };

      url = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = if ml.enable then "http://${mlConnectHost}:${toString ml.port}" else null;
        defaultText = lib.literalExpression ''if config.services.${name}.machineLearning.enable then "http://''${host}:''${toString port}" else null'';
        example = "http://ml.internal:3003";
        description = ''
          Base URL of the alloy-ml classifier Alloy asks for game suggestions
          (ALLOY_ML_URL, with model as ALLOY_ML_MODEL). Null turns the
          feature off. Set only this, without enable, to use a classifier
          that runs elsewhere. Only the Go server reads it; set
          ALLOY_ML_TIMEOUT_MS through environment.
        '';
      };
    };

    database = {
      enable = lib.mkEnableOption "a local PostgreSQL server for Alloy" // {
        default = true;
      };

      createDB = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Whether to automatically create the Alloy PostgreSQL database and role.";
      };

      name = lib.mkOption {
        type = lib.types.str;
        default = "alloy";
        description = "PostgreSQL database name.";
      };

      user = lib.mkOption {
        type = lib.types.str;
        default = "alloy";
        description = "PostgreSQL role name.";
      };

      host = lib.mkOption {
        type = lib.types.str;
        default = "/run/postgresql";
        example = "127.0.0.1";
        description = ''
          Hostname or address of the PostgreSQL server. If this is an absolute
          path, it is treated as a Unix socket directory.
          Set database.enable = false when using a remote or independently
          managed PostgreSQL server.
        '';
      };

      port = lib.mkOption {
        type = lib.types.port;
        default = 5432;
        description = "Port of the PostgreSQL server.";
      };
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = [
      {
        assertion = pkgs.stdenv.hostPlatform.system == "x86_64-linux";
        message = "services.${name} currently supports x86_64-linux only.";
      }
      {
        assertion = effectivePublicServerUrl != null;
        message = "Set services.${name}.publicServerUrl or services.${name}.environment.PUBLIC_SERVER_URL for production deployments.";
      }
      {
        assertion = hasHttpsPublicServerUrl;
        message = "The effective services.${name} PUBLIC_SERVER_URL must use https:// in production.";
      }
      {
        assertion = !hasEnv "NODE_ENV" || cfg.environment.NODE_ENV == "production";
        message = "services.${name}.environment.NODE_ENV must be production.";
      }
      {
        assertion = !hasEnv "ALLOY_ENV" || cfg.environment.ALLOY_ENV == "production";
        message = "services.${name}.environment.ALLOY_ENV must be production.";
      }
      {
        assertion =
          cfg.environmentFile != null
          || hasEnv "ALLOY_STEAMGRIDDB_API_KEY";
        message = "Set ALLOY_STEAMGRIDDB_API_KEY through services.${name}.environmentFile or services.${name}.environment.";
      }
      {
        assertion =
          !(cfg.database.enable && cfg.database.createDB && isDatabaseUnixSocket)
          || cfg.user == cfg.database.user;
        message = "services.${name}.user must match services.${name}.database.user when creating a peer-authenticated local PostgreSQL database.";
      }
    ];

    users.groups.${cfg.group} = { };
    users.users.${cfg.user} = {
      isSystemUser = true;
      group = cfg.group;
      extraGroups = cfg.extraGroups;
      home = cfg.stateDir;
    };

    services.postgresql = lib.mkIf cfg.database.enable {
      enable = true;
      settings = lib.mkIf isDatabaseUnixSocket {
        unix_socket_directories = cfg.database.host;
      };
      ensureDatabases = lib.mkIf cfg.database.createDB [ cfg.database.name ];
      ensureUsers = lib.mkIf cfg.database.createDB [
        {
          name = cfg.database.user;
          ensureDBOwnership = true;
          ensureClauses.login = true;
        }
      ];
    };

    networking.firewall.allowedTCPPorts = lib.mkIf cfg.openFirewall [ cfg.port ];

    systemd.tmpfiles.rules = map (path: "e ${path} 0750 ${cfg.user} ${cfg.group} - -") (
      lib.filter (path: !(pathIsUnder cfg.stateDir path)) fsStoragePaths
    );

    systemd.services.${name} = {
      description = if name == "alloy-server" then "Alloy server" else "Alloy server (${name})";
      wantedBy = [ "multi-user.target" ];
      requires = lib.optional cfg.database.enable "postgresql.target";
      # Game suggestions are optional, so the classifier is wanted, never
      # required: the server starts and keeps running without it.
      wants =
        [ "network-online.target" ]
        ++ lib.optional cfg.database.enable "postgresql.target"
        ++ lib.optional ml.enable "${mlUnit}.service";
      after =
        [ "network-online.target" ]
        ++ lib.optional cfg.database.enable "postgresql.target"
        ++ lib.optional ml.enable "${mlUnit}.service";

      environment =
        {
          DATABASE_URL = databaseUrl;
          PORT = toString cfg.port;
          TRUSTED_ORIGINS = lib.concatStringsSep "," ([ publicServerUrlForService ] ++ cfg.trustedOrigins);
          ALLOY_TRUSTED_PROXIES = lib.concatStringsSep "," cfg.trustedProxies;
          ALLOY_STORAGE_FS_CLIPS_PATH = toString cfg.storage.fs.clipsPath;
          ALLOY_STORAGE_FS_THUMBNAILS_PATH = toString cfg.storage.fs.thumbnailsPath;
          ALLOY_STORAGE_FS_ASSETS_PATH = toString cfg.storage.fs.assetsPath;
          PGHOST = cfg.database.host;
          PGUSER = cfg.database.user;
          PGDATABASE = cfg.database.name;
        }
        // lib.optionalAttrs (!isDatabaseUnixSocket) {
          PGPORT = toString cfg.database.port;
        }
        // lib.optionalAttrs (ml.url != null) {
          ALLOY_ML_URL = ml.url;
          ALLOY_ML_MODEL = ml.model;
        }
        // cfg.environment;

      serviceConfig =
        {
          ExecStart = serverStart;
          User = cfg.user;
          Group = cfg.group;
          WorkingDirectory = cfg.stateDir;
          Restart = "on-failure";
          RestartSec = 5;
          UMask = "0077";

          NoNewPrivileges = true;
          # Hardware transcoding needs the real /dev for the allowed render
          # nodes; without acceleration devices, keep /dev fully private.
          PrivateDevices = !hasAccelerationDevices;
          PrivateTmp = true;
          ProtectSystem = "strict";
          ProtectHome = true;
          StateDirectory = lib.mkIf (managedStateDirectory != null) managedStateDirectory;
          ReadWritePaths = serverExternalWritePaths;
        }
        // lib.optionalAttrs (cfg.implementation == "go") goSandbox
        // lib.optionalAttrs (cfg.tasksMax != null) {
          TasksMax = cfg.tasksMax;
        }
        // lib.optionalAttrs (cfg.memoryHigh != null) {
          MemoryHigh = cfg.memoryHigh;
        }
        // lib.optionalAttrs (cfg.memoryMax != null) {
          MemoryMax = cfg.memoryMax;
        }
        // lib.optionalAttrs hasAccelerationDevices {
          DevicePolicy = "closed";
          DeviceAllow = map (device: "${device} rw") cfg.accelerationDevices;
          SupplementaryGroups = [
            "video"
            "render"
          ];
        }
        // lib.optionalAttrs (cfg.environmentFile != null) {
          EnvironmentFile = cfg.environmentFile;
        }
        // lib.optionalAttrs (managedStateDirectory != null) {
          StateDirectoryMode = "0750";
        };
    };

    systemd.services.${mlUnit} = lib.mkIf ml.enable {
      description =
        if name == "alloy-server" then "Alloy game classifier" else "Alloy game classifier (${name})";
      wantedBy = [ "multi-user.target" ];

      # MACHINE_LEARNING_PRELOAD_MODEL stays unset: preloading a bundle that
      # is not there yet fails startup, while without it only /predict fails
      # (503) until the bundle is placed.
      environment = {
        MACHINE_LEARNING_HOST = ml.host;
        MACHINE_LEARNING_PORT = toString ml.port;
        MACHINE_LEARNING_CACHE_FOLDER = toString ml.modelDir;
        MACHINE_LEARNING_DEFAULT_MODEL = ml.model;
        HF_HUB_OFFLINE = "true";
        # Offline, nothing is written. huggingface-hub is only imported to
        # download and would then use ~/.cache/huggingface; the dynamic
        # user's home is /.
        HF_HOME = "/var/cache/${mlUnit}/huggingface";
      }
      // ml.environment;

      serviceConfig = {
        ExecStart = lib.getExe ml.package;
        DynamicUser = true;
        # Owned by the unit so that only root and the unit can enter it, but
        # mounted read-only: the bundle is placed by the operator.
        StateDirectory = "${mlUnit}::ro";
        StateDirectoryMode = "0750";
        CacheDirectory = mlUnit;
        CacheDirectoryMode = "0750";
        Restart = "on-failure";
        RestartSec = 5;
        UMask = "0077";

        # The Go server's sandbox (goSandbox above), with three differences.
        # MemoryDenyWriteExecute is off: nixpkgs' ONNX Runtime has the
        # OpenVINO provider, which alloy-ml prefers and which JIT-compiles
        # its kernels; under it the first /predict fails ("can't protect").
        # ProcSubset=pid is off: ONNX Runtime reads the CPU's features from
        # /proc/cpuinfo and warns of slower inference without it. AF_UNIX
        # is not needed.
        NoNewPrivileges = true;
        PrivateDevices = true;
        PrivateTmp = true;
        ProtectSystem = "strict";
        ProtectHome = true;
        CapabilityBoundingSet = "";
        AmbientCapabilities = "";
        RestrictAddressFamilies = [
          "AF_INET"
          "AF_INET6"
        ];
        RestrictNamespaces = true;
        ProtectKernelTunables = true;
        ProtectKernelModules = true;
        ProtectKernelLogs = true;
        ProtectControlGroups = true;
        ProtectClock = true;
        ProtectHostname = true;
        ProtectProc = "invisible";
        LockPersonality = true;
        RestrictRealtime = true;
        RestrictSUIDSGID = true;
        SystemCallArchitectures = "native";
        # @resources stays in: the inference threads set their CPU affinity.
        SystemCallFilter = [
          "@system-service"
          "~@privileged"
        ];
        RemoveIPC = true;
      }
      # The classifier makes no connections of its own. IPAddressDeny also
      # filters by the peer's address on the way in, so it only fits while
      # every client is local.
      // lib.optionalAttrs mlListensOnLoopback {
        IPAddressDeny = "any";
        IPAddressAllow = "localhost";
      };
    };
  };
}
