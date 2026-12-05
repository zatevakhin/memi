{ pkgs, module, package }:
pkgs.testers.runNixOSTest {
  name = "memi";
  nodes.machine = { ... }: {
    imports = [ module ];
    users.users.alice = {
      isNormalUser = true;
      uid = 1000;
      linger = true;
    };
    services.memi = {
      enable = true;
      inherit package;
      mode = "user";
      mcp.enable = true;
      settings.default_scope = "test";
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
  '';
}
