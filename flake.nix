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
      flake.nixosModules.memi = { lib, pkgs, ... }: {
        imports = [ ./nix/module.nix ];
        services.memi.package = lib.mkDefault inputs.self.packages.${pkgs.stdenv.hostPlatform.system}.default;
      };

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
        ui = pkgs.buildNpmPackage {
          pname = "memi-ui";
          version = (builtins.fromJSON (builtins.readFile ./web/ui/package.json)).version;
          src = ./web/ui;
          nodejs = pkgs.nodejs_24;
          npmDepsHash = "sha256-aYeplisY7ZGcXhFNjVnwY2fKRgB5UUW9TDzUb5rrfOw=";
          installPhase = ''
            runHook preInstall
            mkdir -p "$out"
            cp -r dist "$out/dist"
            runHook postInstall
          '';
        };
        platform = pkgs.stdenv.hostPlatform;
        haveFull = (platform.isLinux && (platform.isx86_64 || platform.isAarch64)) || (platform.isDarwin && platform.isAarch64);
        vulkanBuild = [pkgs.vulkan-headers pkgs.vulkan-loader pkgs.spirv-headers];
        glslc = pkgs.lib.getBin pkgs.shaderc;
        memi = features: let
          local = builtins.elem "llama" features || vulkan;
          vulkan = builtins.elem "vulkan" features;
        in rustPlatform.buildRustPackage ({
          buildFeatures = features;
          checkFeatures = features;
          pname = "memi";
          version = (builtins.fromTOML (builtins.readFile ./Cargo.toml)).package.version;
          src = pkgs.lib.cleanSource ./.;
          # The build script embeds this prebuilt directory instead of running npm.
          MEMI_UI_DIST = "${ui}/dist";
          cargoLock = {
            lockFile = ./Cargo.lock;
            # Both crates come from the same git tree, including the llama.cpp submodule.
            outputHashes."llama-cpp-2-0.1.162" = "sha256-kIwdo7EOB7Vpo35CK8+9bWsHC6EgHj+7mZ7IuIjKhFE=";
          };
          MEMI_BUILD_SHA = inputs.self.shortRev or inputs.self.dirtyShortRev or "unknown";
          # Keep SQLite and reqwest's AWS-LC provider bundled as in Cargo builds.
          dontCargoUseSystemLibs = true;
          nativeBuildInputs = [pkgs.pkg-config pkgs.cmake pkgs.removeReferencesTo] ++ pkgs.lib.optional vulkan glslc;
          postFixup = ''
            remove-references-to -t ${rustToolchain} "$out/bin/memi"
          '';
          disallowedReferences = [rustToolchain];
          dontUseCmakeConfigure = true;
          buildInputs = [pkgs.openssl] ++ pkgs.lib.optionals vulkan vulkanBuild;
          # sqlite3: the store-copy rehearsal test runs the documented `sqlite3 .backup`.
          # ps: the lifecycle tests read a server's command line, on Linux from /proc.
          nativeCheckInputs = [pkgs.jq pkgs.sqlite] ++ pkgs.lib.optionals pkgs.stdenv.hostPlatform.isDarwin [pkgs.unixtools.ps];
          meta.mainProgram = "memi";
        } // pkgs.lib.optionalAttrs local {
          LIBCLANG_PATH = "${pkgs.lib.getLib pkgs.llvmPackages.libclang}/lib";
        } // pkgs.lib.optionalAttrs (local && platform.isx86_64) {
          # The binding also forwards this baseline and its CPU features to llama.cpp.
          RUSTFLAGS = "-C target-cpu=x86-64-v3";
        } // pkgs.lib.optionalAttrs vulkan {
          # Sandbox checks are CPU-only. Installed binaries use NixOS's usual driver lookup.
          preCheck = ''export VK_DRIVER_FILES=/dev/null'';
        });

      in {
        packages = {
          default = memi [];
          lua = memi ["lua"];
        } // pkgs.lib.optionalAttrs haveFull {
          full = memi ["lua" (if platform.isLinux then "vulkan" else "llama")];
        };

        checks = pkgs.lib.optionalAttrs pkgs.stdenv.hostPlatform.isLinux {
          memi-nixos = import ./nix/tests/memi.nix {
            inherit pkgs;
            module = inputs.self.nixosModules.memi;
            package = inputs.self.packages.${system}.default;
            fullPackage = inputs.self.packages.${system}.full or null;
          };
        };

        devShells.default = pkgs.mkShell {
          packages = [
            rustToolchain
            pkgs.pkg-config
            pkgs.openssl
            pkgs.jq
            pkgs.nodejs_24
            pkgs.sqlite
          ];

          shellHook = ''
            export PS1="(dev:rust) $PS1"
          '';
        };

        devShells.local = pkgs.mkShell {
          inputsFrom = [inputs.self.devShells.${system}.default];
          packages = [pkgs.cmake]
            ++ pkgs.lib.optionals platform.isLinux ([glslc] ++ vulkanBuild);
          LIBCLANG_PATH = "${pkgs.lib.getLib pkgs.llvmPackages.libclang}/lib";
        };
      };
    };
}
