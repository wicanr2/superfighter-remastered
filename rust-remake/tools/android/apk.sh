#!/usr/bin/env bash
# 在 sf-rust-android 映像內編 libsf_android.so 並組 APK（由 tools/android/build.sh apk 呼叫）。
# /project 唯讀、/work 可寫（workplace/rust-remake）、/orig 唯讀（原版 125 檔）。
# 不用 Gradle：aapt2 連結清單與 assets，zip 加入 lib/，zipalign 後以本機除錯金鑰簽章。
# 除錯金鑰在 /work/android/debug.keystore，第一次自動產生，不進 Git。
set -euo pipefail
kind="$1"
version="$(tr -d '[:space:]' < /project/rust-remake/VERSION)"
case "$kind" in
  test) abis="arm64-v8a x86_64"; bundle_original=1 ;;
  full-local) abis="arm64-v8a"; bundle_original=1 ;;
  engine) abis="arm64-v8a"; bundle_original=0 ;;
  *) echo "不認得的種類：$kind" >&2; exit 2 ;;
esac
# v.主.次.修訂-日期 → versionCode 主*10000+次*100+修訂。
code="$(echo "$version" | sed -E 's/^v\.([0-9]+)\.([0-9]+)\.([0-9]+)-[0-9]{8}$/\1 \2 \3/' | awk 'NF==3{print $1*10000+$2*100+$3}')"
test -n "$code" || { echo "版號格式不符：$version" >&2; exit 2; }
api=26
tc="$ANDROID_NDK_HOME/toolchains/llvm/prebuilt/linux-x86_64/bin"
out="/work/android/$version/$kind"
rm -rf "$out"
mkdir -p "$out/stage/assets"

for abi in $abis; do
  case "$abi" in
    arm64-v8a) target=aarch64-linux-android ;;
    x86_64) target=x86_64-linux-android ;;
  esac
  upper="$(echo "$target" | tr 'a-z-' 'A-Z_')"
  export "CARGO_TARGET_${upper}_LINKER=$tc/${target}${api}-clang"
  export "CC_${target//-/_}=$tc/${target}${api}-clang"
  export "AR_${target//-/_}=$tc/llvm-ar"
  cargo build --offline --locked --profile dist --target "$target" -p sf-android --lib
  mkdir -p "$out/stage/lib/$abi"
  cp "/work/target/$target/dist/libsf_android.so" "$out/stage/lib/$abi/"
  "$tc/llvm-readelf" -d "$out/stage/lib/$abi/libsf_android.so" | grep NEEDED > "$out/needed-$abi.txt"
done

cp /work/soundfont/FluidR3_GM.sf2 "$out/stage/assets/"
if [ "$bundle_original" = 1 ]; then
  mkdir -p "$out/stage/assets/original"
  cp -p /orig/* "$out/stage/assets/original/"
fi
sed -e "s/@VERSION_NAME@/$version/" -e "s/@VERSION_CODE@/$code/" \
  /project/rust-remake/crates/sf-android/AndroidManifest.xml > "$out/stage/AndroidManifest.xml"

aapt2 link -o "$out/unsigned.apk" --manifest "$out/stage/AndroidManifest.xml" \
  -I "$ANDROID_HOME/platforms/android-35/android.jar" --min-sdk-version "$api" --target-sdk-version 35 \
  -A "$out/stage/assets"
(cd "$out/stage" && zip -q -r "$out/unsigned.apk" lib)
zipalign -P 16 -f 4 "$out/unsigned.apk" "$out/aligned.apk"
ks=/work/android/debug.keystore
if [ ! -f "$ks" ]; then
  keytool -genkeypair -keystore "$ks" -storepass android -keypass android -alias androiddebugkey \
    -keyalg RSA -keysize 2048 -validity 10000 -dname "CN=Android Debug,O=Android,C=US" > /dev/null
fi
apk="$out/superfighter-$version-android-$kind.apk"
apksigner sign --ks "$ks" --ks-pass pass:android --key-pass pass:android --out "$apk" "$out/aligned.apk"
apksigner verify --print-certs "$apk" > "$out/verify.txt"
rm -f "$out/unsigned.apk" "$out/aligned.apk" "$apk.idsig"
rm -rf "$out/stage/assets"

python3 - "$out" "$apk" "$kind" "$version" "$code" $abis <<'EOF'
import hashlib, json, sys, zipfile, pathlib
out, apk, kind, version, code, *abis = sys.argv[1:]
def sha(p):
    h = hashlib.sha256()
    with open(p, 'rb') as f:
        for b in iter(lambda: f.read(1 << 20), b''):
            h.update(b)
    return h.hexdigest()
z = zipfile.ZipFile(apk)
names = z.namelist()
receipt = dict(
    version=version, version_code=int(code), kind=kind, abis=abis, apk=pathlib.Path(apk).name,
    apk_sha256=sha(apk), apk_bytes=pathlib.Path(apk).stat().st_size,
    libraries={a: dict(sha256=sha(f'{out}/stage/lib/{a}/libsf_android.so'),
                       bytes=pathlib.Path(f'{out}/stage/lib/{a}/libsf_android.so').stat().st_size,
                       needed=pathlib.Path(f'{out}/needed-{a}.txt').read_text().split('\n')[:-1]) for a in abis},
    original_files=sum(1 for n in names if n.startswith('assets/original/')),
    soundfont='assets/FluidR3_GM.sf2' in names,
    entries=len(names),
    signer=pathlib.Path(f'{out}/verify.txt').read_text().splitlines(),
)
pathlib.Path(f'{out}/receipt.json').write_text(json.dumps(receipt, ensure_ascii=False, indent=1) + '\n')
print(json.dumps({k: v for k, v in receipt.items() if k != 'signer'}, ensure_ascii=False, indent=1))
EOF
