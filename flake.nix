{
  description = "laufey";

  inputs = {
    nixpkgs.url = "github:NixOS/nixpkgs/nixpkgs-unstable";
    flake-utils.url = "github:numtide/flake-utils";
    rust-overlay = {
      url = "github:oxalica/rust-overlay";
      inputs.nixpkgs.follows = "nixpkgs";
    };
  };

  outputs = { self, nixpkgs, flake-utils, rust-overlay }:
    nixpkgs.lib.recursiveUpdate
    (flake-utils.lib.eachSystem [ "x86_64-linux" "aarch64-linux" ] (system:
      let
        pkgs = nixpkgs.legacyPackages.${system};
        cef = pkgs.callPackage ./cef/linux.nix {
          src = ./.;
          version = (builtins.fromTOML (builtins.readFile ./capi/Cargo.toml)).package.version;
        };
      in {
        packages = {
          inherit cef;
          default = cef;
        };
      }
    ))
    (flake-utils.lib.eachSystem [ "x86_64-darwin" "aarch64-darwin" ] (system:
      let
        overlays = [ (import rust-overlay) ];
        pkgs = import nixpkgs {
          inherit system overlays;
        };

        rustToolchain = pkgs.rust-bin.stable.latest.default;

        helloRuntime = pkgs.rustPlatform.buildRustPackage {
          pname = "hello_runtime";
          version = "0.1.0";
          src = ./.;
          cargoLock.lockFile = ./Cargo.lock;
          buildAndTestSubdir = "examples/hello";
          nativeBuildInputs = [ rustToolchain pkgs.llvmPackages.libclang ];
          LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
          buildPhase = ''
            cargo build --release -p hello_runtime
          '';
          installPhase = ''
            mkdir -p $out/lib
            cp target/release/libhello_runtime.dylib $out/lib/
          '';
          doCheck = false;
        };

        presentationRuntime = pkgs.rustPlatform.buildRustPackage {
          pname = "presentation_runtime";
          version = "0.1.0";
          src = ./.;
          cargoLock.lockFile = ./Cargo.lock;
          buildAndTestSubdir = "examples/presentation";
          nativeBuildInputs = [ rustToolchain pkgs.llvmPackages.libclang ];
          LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";
          buildPhase = ''
            cargo build --release -p presentation_runtime
          '';
          installPhase = ''
            mkdir -p $out/lib
            cp target/release/libpresentation_runtime.dylib $out/lib/
          '';
          doCheck = false;
        };

        # Import sub-flakes
        laufeyInclude = ./capi/include;

        cefFlake = import ./cef/flake.nix;
        cefOutputs = cefFlake.outputs { self = cefFlake; inherit nixpkgs flake-utils; inherit laufeyInclude; };
        cefApp = cefOutputs.packages.${system}.default;

        webviewFlake = import ./webview/flake.nix;
        webviewOutputs = webviewFlake.outputs { self = webviewFlake; inherit nixpkgs flake-utils; inherit laufeyInclude; };
        webviewApp = webviewOutputs.packages.${system}.default;

      in {
        packages = {
          hello = helloRuntime;

          cef = cefApp;
          webview = webviewApp;

          cef-hello = pkgs.stdenv.mkDerivation {
            pname = "laufey-cef-hello";
            version = "0.1.0";
            dontUnpack = true;
            installPhase = ''
              mkdir -p $out/bin $out/lib $out/Applications
              cp -R ${cefApp}/Applications/laufey.app $out/Applications/
              cp ${helloRuntime}/lib/libhello_runtime.dylib $out/lib/
              cat > $out/bin/laufey-cef-hello <<'EOF'
#!/bin/bash
SCRIPT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
exec "$SCRIPT_DIR/Applications/laufey.app/Contents/MacOS/laufey" --runtime "$SCRIPT_DIR/lib/libhello_runtime.dylib" "$@"
EOF
              chmod +x $out/bin/laufey-cef-hello
            '';
          };

          webview-hello = pkgs.stdenv.mkDerivation {
            pname = "laufey-webview-hello";
            version = "0.1.0";
            dontUnpack = true;
            installPhase = ''
              mkdir -p $out/bin $out/lib $out/Applications
              cp -R ${webviewApp}/Applications/laufey_webview.app $out/Applications/
              cp ${helloRuntime}/lib/libhello_runtime.dylib $out/lib/
              cat > $out/bin/laufey-webview-hello <<'EOF'
#!/bin/bash
SCRIPT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
exec "$SCRIPT_DIR/Applications/laufey_webview.app/Contents/MacOS/laufey_webview" --runtime "$SCRIPT_DIR/lib/libhello_runtime.dylib" "$@"
EOF
              chmod +x $out/bin/laufey-webview-hello
            '';
          };

          cef-presentation = pkgs.stdenv.mkDerivation {
            pname = "laufey-cef-presentation";
            version = "0.1.0";
            dontUnpack = true;
            installPhase = ''
              mkdir -p $out/bin $out/lib $out/Applications
              cp -R ${cefApp}/Applications/laufey.app $out/Applications/
              cp ${presentationRuntime}/lib/libpresentation_runtime.dylib $out/lib/
              cat > $out/bin/laufey-cef-presentation <<'EOF'
#!/bin/bash
SCRIPT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
exec "$SCRIPT_DIR/Applications/laufey.app/Contents/MacOS/laufey" --runtime "$SCRIPT_DIR/lib/libpresentation_runtime.dylib" "$@"
EOF
              chmod +x $out/bin/laufey-cef-presentation
            '';
          };

          webview-presentation = pkgs.stdenv.mkDerivation {
            pname = "laufey-webview-presentation";
            version = "0.1.0";
            dontUnpack = true;
            installPhase = ''
              mkdir -p $out/bin $out/lib $out/Applications
              cp -R ${webviewApp}/Applications/laufey_webview.app $out/Applications/
              cp ${presentationRuntime}/lib/libpresentation_runtime.dylib $out/lib/
              cat > $out/bin/laufey-webview-presentation <<'EOF'
#!/bin/bash
SCRIPT_DIR="$(cd "$(dirname "$0")/.." && pwd)"
exec "$SCRIPT_DIR/Applications/laufey_webview.app/Contents/MacOS/laufey_webview" --runtime "$SCRIPT_DIR/lib/libpresentation_runtime.dylib" "$@"
EOF
              chmod +x $out/bin/laufey-webview-presentation
            '';
          };

          default = helloRuntime;
        };

        devShells.default = pkgs.mkShell {
          buildInputs = [
            rustToolchain
            pkgs.libiconv
            pkgs.cmake
            pkgs.ninja
            pkgs.llvmPackages.libclang
          ] ++ (with pkgs.darwin.apple_sdk.frameworks; [ Cocoa WebKit ]);

          LIBCLANG_PATH = "${pkgs.llvmPackages.libclang.lib}/lib";

          shellHook = ''
            echo "laufey dev shell"
            echo "nix build .#cef-hello"
          '';
        };
      }
    ));
}
