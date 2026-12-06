#!/bin/bash
set -e

echo "=== [1/6] Installing APEXON Rust Binaries ==="
# Always build from the checked-out sources so edits to `apexon fetch` are
# included in the image instead of copying an older release binary.
cargo build --release --manifest-path ./cli/Cargo.toml
cargo build --release --manifest-path ./control-center/Cargo.toml
cargo build --release --manifest-path ./daemon/Cargo.toml
cp ./cli/target/release/apexon /usr/local/bin/
cp ./control-center/target/release/apexon-center /usr/local/bin/
cp ./daemon/target/release/apexon-healthd /usr/local/bin/
chmod +x /usr/local/bin/apexon /usr/local/bin/apexon-center /usr/local/bin/apexon-healthd

echo "=== [2/6] Enabling Systemd Daemon & App Launcher ==="
cp ./configs/apexon-healthd.service /etc/systemd/system/
systemctl enable apexon-healthd.service

mkdir -p /usr/share/icons/hicolor/128x128/apps
install -m 0644 ./branding/apexon-center.png /usr/share/icons/hicolor/128x128/apps/apexon-center.png
gtk-update-icon-cache -f /usr/share/icons/hicolor || true
cp ./configs/apexon-center.desktop /usr/share/applications/
update-desktop-database /usr/share/applications || true

echo "=== [3/6] Installing Boot Splash (Plymouth) & GRUB Branding ==="
THEME_DIR="/usr/share/plymouth/themes/apexon"
mkdir -p "$THEME_DIR"
cp ./branding/plymouth/* "$THEME_DIR/"
# Use the cropped APEXON Center artwork as the small boot mark; never use the
# old oversized wordmark asset as a Plymouth overlay.
install -m 0644 ./branding/apexon-center.png "$THEME_DIR/apexon-center.png"
rm -f "$THEME_DIR/apexon-logo.png"
update-alternatives --install /usr/share/plymouth/themes/default.plymouth default.plymouth \
    "$THEME_DIR/apexon.plymouth" 200
update-alternatives --set default.plymouth "$THEME_DIR/apexon.plymouth"

cp ./branding/grub/apexon-grub.cfg /etc/default/grub
update-initramfs -u

echo "=== [4/6] Applying Kernel sysctl Performance Tuning ==="
cp ./configs/99-apexon-perf.conf /etc/sysctl.d/

echo "=== [5/7] Applying Desktop UI, Wallpaper & GSchema Overrides ==="
install -m 0644 ./branding/plymouth/default_wallpaper.jpg \
    /usr/share/backgrounds/apexon-default-wallpaper.jpg
cp ./configs/99_apexon.gschema.override /usr/share/glib-2.0/schemas/
glib-compile-schemas /usr/share/glib-2.0/schemas/

mkdir -p /etc/skel/.config/gtk-3.0 /etc/skel/.config/gtk-4.0
cp ./configs/apexon-gtk.css /etc/skel/.config/gtk-3.0/gtk.css
cp ./configs/apexon-gtk.css /etc/skel/.config/gtk-4.0/gtk.css

echo "=== [6/7] Installing APEXON Fastfetch Branding ==="
mkdir -p /usr/share/apexon /etc/skel/.config/fastfetch
install -m 0644 ./configs/fastfetch/apexon-logo.txt /usr/share/apexon/apexon-logo.txt
install -m 0644 ./configs/fastfetch/config.jsonc /etc/skel/.config/fastfetch/config.jsonc

echo "=== [7/7] Installing Dev Packages & Stripping Bloat ==="
apt update && apt install -y npm yaru-theme-gtk yaru-theme-icon fastfetch
systemctl disable apport.service whoopsie.service || true

echo "=== APEXON OS Bake Complete! ==="
