#!/bin/bash
set -e

THEME_DIR="/usr/share/plymouth/themes/apexon"
mkdir -p "$THEME_DIR"
cp ./branding/plymouth/* "$THEME_DIR/"

update-alternatives --install /usr/share/plymouth/themes/default.plymouth default.plymouth \
    "$THEME_DIR/apexon.plymouth" 200
update-alternatives --set default.plymouth "$THEME_DIR/apexon.plymouth"

sed -i 's/GRUB_CMDLINE_LINUX_DEFAULT=.*/GRUB_CMDLINE_LINUX_DEFAULT="quiet splash"/' /etc/default/grub || true
update-initramfs -u

echo "APEXON Boot Splash installed!"