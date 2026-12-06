#!/usr/bin/env bash
set -Eeuo pipefail

REPO_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")/.." && pwd -P)"
DEFAULT_INPUT="/home/apexuday/Desktop/APEXON/apexon-0.1-amd64.iso"
DEFAULT_OUTPUT="/home/apexuday/Desktop/APEXON/apexon-0.1-final.iso"
INPUT_ISO="${1:-${APEXON_INPUT_ISO:-$DEFAULT_INPUT}}"
OUTPUT_ISO="${2:-${APEXON_OUTPUT_ISO:-$DEFAULT_OUTPUT}}"
SOURCE_INITRD="/casper/initrd.gz"
SOURCE_INITRD_FILE="${APEXON_SOURCE_INITRD:-/home/apexuday/Desktop/APEXON/source-disk/casper/initrd}"

usage() {
    cat <<EOF
Usage: $0 [input.iso [output.iso]]

Defaults:
  input:  $DEFAULT_INPUT
  output: $DEFAULT_OUTPUT

By default, the canonical source initrd is source-disk/casper/initrd when it
exists; otherwise /casper/initrd.gz is extracted from the input ISO. The patched
initrd is written to both /casper/initrd and /casper/initrd.gz because GRUB boots
the latter in the current image.
EOF
}

if [[ "${1:-}" == "-h" || "${1:-}" == "--help" ]]; then
    usage
    exit 0
fi

for tool in xorriso unmkinitramfs cpio gzip ldd readelf awk python3 dpkg-architecture; do
    command -v "$tool" >/dev/null || { echo "Required command not found: $tool" >&2; exit 1; }
done

[[ -f "$INPUT_ISO" ]] || { echo "Input ISO not found: $INPUT_ISO" >&2; exit 1; }
[[ -d "$REPO_DIR/branding/plymouth" ]] || { echo "Missing branding/plymouth directory" >&2; exit 1; }

PLYMOUTH_FILE="$REPO_DIR/branding/plymouth/apexon.plymouth"
PLYMOUTH_SCRIPT="$REPO_DIR/branding/plymouth/apexon.script"
grep -Eq '^ModuleName=script$' "$PLYMOUTH_FILE" || {
    echo "apexon.plymouth must set ModuleName=script" >&2
    exit 1
}
grep -Fq 'ImageDir=/usr/share/plymouth/themes/apexon' "$PLYMOUTH_FILE" || {
    echo "apexon.plymouth ImageDir must use /usr/share/plymouth/themes/apexon" >&2
    exit 1
}
python3 - "$REPO_DIR/branding/plymouth" "$REPO_DIR/branding" "$PLYMOUTH_SCRIPT" <<'PY'
import pathlib
import re
import sys

asset_dirs = [pathlib.Path(sys.argv[1]), pathlib.Path(sys.argv[2])]
script = pathlib.Path(sys.argv[3]).read_text()
missing = [name for name in re.findall(r'Image\("([^"/]+)"\)', script)
           if not any((directory / name).is_file() for directory in asset_dirs)]
if missing:
    raise SystemExit("Missing/case-mismatched Plymouth assets: " + ", ".join(missing))
PY

INPUT_ISO="$(realpath -- "$INPUT_ISO")"
OUTPUT_DIR="$(dirname -- "$OUTPUT_ISO")"
mkdir -p -- "$OUTPUT_DIR"
OUTPUT_ISO="$(realpath -m -- "$OUTPUT_ISO")"

# xorriso writes a new image before the final atomic rename. Refuse early if
# there is not enough room for that temporary image and the extracted initrd.
INPUT_BYTES="$(stat -c '%s' "$INPUT_ISO")"
AVAILABLE_KB="$(df -Pk -- "$OUTPUT_DIR" | awk 'END {print $4}')"
REQUIRED_KB=$((INPUT_BYTES / 1024 + 1024 * 1024))
if (( AVAILABLE_KB < REQUIRED_KB )); then
    echo "Not enough free space beside output: need about $((REQUIRED_KB / 1024)) MiB, have $((AVAILABLE_KB / 1024)) MiB" >&2
    exit 1
fi

WORK_DIR="$(mktemp -d "${TMPDIR:-/tmp}/apexon-initrd-patch.XXXXXX")"
TEMP_ISO="$(mktemp "${OUTPUT_ISO}.tmp.XXXXXX")"
cleanup() {
    rm -rf -- "$WORK_DIR"
    rm -f -- "$TEMP_ISO"
}
trap cleanup EXIT INT TERM

mkdir -p "$WORK_DIR/extracted"
if [[ -f "$SOURCE_INITRD_FILE" ]]; then
    cp -- "$SOURCE_INITRD_FILE" "$WORK_DIR/initrd.input"
    echo "Using canonical initrd source: $SOURCE_INITRD_FILE"
else
    xorriso -osirrox on -indev "$INPUT_ISO" \
        -extract "$SOURCE_INITRD" "$WORK_DIR/initrd.input" \
        >/dev/null
    echo "Using initrd extracted from input ISO: $SOURCE_INITRD"
fi

unmkinitramfs "$WORK_DIR/initrd.input" "$WORK_DIR/extracted"
for segment in early early2 main; do
    [[ -d "$WORK_DIR/extracted/$segment" ]] || {
        echo "Expected initrd segment is missing: $segment" >&2
        exit 1
    }
done

MAIN="$WORK_DIR/extracted/main"
THEMES="$MAIN/usr/share/plymouth/themes"
PLUGIN_DIR="$MAIN/usr/lib/$(dpkg-architecture -qDEB_HOST_MULTIARCH 2>/dev/null || gcc -print-multiarch)/plymouth"
mkdir -p "$PLUGIN_DIR" "$THEMES/apexon"

# Install all source theme files and remove stale Ubuntu themes/assets that
# could otherwise be selected as a fallback.
cp -a "$REPO_DIR/branding/plymouth/." "$THEMES/apexon/"
# Install the small app icon as the boot mark. Do not use the legacy wordmark.
install -m 0644 "$REPO_DIR/branding/apexon-center.png" "$THEMES/apexon/apexon-center.png"
rm -f "$THEMES/apexon/apexon-logo.png"
rm -rf -- "$THEMES/bgrt" "$THEMES/spinner" "$THEMES/ubuntu-logo"
find "$MAIN/usr/share/plymouth" -type f -name 'ubuntu-logo.png' -delete
ln -sfn /usr/share/plymouth/themes/apexon/apexon.plymouth \
    "$MAIN/usr/share/plymouth/themes/default.plymouth"

mkdir -p "$MAIN/etc/plymouth"
cat > "$MAIN/etc/plymouth/plymouthd.conf" <<'EOF'
[Daemon]
Theme=apexon
ShowDelay=0
EOF

# Ubuntu Live initrds commonly omit the script renderer. Add the host plugin,
# then use ldd's complete transitive dependency list. Existing initrd libraries
# are kept (same SONAME ABI); only missing paths are copied in.
HOST_SCRIPT=""
while IFS= read -r candidate; do
    if [[ -f "$candidate" ]]; then HOST_SCRIPT="$candidate"; break; fi
done < <(find /usr/lib -type f -path '*/plymouth/script.so' -print 2>/dev/null | sort)
[[ -n "$HOST_SCRIPT" ]] || { echo "Could not find host Plymouth script.so under /usr/lib" >&2; exit 1; }

cp -a "$HOST_SCRIPT" "$PLUGIN_DIR/script.so"
LDD_OUTPUT="$(ldd "$PLUGIN_DIR/script.so" 2>&1)" || {
    printf '%s\n' "$LDD_OUTPUT" >&2
    echo "ldd failed for injected script.so" >&2
    exit 1
}
if grep -q 'not found' <<<"$LDD_OUTPUT"; then
    printf '%s\n' "$LDD_OUTPUT" >&2
    echo "Host script.so already has unresolved dependencies" >&2
    exit 1
fi

while IFS= read -r library; do
    [[ -f "$library" ]] || continue
    target="$MAIN$library"
    if [[ ! -e "$target" ]]; then
        install -D -m 0644 "$library" "$target"
        chmod --reference="$library" "$target"
        echo "Added initrd dependency: $library"
    fi
done < <(awk '/=> \// {print $3} /^\// {print $1}' <<<"$LDD_OUTPUT" | sort -u)

# Fail if any direct or transitive ELF dependency resolved by ldd is absent
# from the initrd itself. ldd uses the host loader, so also check every path
# it resolves against the extracted initrd root to prevent host-only success.
python3 - "$MAIN" "$PLUGIN_DIR/script.so" <<'PY'
import pathlib
import subprocess
import sys

root = pathlib.Path(sys.argv[1])
plugin = pathlib.Path(sys.argv[2])
result = subprocess.run(["ldd", str(plugin)], text=True,
                        stdout=subprocess.PIPE, stderr=subprocess.STDOUT)
if result.returncode:
    raise SystemExit(result.stdout)
missing = []
for line in result.stdout.splitlines():
    if "not found" in line:
        missing.append(line.strip())
        continue
    if "=>" in line:
        path = line.split("=>", 1)[1].split("(", 1)[0].strip()
    else:
        path = line.strip().split(" ", 1)[0]
    if path.startswith("/") and not (root / path.lstrip("/")).exists():
        missing.append(f"{path} (not present in initrd)")
if missing:
    raise SystemExit("Missing script.so dependencies: " + "; ".join(missing))
print("Verified script.so direct and transitive dependencies with ldd.")
PY

# Recreate the three initramfs segments in their original layout: early and
# early2 are uncompressed newc cpio archives; main is gzip-compressed newc.
REPACKED="$WORK_DIR/initrd.patched"
: > "$REPACKED"
for segment in early early2; do
    (
        cd "$WORK_DIR/extracted/$segment"
        find . -print0 | LC_ALL=C sort -z | \
            cpio --null --create --format=newc --owner=0:0 --reproducible --quiet
    ) >> "$REPACKED"
done
(
    cd "$MAIN"
    find . -print0 | LC_ALL=C sort -z | \
        cpio --null --create --format=newc --owner=0:0 --reproducible --quiet
) | gzip -9n >> "$REPACKED"

# Keep the booted path and the alternate initrd path identical. Replaying the
# boot catalog preserves BIOS/UEFI boot records in the ISO.
xorriso -indev "$INPUT_ISO" -outdev "$TEMP_ISO" -boot_image any replay \
    -map "$REPACKED" /casper/initrd \
    -map "$REPACKED" /casper/initrd.gz \
    -commit >/dev/null

chmod --reference="$INPUT_ISO" "$TEMP_ISO"
mv -f -- "$TEMP_ISO" "$OUTPUT_ISO"
trap - EXIT INT TERM
rm -rf -- "$WORK_DIR"
echo "Patched ISO written to: $OUTPUT_ISO"
