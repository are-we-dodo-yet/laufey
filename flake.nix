{
  description = "laufey";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-parts = {
      url = "github:hercules-ci/flake-parts";
      inputs.nixpkgs-lib.follows = "nixpkgs";
    };
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
    crane.url = "github:ipetkov/crane";
  };

  outputs =
    inputs:
    inputs.flake-parts.lib.mkFlake { inherit inputs; } {
      systems = [
        "x86_64-linux"
        "aarch64-linux"
        "x86_64-darwin"
        "aarch64-darwin"
      ];
      perSystem =
        {
          config,
          system,
          pkgs,
          lib,
          ...
        }:
        let
          inherit (pkgs.stdenv.hostPlatform) isDarwin;

          rustToolchain = pkgs.rust-bin.stable.latest.default;
          craneLib = (inputs.crane.mkLib pkgs).overrideToolchain rustToolchain;

          runtimeArgs = {
            pname = "laufey-runtimes";
            version = "0.1.0";
            src = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [
                (craneLib.fileset.commonCargoSources ./.)
                ./capi/include
                ./examples/hello/icons
              ];
            };
            strictDeps = true;
            nativeBuildInputs = [ pkgs.rustPlatform.bindgenHook ];
            cargoExtraArgs = "--locked -p hello_runtime -p presentation_runtime";
            doCheck = false;
          };
          runtimeDeps = craneLib.buildDepsOnly runtimeArgs;
          runtime =
            pname:
            craneLib.buildPackage (
              runtimeArgs
              // {
                inherit pname;
                cargoArtifacts = runtimeDeps;
                cargoExtraArgs = "--locked -p ${pname}";
                installPhaseCommand = ''
                  mkdir -p $out/lib
                  cp target/release/lib${pname}${pkgs.stdenv.hostPlatform.extensions.sharedLibrary} $out/lib/
                '';
              }
            );
          helloRuntime = runtime "hello_runtime";
          presentationRuntime = runtime "presentation_runtime";

          cefExe =
            if isDarwin then
              "${config.packages.cef}/Applications/laufey.app/Contents/MacOS/laufey"
            else
              "${config.packages.cef}/laufey";
          webviewExe = "${config.packages.webview}/bin/laufey-webview";

          demo =
            name: exe: runtime:
            pkgs.runCommand "laufey-${name}-0.1.0"
              {
                nativeBuildInputs = [ pkgs.makeWrapper ];
                meta.mainProgram = "laufey-${name}";
              }
              ''
                makeWrapper ${exe} $out/bin/laufey-${name} \
                  --add-flags "--runtime ${runtime}/lib/lib${runtime.pname}${pkgs.stdenv.hostPlatform.extensions.sharedLibrary}"
              '';

          pkgsAndroid = import inputs.nixpkgs {
            inherit system;
            config = {
              allowUnfree = true;
              android_sdk.accept_license = true;
            };
          };
          android = pkgsAndroid.callPackage ./webview/android {
            craneLib = (inputs.crane.mkLib pkgs).overrideToolchain (
              pkgs.rust-bin.stable.latest.default.override {
                targets = [
                  "aarch64-linux-android"
                  "x86_64-linux-android"
                ];
              }
            );
            cargoSrc = lib.fileset.toSource {
              root = ./.;
              fileset = lib.fileset.unions [
                (craneLib.fileset.commonCargoSources ./.)
                ./capi/include
                ./examples/hello/icons
                ./examples/android_hello/src/index.html
              ];
            };
          };
          hasAndroid = system == "x86_64-linux";
        in
        {
          _module.args.pkgs = import inputs.nixpkgs {
            inherit system;
            overlays = [ inputs.rust-overlay.overlays.default ];
          };

          packages = {
            cef = pkgs.callPackage ./cef/package.nix { };
            webview = pkgs.callPackage ./webview/package.nix { };
            hello = helloRuntime;

            cef-hello = demo "cef-hello" cefExe helloRuntime;
            webview-hello = demo "webview-hello" webviewExe helloRuntime;
            cef-presentation = demo "cef-presentation" cefExe presentationRuntime;
            webview-presentation = demo "webview-presentation" webviewExe presentationRuntime;

            default = config.packages.cef;
          }
          // lib.optionalAttrs hasAndroid {
            webview-android = android.native;
            android-hello-runtime = android.helloRuntime;
            android-hello-apk = android.helloApk;
            android-native-e2e-apk = android.nativeE2eApk;
            android-e2e = android.e2e;
          };

          apps = lib.optionalAttrs hasAndroid {
            android-e2e = {
              type = "app";
              program = lib.getExe android.e2e;
            };
          };

          devShells.default = craneLib.devShell {
            inputsFrom = [
              config.packages.cef
              config.packages.webview
              helloRuntime
            ];

            shellHook = ''
              echo "laufey dev shell"
              echo "nix build .#cef-hello"
            '';
          };
        };
    };
}
