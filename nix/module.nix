{ config, lib, pkgs, ... }:
let
  cfg = config.services.memi;
  toml = pkgs.formats.toml { };
  configFile = toml.generate "memi-config.toml" cfg.settings;
  start = pkgs.writeShellScript "start-memi" ''
    set -eu
    ${lib.optionalString (cfg.mcp.tokenFile != null) ''
      MEMI_MCP_TOKEN="$(${pkgs.coreutils}/bin/cat -- "$CREDENTIALS_DIRECTORY/mcp-token")"
      export MEMI_MCP_TOKEN
    ''}
    exec ${lib.getExe cfg.package} ${lib.escapeShellArgs (
      [ "--config" configFile "serve" ]
      ++ lib.optional cfg.mcp.enable "--mcp"
      ++ lib.optionals (cfg.mcp.host != null) [ "--mcp-host" cfg.mcp.host ]
      ++ lib.optionals (cfg.mcp.port != null) [ "--mcp-port" (toString cfg.mcp.port) ]
      ++ cfg.extraArgs
    )}
  '';
  service = {
    description = "memi memory server";
    wantedBy = [ (if cfg.mode == "user" then "default.target" else "multi-user.target") ];
    serviceConfig = {
      ExecStart = start;
      Restart = "on-failure";
    } // lib.optionalAttrs (cfg.mcp.tokenFile != null) {
      LoadCredential = "mcp-token:${cfg.mcp.tokenFile}";
    } // lib.optionalAttrs (cfg.mode == "system") {
      User = "memi";
      Group = "memi";
      StateDirectory = "memi";
      StateDirectoryMode = "0700";
      Environment = "MEMI_HOME=/var/lib/memi";
    };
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
    mcp = {
      enable = lib.mkEnableOption "the memi MCP listener";
      host = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        description = "Address for the optional TCP MCP listener.";
      };
      port = lib.mkOption {
        type = lib.types.nullOr lib.types.port;
        default = null;
        description = "Port for the optional TCP MCP listener.";
      };
      tokenFile = lib.mkOption {
        type = lib.types.nullOr lib.types.str;
        default = null;
        description = "Absolute runtime path to a secret file, read into MEMI_MCP_TOKEN at service start.";
      };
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
    assertions = [ {
      assertion = cfg.mcp.tokenFile == null || lib.hasPrefix "/" cfg.mcp.tokenFile;
      message = "services.memi.mcp.tokenFile must be an absolute runtime path.";
    } ];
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
