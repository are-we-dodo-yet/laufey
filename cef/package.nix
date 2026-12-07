{
  lib,
  stdenv,
  fetchurl,
  cmake,
  ninja,
  pkg-config,
  patchelf,
  apple-sdk_15,
  gtk3,
  libxi,
  alsa-lib,
  at-spi2-core,
  cairo,
  cups,
  dbus,
  expat,
  glib,
  libayatana-appindicator,
  libdrm,
  libgbm,
  libglvnd,
  libxkbcommon,
  nspr,
  nss,
  pango,
  systemd,
  libx11,
  libxcb,
  libxcomposite,
  libxdamage,
  libxext,
  libxfixes,
  libxrandr,
}:
let
  inherit (stdenv.hostPlatform) isLinux isDarwin;
  inherit (lib) optionals optionalString;
  pin = import ./pin.nix;
  cefTargets = {
    x86_64-linux = {
      arch = "linux64";
      project = "x86_64";
    };
    aarch64-linux = {
      arch = "linuxarm64";
      project = "arm64";
    };
    x86_64-darwin = {
      arch = "macosx64";
      project = "x86_64";
    };
    aarch64-darwin = {
      arch = "macosarm64";
      project = "arm64";
    };
  };
  cefTarget = cefTargets.${stdenv.hostPlatform.system};
  cef = fetchurl {
    url = "https://cef-builds.spotifycdn.com/cef_binary_${
      lib.replaceStrings [ "+" ] [ "%2B" ] pin.fullVersion
    }_${cefTarget.arch}_minimal.tar.bz2";
    hash = pin.hashes.${cefTarget.arch};
  };
  runtimeLibraries = [
    alsa-lib
    at-spi2-core
    cairo
    cups
    dbus
    expat
    glib
    gtk3
    libayatana-appindicator
    libdrm
    libgbm
    libglvnd
    libxkbcommon
    nspr
    nss
    pango
    stdenv.cc.cc.lib
    systemd
    libx11
    libxcb
    libxcomposite
    libxdamage
    libxext
    libxfixes
    libxi
    libxrandr
  ];
in
stdenv.mkDerivation (finalAttrs: {
  pname = "laufey-cef";
  version = (lib.importTOML ../capi/Cargo.toml).package.version;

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
  ++ optionals isLinux [
    pkg-config
    patchelf
  ];
  buildInputs =
    optionals isLinux [
      gtk3
      libxi
    ]
    ++ optionals isDarwin [ apple-sdk_15 ];

  dontUseCmakeConfigure = true;
  dontPatchELF = true;
  dontStrip = isLinux;

  buildPhase = ''
    runHook preBuild
    mkdir cef-src
    tar xf ${cef} --strip-components=1 -C cef-src
    cmake -G Ninja -B cef-build -S cef-src \
      -DCMAKE_BUILD_TYPE=Release -DPROJECT_ARCH=${cefTarget.project} -DUSE_SANDBOX=OFF
    ninja -C cef-build libcef_dll_wrapper
    mkdir -p cef-root/libcef_dll_wrapper
    cp -r cef-src/include cef-src/cmake cef-src/Release ${lib.optionalString isLinux "cef-src/Resources"} cef-root/
    cp cef-build/libcef_dll_wrapper/libcef_dll_wrapper.a cef-root/libcef_dll_wrapper/
    cmake -G Ninja -B cef/build -S cef \
      -DCMAKE_BUILD_TYPE=Release -DCEF_ROOT=$PWD/cef-root -DPROJECT_ARCH=${cefTarget.project} \
      ${lib.optionalString isLinux "-DCMAKE_EXE_LINKER_FLAGS=-Wl,--allow-shlib-undefined"}
    ninja -C cef/build
    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall
  ''
  + optionalString isDarwin ''
    mkdir -p $out/Applications
    cp -r cef/build/Release/laufey.app $out/Applications/
  ''
  + optionalString isLinux ''
    mkdir -p $out
    cp -r cef/build/Release/. $out/
    strip --strip-unneeded $out/libcef.so $out/laufey
    rpath=${lib.makeLibraryPath runtimeLibraries}
    interpreter=$(< $NIX_CC/nix-support/dynamic-linker)
    patchelf --set-rpath "\$ORIGIN:$rpath" $out/laufey
    while IFS= read -r -d "" object; do
      if [[ $object == $out/laufey ]] || ! isELF "$object"; then continue; fi
      if current=$(patchelf --print-interpreter "$object" 2>/dev/null) &&
        [[ $current != ${builtins.storeDir}/* ]]; then
        patchelf --set-interpreter "$interpreter" "$object"
      fi
      patchelf --add-rpath "\$ORIGIN:$rpath" "$object"
    done < <(find $out -type f -print0)
  ''
  + ''
    runHook postInstall
  '';

  meta.platforms = builtins.attrNames cefTargets;
})
