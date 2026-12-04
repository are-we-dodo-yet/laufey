{
  lib,
  stdenvNoCC,
  androidenv,
  cmake,
  ninja,
  jdk17_headless,
  zip,
  writeShellApplication,
  coreutils,
  gnugrep,
}:
let
  platformVersion = "36";
  buildToolsVersion = "36.1.0";
  ndkVersion = "29.0.14206865";
  minSdk = 30;
  abis = [
    "arm64-v8a"
    "x86_64"
  ];
  emulatorImages = [
    "${platformVersion}:google_apis"
    "${platformVersion}:google_apis_ps16k"
    "${toString minSdk}:google_apis"
  ];

  buildComposition = androidenv.composeAndroidPackages {
    platformVersions = [ platformVersion ];
    buildToolsVersions = [ buildToolsVersion ];
    includeNDK = true;
    ndkVersions = [ ndkVersion ];
    includeEmulator = false;
  };

  testComposition = androidenv.composeAndroidPackages {
    platformVersions = [
      (toString minSdk)
      platformVersion
    ];
    buildToolsVersions = [ buildToolsVersion ];
    includeEmulator = true;
    includeSystemImages = true;
    systemImageTypes = [
      "google_apis"
      "google_apis_ps16k"
    ];
    abiVersions = [ "x86_64" ];
  };

  sdkRoot = "${buildComposition.androidsdk}/libexec/android-sdk";
  ndkRoot = "${buildComposition.ndk-bundle}/libexec/android-sdk/ndk-bundle";
  buildTools = "${sdkRoot}/build-tools/${buildToolsVersion}";
  androidJar = "${sdkRoot}/platforms/android-${platformVersion}/android.jar";

  native = stdenvNoCC.mkDerivation {
    pname = "laufey-webview-android";
    version = "0.1.0";

    src = lib.fileset.toSource {
      root = ../..;
      fileset = lib.fileset.unions [
        ../CMakeLists.txt
        ../src
        ../../capi/include
      ];
    };

    nativeBuildInputs = [
      cmake
      ninja
    ];

    dontConfigure = true;
    dontFixup = true;

    buildPhase = ''
      runHook preBuild
      for abi in ${lib.escapeShellArgs abis}; do
        cmake -G Ninja \
          -DCMAKE_BUILD_TYPE=Release \
          -DCMAKE_TOOLCHAIN_FILE=${ndkRoot}/build/cmake/android.toolchain.cmake \
          -DANDROID_ABI="$abi" \
          -DANDROID_PLATFORM=android-${toString minSdk} \
          -B "build/$abi" \
          -S webview
        ninja -C "build/$abi"
      done
      runHook postBuild
    '';

    installPhase = ''
      runHook preInstall
      for abi in ${lib.escapeShellArgs abis}; do
        lib="build/$abi/liblaufey_webview.so"
        ${ndkRoot}/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-strip --strip-unneeded "$lib"
        if ${ndkRoot}/toolchains/llvm/prebuilt/linux-x86_64/bin/llvm-readelf -lW "$lib" \
          | awk '$1 == "LOAD" && $NF != "0x4000" { bad = 1 } END { exit !bad }'; then
          echo "$lib: LOAD segments are not 16 KiB aligned" >&2
          exit 1
        fi
        install -Dm644 "$lib" "$out/lib/$abi/liblaufey_webview.so"
      done
      runHook postInstall
    '';
  };

  mkApk =
    {
      name,
      manifest,
      natives ? [ native ],
      versionCode ? 1,
      versionName ? "0.1.0",
    }:
    stdenvNoCC.mkDerivation {
      inherit name;

      src = lib.fileset.toSource {
        root = ./.;
        fileset = lib.fileset.unions [
          ./host
          ./test-key.p12
          manifest
        ];
      };

      nativeBuildInputs = [
        jdk17_headless
        zip
      ];

      dontConfigure = true;
      dontFixup = true;

      buildPhase = ''
        runHook preBuild
        ${buildTools}/aapt2 link \
          -o base.apk \
          -I ${androidJar} \
          --manifest ${manifest} \
          --min-sdk-version ${toString minSdk} \
          --target-sdk-version ${platformVersion} \
          --version-code ${toString versionCode} \
          --version-name ${versionName}

        mkdir classes
        find host -name '*.java' -print0 | sort -z \
          | xargs -0 javac -Xlint:all -Werror -source 8 -target 8 -bootclasspath ${androidJar} -d classes
        find classes -name '*.class' -print0 | sort -z \
          | xargs -0 ${buildTools}/d8 --release --min-api ${toString minSdk} --lib ${androidJar} --output .

        ${lib.concatMapStringsSep "\n" (n: "cp -r --no-preserve=mode ${n}/lib .") natives}
        find classes.dex lib -exec touch -h -d @"$SOURCE_DATE_EPOCH" {} +
        zip -X -D -0 -r base.apk lib
        zip -X -D base.apk classes.dex

        ${buildTools}/zipalign -P 16 -f 4 base.apk aligned.apk
        ${buildTools}/apksigner sign \
          --ks test-key.p12 \
          --ks-pass pass:laufey-test \
          --ks-key-alias laufey \
          --min-sdk-version ${toString minSdk} \
          --out ${name}.apk \
          aligned.apk
        ${buildTools}/apksigner verify --min-sdk-version ${toString minSdk} ${name}.apk
        ${buildTools}/zipalign -c -P 16 4 ${name}.apk
        runHook postBuild
      '';

      installPhase = ''
        runHook preInstall
        install -Dm644 ${name}.apk $out/${name}.apk
        runHook postInstall
      '';
    };

  smokeApk = mkApk {
    name = "laufey-android-smoke";
    manifest = ./smoke/AndroidManifest.xml;
  };

  e2e = writeShellApplication {
    name = "laufey-android-e2e";
    runtimeInputs = [
      coreutils
      gnugrep
    ];
    text = ''
      sdk=${testComposition.androidsdk}/libexec/android-sdk
      avdmanager=${testComposition.androidsdk}/bin/avdmanager
      apk=${smokeApk}/laufey-android-smoke.apk
      package=dev.laufey.smoke
      activity=dev.laufey.android.LauncherActivity
      images="''${LAUFEY_ANDROID_IMAGES:-${lib.concatStringsSep " " emulatorImages}}"

      work=$(mktemp -d -t laufey-android-e2e.XXXXXX)
      export ANDROID_SDK_ROOT="$sdk" ANDROID_HOME="$sdk"
      export ANDROID_USER_HOME="$work/user" ANDROID_EMULATOR_HOME="$work/user" ANDROID_AVD_HOME="$work/avd"
      export ANDROID_ADB_SERVER_PORT="''${ANDROID_ADB_SERVER_PORT:-5139}"
      port="''${LAUFEY_EMULATOR_PORT:-5582}"
      serial="emulator-$port"
      emu_pid=""
      emu_log=""

      adb() { "$sdk/platform-tools/adb" -s "$serial" "$@"; }

      stop_emulator() {
        if [ -n "$emu_pid" ]; then
          adb emu kill >/dev/null 2>&1 || true
          for _ in $(seq 30); do
            kill -0 "$emu_pid" 2>/dev/null || break
            sleep 1
          done
          kill "$emu_pid" 2>/dev/null || true
          wait "$emu_pid" 2>/dev/null || true
          emu_pid=""
        fi
      }

      cleanup() {
        status=$?
        stop_emulator
        "$sdk/platform-tools/adb" kill-server >/dev/null 2>&1 || true
        if [ "$status" -ne 0 ] && [ -n "$emu_log" ] && [ -f "$emu_log" ]; then
          tail -n 40 "$emu_log" >&2
        fi
        rm -rf "$work"
        exit "$status"
      }
      trap cleanup EXIT

      fail() {
        echo "FAIL: $*" >&2
        adb logcat -d -s laufey:V AndroidRuntime:E >&2 || true
        exit 1
      }

      smoke() {
        local api=$1 tag=$2
        local name="laufey-$api-$tag"
        emu_log="$work/$name.log"
        echo no | "$avdmanager" create avd --force -n "$name" \
          -k "system-images;android-$api;$tag;x86_64" -p "$ANDROID_AVD_HOME/$name.avd" >/dev/null
        "$sdk/emulator/emulator" -avd "$name" -port "$port" \
          -no-window -no-audio -no-boot-anim -no-snapshot -gpu swiftshader_indirect \
          >"$emu_log" 2>&1 &
        emu_pid=$!

        local deadline=$((SECONDS + ''${LAUFEY_BOOT_TIMEOUT:-300}))
        until [ "$(adb shell getprop sys.boot_completed 2>/dev/null | tr -d '\r')" = 1 ]; do
          kill -0 "$emu_pid" 2>/dev/null || fail "$name: emulator exited during boot"
          [ "$SECONDS" -lt "$deadline" ] || fail "$name: emulator did not boot"
          sleep 2
        done
        local release page webview
        release=$(adb shell getprop ro.build.version.release | tr -d '\r')
        page=$(adb shell getconf PAGE_SIZE | tr -d '\r')
        webview=$(adb shell dumpsys webviewupdate | grep -m1 'Current WebView package' | tr -d '\r')
        echo "$name: android $release, page size $page, ''${webview#*: }"

        adb install -r "$apk" >/dev/null
        adb logcat -c
        adb shell am start -W -n "$package/$activity" >/dev/null

        deadline=$((SECONDS + 60))
        until adb logcat -d -s laufey:I | grep -q 'page finished laufey-smoke'; do
          [ "$SECONDS" -lt "$deadline" ] || fail "$name: page never finished loading"
          sleep 1
        done
        local log
        log=$(adb logcat -d -s laufey:I)
        grep -q 'JNI_OnLoad api ' <<<"$log" || fail "$name: JNI_OnLoad did not run"
        grep -q 'native api ' <<<"$log" || fail "$name: native call did not return"
        if [ -n "''${LAUFEY_E2E_SCREENSHOT_DIR:-}" ]; then
          adb exec-out screencap -p >"$LAUFEY_E2E_SCREENSHOT_DIR/$name.png"
        fi
        echo "PASS $name"
        stop_emulator
      }

      mkdir -p "$ANDROID_USER_HOME" "$ANDROID_AVD_HOME"
      for spec in $images; do
        smoke "''${spec%%:*}" "''${spec#*:}"
      done
    '';
  };
in
{
  inherit
    buildComposition
    testComposition
    native
    mkApk
    smokeApk
    e2e
    ;
}
