{
  description = "memi local memory server";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixos-unstable";
    flake-parts.url = "github:hercules-ci/flake-parts";
    rust-overlay.url = "github:oxalica/rust-overlay";
  };

  outputs = inputs:
    inputs.flake-parts.lib.mkFlake {inherit inputs;} {
      systems = inputs.nixpkgs.lib.systems.flakeExposed;

      perSystem = {system, ...}: let
        overlays = [inputs.rust-overlay.overlays.default];
        pkgs = import inputs.nixpkgs {
          inherit system overlays;
        };

        rustToolchain = pkgs.rust-bin.fromRustupToolchainFile ./rust-toolchain.toml;
        rustPlatform = pkgs.makeRustPlatform {
          cargo = rustToolchain;
          rustc = rustToolchain;
        };
      in {
        packages.default = rustPlatform.buildRustPackage {
          pname = "memi";
          version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package.version;
          src = pkgs.lib.cleanSource ./.;
          cargoLock.lockFile = ./Cargo.lock;
          MEMI_BUILD_SHA = builtins.substring 0 7 (inputs.self.rev or inputs.self.dirtyRev or "unknown");
          # Keep SQLite and reqwest's AWS-LC provider bundled as in Cargo builds.
          dontCargoUseSystemLibs = true;
          nativeBuildInputs = [pkgs.pkg-config pkgs.cmake];
          dontUseCmakeConfigure = true;
          buildInputs = [pkgs.openssl];
          nativeCheckInputs = [pkgs.jq];
          meta.mainProgram = "memi";
        };

        devShells.default = pkgs.mkShell {
          packages = [
            rustToolchain
            pkgs.pkg-config
            pkgs.openssl
            pkgs.jq
          ];

          shellHook = ''
            export PS1="(dev:rust) $PS1"
          '';
        };
      };
    };
}
