#!/bin/bash
# Builds the .deb package from an already compiled executable.
#
#   cargo build --release --locked -p gitatlas && packaging/deb.sh
set -euo pipefail
cd "$(dirname "$0")/.."

version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -1)
architecture=$(dpkg --print-architecture)
binary=${CARGO_TARGET_DIR:-target}/release/gitatlas
output=${CARGO_TARGET_DIR:-target}/debian
work=$(mktemp -d)
trap 'rm -rf "$work"' EXIT
root=$work/gitatlas

install -Dm755 "$binary" "$root/usr/bin/gitatlas"
install -Dm644 packaging/gitatlas.desktop "$root/usr/share/applications/gitatlas.desktop"
install -Dm644 crates/gitatlas/assets/icon.png "$root/usr/share/icons/hicolor/512x512/apps/gitatlas.png"
doc=$root/usr/share/doc/gitatlas
install -Dm644 packaging/copyright "$doc/copyright"
install -Dm644 LICENSE-MIT "$doc/LICENSE.mit"
install -Dm644 LICENSE-APACHE "$doc/LICENSE.apache"
install -Dm644 crates/gitatlas/assets/icons/LICENSE "$doc/LICENSE.fluent-icons"
install -Dm644 crates/gitatlas/assets/icons/LICENSE-logos "$doc/LICENSE.simple-icons"
install -Dm644 crates/gitatlas/assets/fonts/Inter-OFL.txt "$doc/LICENSE.inter"
install -Dm644 crates/gitatlas/assets/fonts/CascadiaCode-OFL.txt "$doc/LICENSE.cascadia-code"

# Dependencies on libraries linked into the executable come from the executable itself. The others are only loaded at runtime.
mkdir -p "$work/debian" && touch "$work/debian/control"
linked=$(cd "$work" && dpkg-shlibdeps -O gitatlas/usr/bin/gitatlas 2>/dev/null | sed -n 's/^shlibs:Depends=//p')

mkdir "$root/DEBIAN"
cat > "$root/DEBIAN/control" <<CONTROL
Package: gitatlas
Version: $version
Architecture: $architecture
Maintainer: ThiagoNascBarros <ThiagoNascBarros@users.noreply.github.com>
Installed-Size: $(du -sk "$root/usr" | cut -f1)
Depends: $linked, libwayland-client0, libvulkan1, git (>= 1:2.20)
Recommends: mesa-vulkan-drivers, openssh-client, libsecret-tools
Section: vcs
Priority: optional
Homepage: https://github.com/ThiagoNascBarros/git-atlas
Description: Cliente Git com interface gráfica
 Mostra o histórico em grafo, as diferenças e as alterações de repositórios
 Git, e faz commits com desfazer. Precisa de uma sessão Wayland com Vulkan.
CONTROL

mkdir -p "$output"
package=$output/gitatlas_${version}_$architecture.deb
dpkg-deb --root-owner-group --build "$root" "$package" >/dev/null
echo "$package"
