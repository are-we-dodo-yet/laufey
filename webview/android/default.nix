{
  lib,
  stdenvNoCC,
  androidenv,
  cmake,
  ninja,
  jdk17_headless,
  zip,
  unzip,
  fetchurl,
  rustPlatform,
  writeShellApplication,
  coreutils,
  gnugrep,
  craneLib,
  cargoSrc,
}:
let
  platformVersion = "36";
  buildToolsVersion = "36.1.0";
  ndkVersion = "29.0.14206865";
  minSdk = 30;
  rustTargets = {
    "arm64-v8a" = "aarch64-linux-android";
    "x86_64" = "x86_64-linux-android";
  };
  abis = builtins.attrNames rustTargets;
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
  ndkBin = "${ndkRoot}/toolchains/llvm/prebuilt/linux-x86_64/bin";
  buildTools = "${sdkRoot}/build-tools/${buildToolsVersion}";
  androidJar = "${sdkRoot}/platforms/android-${platformVersion}/android.jar";

  installSharedObject = ''
    install_shared_object() {
      ${ndkBin}/llvm-strip --strip-unneeded "$1"
      if ${ndkBin}/llvm-readelf -lW "$1" | awk '$1 == "LOAD" && $NF != "0x4000" { bad = 1 } END { exit !bad }'; then
        echo "$1: LOAD segments are not 16 KiB aligned" >&2
        exit 1
      fi
      install -Dm644 "$1" "$2"
    }
  '';

  maven =
    {
      path,
      hash,
      dex ? true,
      repository ? "https://dl.google.com/android/maven2",
    }:
    {
      inherit dex;
      src = fetchurl {
        url = "${repository}/${path}";
        inherit hash;
      };
    };

  androidx = [
    (maven {
      path = "androidx/webkit/webkit/1.18.0/webkit-1.18.0.aar";
      hash = "sha256-8VoL19UfS7jf/dOiz1gp+afemtS6JoL6hdYZAyBQWB8=";
    })
    (maven {
      path = "androidx/core/core/1.1.0/core-1.1.0.aar";
      hash = "sha256-dsfPvllv48CaaYO/HInoiSmcCKyaO1LOUYKgiNBWZH4=";
    })
    (maven {
      path = "androidx/annotation/annotation/1.1.0/annotation-1.1.0.jar";
      hash = "sha256-041j7bMPFGeBjVCq8F+KaS3qizE5KgSb+pkbFZrVtpI=";
    })
    (maven {
      path = "androidx/annotation/annotation-experimental/1.3.0/annotation-experimental-1.3.0.aar";
      hash = "sha256-q/0pyFVuW9AyWp92mrnp0VT/SlUVxHbN1aKoKFsbGdw=";
      dex = false;
    })
    (maven {
      path = "androidx/lifecycle/lifecycle-runtime/2.0.0/lifecycle-runtime-2.0.0.aar";
      hash = "sha256-5K/J5jYYP28+Dt8c9GEhpJL/0sZzB1uwf1XHqZ3UPPs=";
    })
    (maven {
      path = "androidx/lifecycle/lifecycle-common/2.0.0/lifecycle-common-2.0.0.jar";
      hash = "sha256-e616GIgErepvofNdXvmbcF8gvZPsrd5IR2D/hrU1/vw=";
    })
    (maven {
      path = "androidx/arch/core/core-common/2.0.0/core-common-2.0.0.jar";
      hash = "sha256-S4CzN3ebUm5ksO4MqeDfQ7gINE0UX46bHEKhNNrFetg=";
    })
    (maven {
      path = "androidx/versionedparcelable/versionedparcelable/1.1.0/versionedparcelable-1.1.0.aar";
      hash = "sha256-mh13FArCIreGa1BU7n0Vm8GACYftLUbdav3RRau3EME=";
    })
    (maven {
      path = "androidx/collection/collection/1.0.0/collection-1.0.0.jar";
      hash = "sha256-nI0Re1wrwSChzf64V+BbSVsWw2ATVwNypwj3gn46yfk=";
    })
    (maven {
      repository = "https://repo1.maven.org/maven2";
      path = "org/jspecify/jspecify/1.0.0/jspecify-1.0.0.jar";
      hash = "sha256-H61ua+dVd4Hk0zcp1Jrhzcj92m/kd7sMxozjUer9+6s=";
    })
  ];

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
      ${installSharedObject}
      for abi in ${lib.escapeShellArgs abis}; do
        install_shared_object "build/$abi/liblaufey_webview.so" "$out/lib/$abi/liblaufey_webview.so"
      done
      runHook postInstall
    '';
  };

  cargoTargetEnv = lib.listToAttrs (
    lib.concatMap (
      abi:
      let
        triple = rustTargets.${abi};
        lower = builtins.replaceStrings [ "-" ] [ "_" ] triple;
        upper = lib.toUpper lower;
      in
      [
        (lib.nameValuePair "CARGO_TARGET_${upper}_LINKER" "${ndkBin}/${triple}${toString minSdk}-clang")
        (lib.nameValuePair "CARGO_TARGET_${upper}_RUSTFLAGS" "-C link-arg=-Wl,-z,max-page-size=16384")
        (lib.nameValuePair "BINDGEN_EXTRA_CLANG_ARGS_${lower}" "--sysroot=${ndkRoot}/toolchains/llvm/prebuilt/linux-x86_64/sysroot")
      ]
    ) abis
  );

  mkRuntime =
    { pname, package }:
    let
      args = cargoTargetEnv // {
        inherit pname;
        version = "0.1.0";
        src = cargoSrc;
        strictDeps = true;
        nativeBuildInputs = [ rustPlatform.bindgenHook ];
        cargoExtraArgs = "--locked -p ${package} ${
          lib.concatMapStringsSep " " (abi: "--target ${rustTargets.${abi}}") abis
        }";
        doCheck = false;
      };
    in
    craneLib.buildPackage (
      args
      // {
        cargoArtifacts = craneLib.buildDepsOnly args;
        dontFixup = true;
        installPhaseCommand = ''
          ${installSharedObject}
          ${lib.concatMapStringsSep "\n" (
            abi:
            ''install_shared_object target/${rustTargets.${abi}}/release/lib${package}.so "$out/lib/${abi}/lib${package}.so"''
          ) abis}
        '';
      }
    );

  helloRuntime = mkRuntime {
    pname = "android-hello-runtime";
    package = "android_hello";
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
        unzip
      ];

      dontConfigure = true;
      dontFixup = true;

      buildPhase = ''
        runHook preBuild
        shopt -s nullglob
        mkdir -p deps compiled classes gen
        classpath=()
        dex_inputs=()
        compile_only=()
        extra_packages=()
        add_dependency() {
          local src=$1 dex=$2 jar=$1
          if [[ $src == *.aar ]]; then
            local dir="deps/$(basename "$src" .aar)"
            mkdir -p "$dir"
            unzip -q "$src" -d "$dir"
            jar="$dir/classes.jar"
            if [ -d "$dir/res" ] && [ -n "$(ls -A "$dir/res")" ]; then
              ${buildTools}/aapt2 compile --dir "$dir/res" -o "compiled/$(basename "$dir").zip"
              extra_packages+=("$(sed -n 's/.*package="\([^"]*\)".*/\1/p' "$dir/AndroidManifest.xml" | head -n1)")
            fi
          fi
          classpath+=("$jar")
          if [ "$dex" = 1 ]; then
            dex_inputs+=("$jar")
          else
            compile_only+=("$jar")
          fi
        }
        ${lib.concatMapStringsSep "\n" (
          dep: "add_dependency ${dep.src} ${if dep.dex then "1" else "0"}"
        ) androidx}

        ${buildTools}/aapt2 link \
          -o base.apk \
          -I ${androidJar} \
          --manifest ${manifest} \
          --min-sdk-version ${toString minSdk} \
          --target-sdk-version ${platformVersion} \
          --version-code ${toString versionCode} \
          --version-name ${versionName} \
          --auto-add-overlay \
          --java gen \
          --extra-packages "$(IFS=:; echo "''${extra_packages[*]}")" \
          compiled/*.zip

        find host gen -name '*.java' -print0 | sort -z \
          | xargs -0 javac -Xlint:all,-classfile -Werror -source 8 -target 8 \
            -bootclasspath ${androidJar}:${buildTools}/core-lambda-stubs.jar \
            -cp "$(IFS=:; echo "''${classpath[*]}")" \
            -d classes
        mapfile -d "" class_files < <(find classes -name '*.class' -print0 | sort -z)
        ${buildTools}/d8 --release --min-api ${toString minSdk} \
          --lib ${androidJar} \
          $(for jar in "''${compile_only[@]}"; do printf -- '--classpath %s ' "$jar"; done) \
          --output . \
          "''${class_files[@]}" "''${dex_inputs[@]}"
        ${buildTools}/dexdump classes.dex >dex.txt
        for class in 'Landroidx/webkit/WebViewCompat;' 'Landroidx/core/R$drawable;'; do
          grep -qF "$class" dex.txt || { echo "classes.dex lacks $class" >&2; exit 1; }
        done
        if grep -q 'Lkotlin/' dex.txt; then
          echo "classes.dex references Kotlin" >&2
          exit 1
        fi
        ${buildTools}/aapt2 dump resources base.apk | grep -qE ' drawable/notification_bg$' \
          || { echo "androidx.core resources were not merged" >&2; exit 1; }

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
    helloRuntime
    mkApk
    smokeApk
    e2e
    ;
}
