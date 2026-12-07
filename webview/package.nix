{
  lib,
  stdenv,
  cmake,
  ninja,
  pkg-config,
  darwin,
  apple-sdk_15,
  webkitgtk_4_1,
  gtk3,
  glib,
}:
let
  inherit (stdenv.hostPlatform) isLinux isDarwin;
  inherit (lib) optionals optionalString;
in
stdenv.mkDerivation {
  pname = "laufey-webview";
  version = "0.1.0";

  src = lib.fileset.toSource {
    root = ../.;
    fileset = lib.fileset.unions [
      ./.
      ../backend-common
      ../capi/include
    ];
  };

  nativeBuildInputs = [
    cmake
    ninja
  ]
  ++ optionals isLinux [ pkg-config ]
  ++ optionals isDarwin [ darwin.sigtool ];

  buildInputs =
    optionals isDarwin [ apple-sdk_15 ]
    ++ optionals isLinux [
      webkitgtk_4_1
      gtk3
      glib
    ];

  dontConfigure = true;

  buildPhase = ''
    runHook preBuild
    cmake -G Ninja \
      -DCMAKE_BUILD_TYPE=Release \
      -B build \
      -S webview
    ninja -C build
    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall
    mkdir -p $out/bin
  ''
  + optionalString isDarwin ''
    mkdir -p $out/Applications
    cp -r build/laufey_webview.app $out/Applications/
    /usr/bin/codesign -s - --force --deep $out/Applications/laufey_webview.app || true
    ln -s $out/Applications/laufey_webview.app/Contents/MacOS/laufey_webview $out/bin/laufey-webview
  ''
  + optionalString isLinux ''
    cp build/laufey_webview $out/bin/laufey-webview
  ''
  + ''
    runHook postInstall
  '';
}
