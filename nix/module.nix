{ config, lib, pkgs, ... }:
let
  cfg = config.services.memi;
  toml = pkgs.formats.toml { };
  configFile = toml.generate "memi-config.toml" cfg.settings;
  switch = name: value: "--${name}=${lib.boolToString value}";
  tokens = lib.filter (token: token.file != null) [
    { name = "mcp-token"; variable = "MEMI_MCP_TOKEN"; file = cfg.mcp.tokenFile; }
    { name = "api-token"; variable = "MEMI_API_TOKEN"; file = cfg.api.tokenFile; }
  ];
  start = pkgs.writeShellScript "start-memi" ''
    set -eu
    ${lib.concatMapStrings (token: ''
      ${token.variable}="$(${pkgs.coreutils}/bin/cat -- "$CREDENTIALS_DIRECTORY/${token.name}")"
      export ${token.variable}
    '') tokens}
    exec ${lib.getExe cfg.package} ${lib.escapeShellArgs (
      [ "--config" configFile "serve"
        (switch "http" cfg.http.enable)
        "--http-host" cfg.http.host
        "--http-port" (toString cfg.http.port)
        (switch "mcp" cfg.mcp.enable)
        (switch "api" cfg.api.enable)
        (switch "ui" cfg.ui.enable)
      ]
      ++ cfg.extraArgs
    )}
  '';
  service = {
    description = "memi memory server";
    wantedBy = [ (if cfg.mode == "user" then "default.target" else "multi-user.target") ];
    serviceConfig = {
      ExecStart = start;
      Restart = "on-failure";
    } // lib.optionalAttrs (tokens != [ ]) {
      LoadCredential = map (token: "${token.name}:${token.file}") tokens;
    } // lib.optionalAttrs (cfg.mode == "system") {
      User = "memi";
      Group = "memi";
      StateDirectory = "memi";
      StateDirectoryMode = "0700";
      CacheDirectory = "memi";
      Environment = [ "MEMI_HOME=/var/lib/memi" "XDG_CACHE_HOME=/var/cache/memi" ];
    };
  };
  tokenFile = what: lib.mkOption {
    type = lib.types.nullOr lib.types.str;
    default = null;
    description = "Absolute runtime path to a secret file, read into ${what} at service start.";
  };
in {
  options.services.memi = {
    enable = lib.mkEnableOption "the memi memory server";
    package = lib.mkOption {
      type = lib.types.package;
      description = "The memi package to install and run.";
    };
    mode = lib.mkOption {
      type = lib.types.enum [ "user" "system" ];
      default = "user";
      description = "Run a service for each user manager, or one system service as memi.";
    };
    http = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Serve the HTTP listener (MCP at /mcp, the CLI API at /api, the UI at /). Off leaves only the Unix sockets.";
      };
      host = lib.mkOption {
        type = lib.types.str;
        default = "127.0.0.1";
        description = "Address of the HTTP listener.";
      };
      port = lib.mkOption {
        type = lib.types.port;
        default = 3040;
        description = "Port of the HTTP listener.";
      };
    };
    mcp = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Serve MCP at /mcp and on mcp.sock.";
      };
      tokenFile = tokenFile "MEMI_MCP_TOKEN (the bearer token for /mcp)";
    };
    api = {
      enable = lib.mkOption {
        type = lib.types.bool;
        default = true;
        description = "Serve the CLI API at /api.";
      };
      tokenFile = tokenFile "MEMI_API_TOKEN (the bearer token for /api)";
    };
    ui.enable = lib.mkOption {
      type = lib.types.bool;
      default = false;
      description = "Serve the read-only web UI at /. It has no login.";
    };
    extraArgs = lib.mkOption {
      type = lib.types.listOf lib.types.str;
      default = [ ];
      description = "Additional arguments for memi serve.";
    };
    settings = lib.mkOption {
      type = toml.type;
      default = { };
      description = "Settings rendered to a TOML file in the Nix store. Do not put secrets here.";
    };
  };

  config = lib.mkIf cfg.enable {
    assertions = map (token: {
      assertion = lib.hasPrefix "/" token.file;
      message = "services.memi.${lib.removeSuffix "-token" token.name}.tokenFile must be an absolute runtime path.";
    }) tokens;
    environment.systemPackages = [ cfg.package ];
    systemd.user.services.memi = lib.mkIf (cfg.mode == "user") service;
    systemd.services.memi = lib.mkIf (cfg.mode == "system") service;
    users.users.memi = lib.mkIf (cfg.mode == "system") {
      isSystemUser = true;
      group = "memi";
      home = "/var/lib/memi";
    };
    users.groups.memi = lib.mkIf (cfg.mode == "system") { };
  };
}
