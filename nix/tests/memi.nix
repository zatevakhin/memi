{ pkgs, module, package, fullPackage ? null }:
pkgs.testers.runNixOSTest {
  name = "memi";
  nodes.machine = { ... }: {
    imports = [ module ];
    users.users.alice = {
      isNormalUser = true;
      uid = 1000;
      linger = true;
    };
    # A stand-in for a runtime-provisioned secret; never put real secrets in the Nix store.
    environment.etc."memi-api-token".text = "vm-api-token";
    environment.systemPackages = [ pkgs.curl ];
    services.memi = {
      enable = true;
      inherit package;
      mode = "user";
      api.tokenFile = "/etc/memi-api-token";
      settings.default_scope = "test";
    };
  };
  nodes.system = { ... }: {
    imports = [ module ];
    services.memi = {
      enable = true;
      mode = "system";
      package = if fullPackage != null then fullPackage else package;
      http.enable = false;
    };
  };
  testScript = ''
    machine.start()
    machine.wait_for_unit("user@1000.service", timeout=60)
    as_alice = "runuser -u alice -- env XDG_RUNTIME_DIR=/run/user/1000 "
    machine.wait_until_succeeds(as_alice + "systemctl --user is-active memi.service", timeout=30)
    machine.wait_until_succeeds(as_alice + "memi --deadline 1s server status", timeout=30)
    machine.succeed(as_alice + "memi --deadline 1s stats")
    machine.succeed("test -S /run/user/1000/memi/mcp.sock")
    # One HTTP port: MCP at /mcp, the CLI API at /api with its token.
    machine.wait_for_open_port(3040)
    machine.succeed("curl -sS -o /dev/null -w '%{http_code}' -X POST http://127.0.0.1:3040/mcp | grep -qv 404")
    machine.succeed("test $(curl -sS -o /dev/null -w '%{http_code}' http://127.0.0.1:3040/api) = 401")
    machine.succeed("memi --url http://127.0.0.1:3040 --token vm-api-token --deadline 2s stats")
    machine.fail("memi --url http://127.0.0.1:3040 --deadline 2s stats")

    system.start()
    system.wait_for_unit("memi.service", timeout=60)
    env = "systemctl show -p Environment --value memi.service | tr ' ' '\\n'"
    system.succeed(env + " | grep -Fx MEMI_HOME=/var/lib/memi")
    system.succeed(env + " | grep -Fx XDG_CACHE_HOME=/var/cache/memi")
    system.succeed("test -d /var/cache/memi && test $(stat -c %U:%G /var/cache/memi) = memi:memi")
    system.succeed("runuser -u memi -- test -w /var/cache/memi")
    system.wait_until_succeeds("runuser -u memi -- env MEMI_HOME=/var/lib/memi memi --deadline 1s stats", timeout=30)
  '';
}
