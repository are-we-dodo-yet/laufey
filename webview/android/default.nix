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
  gnused,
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
    "33:google_apis"
    "31:google_apis"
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
      "31"
      "33"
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
        ../../backend-common/include
        ../../backend-common/src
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

  nativeE2eRuntime = mkRuntime {
    pname = "android-native-e2e-runtime";
    package = "native_e2e_runtime";
  };

  mkApk =
    {
      name,
      manifest,
      res ? null,
      natives,
      debug ? false,
      versionCode ? 1,
      versionName ? "0.1.0",
    }:
    stdenvNoCC.mkDerivation {
      inherit name;

      src = lib.fileset.toSource {
        root = ../..;
        fileset = lib.fileset.unions (
          [
            ./host
            ./test-key.p12
            manifest
          ]
          ++ lib.optional (res != null) res
        );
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

        ${lib.optionalString (res != null) ''
          ${buildTools}/aapt2 compile --dir ${lib.removePrefix "${toString ../..}/" (toString res)} -o compiled/app.zip
        ''}
        ${buildTools}/aapt2 link \
          -o base.apk \
          -I ${androidJar} \
          --manifest ${lib.removePrefix "${toString ../..}/" (toString manifest)} \
          --min-sdk-version ${toString minSdk} \
          --target-sdk-version ${platformVersion} \
          --version-code ${toString versionCode} \
          --version-name ${versionName} \
          ${lib.optionalString debug "--debug-mode"} \
          --auto-add-overlay \
          --java gen \
          --extra-packages "$(IFS=:; echo "''${extra_packages[*]}")" \
          compiled/*.zip

        find webview/android/host gen -name '*.java' -print0 | sort -z \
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
        for class in 'Landroidx/webkit/WebViewCompat;' 'Landroidx/core/R$drawable;' 'Ldev/laufey/android/LaufeyHost;'; do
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
          --ks webview/android/test-key.p12 \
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

  helloApk = mkApk {
    name = "laufey-android-hello";
    manifest = ../../examples/android_hello/AndroidManifest.xml;
    res = ../../examples/android_hello/res;
    natives = [
      native
      helloRuntime
    ];
    debug = true;
  };

  nativeE2eApk = mkApk {
    name = "laufey-android-native-e2e";
    manifest = ../../examples/native_e2e/android/AndroidManifest.xml;
    natives = [
      native
      nativeE2eRuntime
    ];
    debug = true;
  };

  e2e = writeShellApplication {
    name = "laufey-android-e2e";
    runtimeInputs = [
      coreutils
      gnugrep
      gnused
    ];
    text = ''
      sdk=${testComposition.androidsdk}/libexec/android-sdk
      avdmanager=${testComposition.androidsdk}/bin/avdmanager
      apk=${helloApk}/laufey-android-hello.apk
      package=dev.laufey.hello
      battery_apk=${nativeE2eApk}/laufey-android-native-e2e.apk
      battery_package=dev.laufey.e2e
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

      app_log() { adb logcat -d -s laufey-runtime:I laufey:V laufey-web:I AndroidRuntime:E; }

      current=""

      fail() {
        echo "FAIL: $*" >&2
        app_log >&2 || true
        if [ -n "''${LAUFEY_E2E_LOGCAT_DIR:-}" ] && [ -n "$current" ]; then
          adb logcat -d >"$LAUFEY_E2E_LOGCAT_DIR/$current.logcat" 2>&1 || true
        fi
        exit 1
      }

      wait_log() {
        local pattern=$1 seconds=$2
        local deadline=$((SECONDS + seconds))
        until app_log | grep -qE "$pattern"; do
          [ "$SECONDS" -lt "$deadline" ] || return 1
          sleep 1
        done
      }

      notification_posted() {
        adb shell dumpsys notification --noredact | grep -q "pkg=$package"
      }

      boot() {
        local name=$1 api=$2 tag=$3
        current=$name
        emu_log="$work/$name.log"
        echo no | "$avdmanager" create avd --force -n "$name" \
          -k "system-images;android-$api;$tag;x86_64" -p "$ANDROID_AVD_HOME/$name.avd" >/dev/null
        "$sdk/emulator/emulator" -avd "$name" -port "$port" \
          -no-window -no-audio -no-boot-anim -no-snapshot -gpu swiftshader_indirect \
          -memory "''${LAUFEY_EMULATOR_MEMORY:-4096}" \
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
        set_rotation 0
      }

      set_rotation() {
        if ! adb shell wm user-rotation lock "$1" >/dev/null 2>&1; then
          adb shell settings put system accelerometer_rotation 0
          adb shell settings put system user_rotation "$1"
        fi
      }

      no_crash() {
        local name=$1 app=$2 crash
        crash=$(adb logcat -d -b crash | grep -E "Process: $app,|>>> $app <<<" | head -n1 || true)
        [ -z "$crash" ] || fail "$name: $app crashed: $crash"
        crash=$(adb logcat -d | grep -E "ANR in $app" | head -n1 || true)
        [ -z "$crash" ] || fail "$name: $crash"
      }

      hello() {
        local name=$1 api=$2

        adb install -r "$apk" >/dev/null
        local prompt=0
        if [ "$api" -ge 33 ]; then
          if [ "''${LAUFEY_E2E_PROMPT:-0}" = 1 ]; then
            prompt=1
          else
            adb shell pm grant "$package" android.permission.POST_NOTIFICATIONS
          fi
        fi
        adb shell am wait-for-broadcast-idle >/dev/null 2>&1 || true
        adb logcat -c
        adb shell am start -W -n "$package/$activity" >/dev/null

        if [ "$prompt" = 1 ]; then
          deadline=$((SECONDS + 60))
          until adb shell dumpsys window | grep -q GrantPermissionsActivity; do
            [ "$SECONDS" -lt "$deadline" ] || fail "$name: no permission prompt"
            sleep 1
          done
          adb shell input keyevent KEYCODE_BACK
          wait_log '\[hello\] OVERALL' 60 || fail "$name: no result after dismissing the prompt"
          app_log | grep -q '\[hello\] notification permission' || fail "$name: no permission result"
          app_log | grep -q '\[hello\] OVERALL PASS' || fail "$name: self-test"
          echo "$name: prompt dismissed -> $(app_log | grep -o 'notification permission [A-Za-z]*' | head -n1)"
          adb shell input keyevent KEYCODE_BACK
          wait_log '\[hello\] close requested' 30 || fail "$name: back did not request close"
          echo "PASS $name (permission prompt)"
          return
        fi
        wait_log '\[hello\] OVERALL|WebView lacks|notification Shown' 120 || fail "$name: runtime never reported"
        if app_log | grep -q 'WebView lacks'; then
          local missing permission
          missing=$(app_log | grep -o 'WebView lacks.*' | head -n1)
          wait_log '\[hello\] initial notification permission' 30 || fail "$name: no permission query result"
          permission=$(app_log | grep -o 'initial notification permission [A-Za-z]*' | head -n1)
          adb shell input keyevent KEYCODE_BACK
          wait_log '\[hello\] close requested' 30 || fail "$name: back did not request close"
          deadline=$((SECONDS + 20))
          while adb shell pidof "$package" >/dev/null 2>&1; do
            [ "$SECONDS" -lt "$deadline" ] || fail "$name: process still alive after the last window closed"
            sleep 1
          done
          no_crash "$name" "$package"
          echo "PASS $name (update page: $missing; $permission; back, close and quit ok)"
          return
        fi
        if app_log | grep -q 'notification Shown'; then
          notification_posted || fail "$name: notification not posted"
        fi
        wait_log '\[hello\] OVERALL' 60 || fail "$name: self-test did not finish"
        local log
        log=$(app_log)
        grep -q '\[hello\] bridge PASS' <<<"$log" || fail "$name: bridge"
        grep -q '\[hello\] execute_js PASS' <<<"$log" || fail "$name: execute_js"
        grep -q '\[hello\] notification closed' <<<"$log" || fail "$name: notification"
        grep -q '\[hello\] OVERALL PASS' <<<"$log" || fail "$name: self-test"
        echo "$name: $(grep -o 'bridge PASS.*' <<<"$log" | head -n1)"
        wait_log '\[hello\] notification Closed\(Closed\)' 30 || fail "$name: close() did not deliver Closed(Closed)"
        if [ -n "''${LAUFEY_E2E_SCREENSHOT_DIR:-}" ]; then
          adb exec-out screencap -p >"$LAUFEY_E2E_SCREENSHOT_DIR/$name.png"
        fi

        if adb root >/dev/null 2>&1; then
          adb wait-for-device
          local renderer
          renderer=$(adb shell ps -A -o PID,NAME | grep sandboxed_process | head -n1 | tr -s ' ' | sed 's/^ //' | cut -d' ' -f1)
          [ -n "$renderer" ] || fail "$name: no WebView renderer process"
          adb shell kill -9 "$renderer"
          wait_log 'renderer of window [0-9]+ gone' 30 || fail "$name: renderer death not handled"
          deadline=$((SECONDS + 60))
          until [ "$(app_log | grep -c '\[hello\] bridge PASS')" -ge 2 ]; do
            [ "$SECONDS" -lt "$deadline" ] || fail "$name: window did not reload after renderer death"
            sleep 1
          done
          deadline=$((SECONDS + 60))
          until [ "$(app_log | grep -c '\[hello\] notification Shown')" -ge 2 ]; do
            [ "$SECONDS" -lt "$deadline" ] || fail "$name: no second notification after reload"
            sleep 1
          done
          local notification
          notification=$(app_log | grep -o '\[hello\] notification id [0-9]*' | tail -n1 | grep -o '[0-9]*$')
          adb shell am start -n "$package/$activity" --ei dev.laufey.notification "$notification" >/dev/null
          wait_log '\[hello\] notification Clicked' 30 || fail "$name: notification click not delivered"
          wait_log '\[hello\] notification Closed\(Dismissed\)' 30 || fail "$name: click did not close the notification"
        fi

        adb shell input keyevent KEYCODE_BACK
        wait_log '\[hello\] close requested' 30 || fail "$name: back did not request close"
        deadline=$((SECONDS + 20))
        while adb shell pidof "$package" >/dev/null 2>&1; do
          [ "$SECONDS" -lt "$deadline" ] || fail "$name: process still alive after the last window closed"
          sleep 1
        done
        no_crash "$name" "$package"
        echo "PASS $name"
      }

      battery_log() { adb logcat -d -s laufey-runtime:I | grep -o '\[e2e\] .*' || true; }

      window_listed() { adb shell dumpsys activity activities | grep -qF "label=\"$1\""; }

      package_tasks() { adb shell dumpsys activity recents | grep -cE "Recent #[0-9]+: Task\{.* type=standard .*A=[0-9]+:''${battery_package}[ }]" || true; }

      driver_failures=0

      driver_check() {
        local name=$1 ok=$2 label=$3
        if [ "$ok" = 1 ]; then
          echo "$name: [driver] PASS $label"
        else
          echo "$name: [driver] FAIL $label"
          driver_failures=$((driver_failures + 1))
        fi
      }

      notification_bounds() {
        local text=$1 bounds=""
        adb shell cmd statusbar expand-notifications
        for _ in $(seq 10); do
          sleep 1
          adb shell uiautomator dump /data/local/tmp/ui.xml >/dev/null 2>&1 || continue
          bounds=$(adb shell cat /data/local/tmp/ui.xml | tr '>' '\n' | grep -F "text=\"$text\"" \
            | sed -n 's/.*bounds="\[\([0-9]*\),\([0-9]*\)\]\[\([0-9]*\),\([0-9]*\)\]".*/\1 \2 \3 \4/p' | head -n1)
          [ -z "$bounds" ] || break
        done
        echo "$bounds"
      }

      tap_notification() {
        local name=$1 text=$2 bounds
        bounds=$(notification_bounds "$text")
        if [ -z "$bounds" ]; then
          driver_check "$name" 0 "notification is in the shade"
          adb shell cmd statusbar collapse
          return
        fi
        read -r x1 y1 x2 y2 <<<"$bounds"
        adb shell input tap $(((x1 + x2) / 2)) $(((y1 + y2) / 2))
        driver_check "$name" 1 "notification is in the shade"
      }

      swipe_notification() {
        local name=$1 text=$2 bounds
        bounds=$(notification_bounds "$text")
        if [ -z "$bounds" ]; then
          driver_check "$name" 0 "notification to swipe is in the shade"
          adb shell cmd statusbar collapse
          return
        fi
        read -r x1 y1 x2 y2 <<<"$bounds"
        adb shell input swipe $((x1 + 10)) $(((y1 + y2) / 2)) $((x2 + 200)) $(((y1 + y2) / 2)) 250
        sleep 1
        adb shell cmd statusbar collapse
        driver_check "$name" 1 "notification to swipe is in the shade"
      }

      display_rotation() { adb shell dumpsys window displays | grep -oE 'mRotation=[0-9]+' | head -n1 | grep -oE '[0-9]+$' || true; }

      rotate_to() {
        local name=$1 want=$2 ok=0
        set_rotation "$want"
        for _ in $(seq 20); do
          if [ "$(display_rotation)" = "$want" ]; then
            ok=1
            break
          fi
          sleep 0.5
        done
        driver_check "$name" "$ok" "the display reports rotation $want"
      }

      driver_step() {
        local name=$1 step=$2 ok
        case "$step" in
          title)
            ok=0
            window_listed laufey-e2e-title && ok=1
            driver_check "$name" "$ok" "the task carries the window title"
            ;;
          tap) tap_notification "$name" "laufey e2e tap" ;;
          swipe) swipe_notification "$name" "laufey e2e swipe" ;;
          two-windows)
            ok=0
            window_listed native-e2e-second && [ "$(package_tasks)" = 2 ] && ok=1
            driver_check "$name" "$ok" "each window is its own task in Recents"
            ;;
          second-hidden)
            ok=0
            ! window_listed native-e2e-second && [ "$(package_tasks)" = 1 ] && ok=1
            driver_check "$name" "$ok" "a hidden window leaves Recents"
            ;;
          rotate)
            ok=0
            for _ in $(seq 20); do
              if adb shell dumpsys activity activities | grep -E 'mResumedActivity|topResumedActivity' | grep -qF "$battery_package/"; then
                ok=1
                break
              fi
              sleep 0.5
            done
            driver_check "$name" "$ok" "the window is in front before rotating"
            rotate_to "$name" 1
            ;;
          rotate-back) rotate_to "$name" 0 ;;
          back) adb shell input keyevent KEYCODE_BACK ;;
          *) driver_check "$name" 0 "known step $step" ;;
        esac
      }

      battery() {
        local name=$1 api=$2
        current=$name
        driver_failures=0
        adb install -r "$battery_apk" >/dev/null
        if [ "$api" -ge 33 ]; then
          adb shell pm grant "$battery_package" android.permission.POST_NOTIFICATIONS
        fi
        adb shell am wait-for-broadcast-idle >/dev/null 2>&1 || true
        adb logcat -c
        adb shell am start -W -n "$battery_package/$activity" --esa dev.laufey.env LAUFEY_E2E_DRIVER=1 >/dev/null
        local handled=" " step
        local deadline=$((SECONDS + 300))
        until battery_log | grep -q 'OVERALL'; do
          [ "$SECONDS" -lt "$deadline" ] || fail "$name: battery did not finish"
          for step in $(battery_log | sed -n 's/^\[e2e\] WAIT \([a-z-]*\).*/\1/p'); do
            case "$handled" in *" $step "*) continue ;; esac
            handled="$handled$step "
            driver_step "$name" "$step"
            adb shell run-as "$battery_package" touch "files/e2e-ack-$step"
          done
          sleep 1
        done
        local log pass na failures
        log=$(battery_log)
        pass=$(grep -c '^\[e2e\] PASS' <<<"$log" || true)
        na=$(grep -c '^\[e2e\] N/A' <<<"$log" || true)
        failures=$(grep '^\[e2e\] FAIL' <<<"$log" || true)
        if [ -n "$failures" ]; then
          while IFS= read -r line; do echo "$name: $line"; done <<<"$failures"
        fi
        deadline=$((SECONDS + 20))
        while adb shell pidof "$battery_package" >/dev/null 2>&1; do
          [ "$SECONDS" -lt "$deadline" ] || fail "$name: battery process still alive after quit"
          sleep 1
        done
        no_crash "$name" "$battery_package"
        [ -z "$failures" ] || fail "$name: battery assertions failed"
        grep -q '^\[e2e\] OVERALL PASS' <<<"$log" || fail "$name: battery did not pass"
        [ "$driver_failures" = 0 ] || fail "$name: driver checks failed"
        echo "PASS $name battery ($pass pass, $na n/a, steps:$handled)"
      }

      mkdir -p "$ANDROID_USER_HOME" "$ANDROID_AVD_HOME"
      for spec in $images; do
        api=''${spec%%:*}
        tag=''${spec#*:}
        name="laufey-$api-$tag"
        boot "$name" "$api" "$tag"
        if [ "''${LAUFEY_E2E_HELLO:-1}" = 1 ]; then
          hello "$name" "$api"
        fi
        if [ "''${LAUFEY_E2E_PROMPT:-0}" != 1 ]; then
          battery "$name" "$api"
        fi
        stop_emulator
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
    nativeE2eRuntime
    nativeE2eApk
    mkApk
    helloApk
    e2e
    ;
}
