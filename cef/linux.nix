{
  lib,
  stdenv,
  fetchurl,
  cmake,
  ninja,
  pkg-config,
  patchelf,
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
  src,
  version,
}:
let
  pin = import ./pin.nix;
  cefTarget =
    {
      x86_64-linux = {
        arch = "linux64";
        project = "x86_64";
      };
      aarch64-linux = {
        arch = "linuxarm64";
        project = "arm64";
      };
    }
    .${stdenv.hostPlatform.system};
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
  inherit version src;

  nativeBuildInputs = [
    cmake
    ninja
    pkg-config
    patchelf
  ];
  buildInputs = [
    gtk3
    libxi
  ];

  dontUseCmakeConfigure = true;
  dontPatchELF = true;
  dontStrip = true;

  buildPhase = ''
    runHook preBuild
    mkdir cef-src
    tar xf ${cef} --strip-components=1 -C cef-src
    cmake -G Ninja -B cef-build -S cef-src \
      -DCMAKE_BUILD_TYPE=Release -DPROJECT_ARCH=${cefTarget.project} -DUSE_SANDBOX=OFF
    ninja -C cef-build libcef_dll_wrapper
    mkdir -p cef-root/libcef_dll_wrapper
    cp -r cef-src/include cef-src/cmake cef-src/Release cef-src/Resources cef-root/
    cp cef-build/libcef_dll_wrapper/libcef_dll_wrapper.a cef-root/libcef_dll_wrapper/
    cmake -G Ninja -B cef/build -S cef \
      -DCMAKE_BUILD_TYPE=Release -DCEF_ROOT=$PWD/cef-root -DPROJECT_ARCH=${cefTarget.project} \
      -DCMAKE_EXE_LINKER_FLAGS=-Wl,--allow-shlib-undefined
    ninja -C cef/build
    runHook postBuild
  '';

  installPhase = ''
    runHook preInstall
    mkdir -p $out
    cp -r cef/build/Release/. $out/
    strip --strip-unneeded $out/libcef.so $out/laufey
    rpath=${lib.makeLibraryPath runtimeLibraries}
    patchelf --set-rpath "\$ORIGIN:$rpath" $out/laufey
    for object in libcef.so libEGL.so libGLESv2.so libvk_swiftshader.so; do
      patchelf --add-rpath "\$ORIGIN:$rpath" $out/$object
    done
    runHook postInstall
  '';

  meta.platforms = [
    "x86_64-linux"
    "aarch64-linux"
  ];
})
