#!/usr/bin/env bash
set -euo pipefail

SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
ROOT_DIR="$(cd "${SCRIPT_DIR}/.." && pwd)"
RUST_DIR="${ROOT_DIR}/rust"
ANDROID_DIR="${ROOT_DIR}/android"
JNILIBS_DIR="${ANDROID_DIR}/app/src/main/jniLibs"
DIST_DIR="${ROOT_DIR}/dist"

BUILD_TYPE="${BUILD_TYPE:-release}"
ANDROID_API="${ANDROID_API:-26}"
TARGETS="${ANDROID_TARGETS:-aarch64-linux-android x86_64-linux-android}"

SDK_DIR="${ANDROID_HOME:-${ANDROID_SDK_ROOT:-$HOME/Android/Sdk}}"
if [[ ! -d "${SDK_DIR}" ]]; then
    echo "Android SDK nicht gefunden. Bitte ANDROID_HOME setzen." >&2
    exit 1
fi
export ANDROID_HOME="${SDK_DIR}"
export ANDROID_SDK_ROOT="${SDK_DIR}"

NDK_DIR="${ANDROID_NDK_HOME:-${ANDROID_NDK_ROOT:-}}"
if [[ -z "${NDK_DIR}" && -d "${SDK_DIR}/ndk" ]]; then
    NDK_DIR="$(find "${SDK_DIR}/ndk" -mindepth 1 -maxdepth 1 -type d | sort -V | tail -n 1)"
fi
if [[ -z "${NDK_DIR}" || ! -d "${NDK_DIR}" ]]; then
    echo "Android NDK nicht gefunden. Bitte ANDROID_NDK_HOME setzen." >&2
    exit 1
fi

TOOLCHAIN_BIN=""
for host_tag in linux-x86_64 darwin-arm64 darwin-x86_64; do
    if [[ -d "${NDK_DIR}/toolchains/llvm/prebuilt/${host_tag}/bin" ]]; then
        TOOLCHAIN_BIN="${NDK_DIR}/toolchains/llvm/prebuilt/${host_tag}/bin"
        break
    fi
done
if [[ -z "${TOOLCHAIN_BIN}" ]]; then
    echo "NDK-LLVM-Toolchain unter ${NDK_DIR} nicht gefunden." >&2
    exit 1
fi

if [[ -z "${JAVA_HOME:-}" ]]; then
    for candidate in /usr/lib/jvm/java-17-openjdk /usr/lib/jvm/java-21-openjdk /usr/lib/jvm/temurin-17-jdk; do
        if [[ -d "${candidate}" ]]; then
            export JAVA_HOME="${candidate}"
            break
        fi
    done
fi

echo "SDK:       ${SDK_DIR}"
echo "NDK:       ${NDK_DIR}"
echo "Toolchain: ${TOOLCHAIN_BIN}"
echo "Targets:   ${TARGETS}"

rm -rf "${JNILIBS_DIR}"
mkdir -p "${JNILIBS_DIR}" "${DIST_DIR}"

ar_bin="${TOOLCHAIN_BIN}/llvm-ar"
ranlib_bin="${TOOLCHAIN_BIN}/llvm-ranlib"

profile_flag="--release"
profile_dir="release"
if [[ "${BUILD_TYPE}" == "debug" ]]; then
    profile_flag=""
    profile_dir="debug"
fi

declare -a CARGO_ENV_VARS=()
declare -a CARGO_TARGET_ARGS=()
declare -a TARGET_ABI_PAIRS=()

for target in ${TARGETS}; do
    case "${target}" in
        aarch64-linux-android)
            abi="arm64-v8a"
            clang_triple="aarch64-linux-android${ANDROID_API}"
            env_upper="AARCH64_LINUX_ANDROID"
            env_lower="aarch64_linux_android"
            ;;
        x86_64-linux-android)
            abi="x86_64"
            clang_triple="x86_64-linux-android${ANDROID_API}"
            env_upper="X86_64_LINUX_ANDROID"
            env_lower="x86_64_linux_android"
            ;;
        *)
            echo "Unbekanntes Android-Target: ${target}" >&2
            exit 1
            ;;
    esac

    cc_bin="${TOOLCHAIN_BIN}/${clang_triple}-clang"
    if [[ ! -x "${cc_bin}" ]]; then
        echo "Compiler nicht gefunden: ${cc_bin}" >&2
        exit 1
    fi

    CARGO_ENV_VARS+=(
        "CARGO_TARGET_${env_upper}_LINKER=${cc_bin}"
        "CC_${env_lower}=${cc_bin}"
        "AR_${env_lower}=${ar_bin}"
        "RANLIB_${env_lower}=${ranlib_bin}"
    )
    CARGO_TARGET_ARGS+=(--target "${target}")
    TARGET_ABI_PAIRS+=("${target}:${abi}")
done

echo "Kompiliere libquorum_remote.so parallel (${TARGETS}) …"
cargo_cmd=(
    cargo build
    --locked
    --manifest-path "${RUST_DIR}/Cargo.toml"
    --lib
    "${CARGO_TARGET_ARGS[@]}"
)
if [[ -n "${profile_flag}" ]]; then
    cargo_cmd+=("${profile_flag}")
fi
env "${CARGO_ENV_VARS[@]}" "${cargo_cmd[@]}"

rust_target_dir="${CARGO_TARGET_DIR:-${RUST_DIR}/target}"
for pair in "${TARGET_ABI_PAIRS[@]}"; do
    target="${pair%%:*}"
    abi="${pair##*:}"
    mkdir -p "${JNILIBS_DIR}/${abi}"
    cp "${rust_target_dir}/${target}/${profile_dir}/libquorum_remote.so" \
       "${JNILIBS_DIR}/${abi}/libquorum_remote.so"
done

gradle_task="assembleRelease"
apk_source="${ANDROID_DIR}/app/build/outputs/apk/release/app-release.apk"
if [[ "${BUILD_TYPE}" == "debug" ]]; then
    gradle_task="assembleDebug"
    apk_source="${ANDROID_DIR}/app/build/outputs/apk/debug/app-debug.apk"
fi

declare -a gradle_args=(--parallel --build-cache)
if [[ "${CI:-false}" == "true" || "${GRADLE_NO_DAEMON:-0}" == "1" ]]; then
    gradle_args+=(--no-daemon)
fi

echo "Baue Android-APK (${gradle_task}) …"
(
    cd "${ANDROID_DIR}"
    chmod +x ./gradlew
    ./gradlew "${gradle_args[@]}" "${gradle_task}"
)

cp "${apk_source}" "${DIST_DIR}/Quorum-Remote-android.apk"
echo "APK fertig: ${DIST_DIR}/Quorum-Remote-android.apk"
