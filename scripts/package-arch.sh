#!/usr/bin/env bash
# Construye un paquete Arch Linux (.pkg.tar.zst) local con los binarios release
# ya compilados. No se ha validado en un entorno Arch limpio desde este repo;
# requiere makepkg (paquete base-devel) y ejecutarse como usuario normal.
set -euo pipefail

ROOT="$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)"
VERSION="$(sed -n 's/^version = "\(.*\)"/\1/p' "$ROOT/Cargo.toml" | head -1)"
OUT="$ROOT/dist/arch"
WORK="$(mktemp -d)"
trap 'rm -rf "$WORK"' EXIT

if [[ ! -x "$ROOT/target/release/tecnokey" || ! -x "$ROOT/target/release/tecnokey-desktop" ]]; then
  echo "Faltan los binarios release. Ejecuta: cargo build --release -p tecnokey-cli -p tecnokey-desktop" >&2
  exit 1
fi
if ! command -v makepkg >/dev/null 2>&1; then
  echo "makepkg no está instalado (instala base-devel en Arch/CachyOS)." >&2
  exit 1
fi

SRC="$WORK/tecnokey-desktop-bin-$VERSION"
mkdir -p "$SRC"
cp "$ROOT/target/release/tecnokey" "$SRC/tecnokey"
cp "$ROOT/target/release/tecnokey-desktop" "$SRC/tecnokey-desktop"
cp "$ROOT/desktop/src-tauri/icons/128x128.png" "$SRC/tecnokey-desktop.png"
cp "$ROOT/packaging/com.tecnokey.desktop.desktop" "$SRC/tecnokey-desktop.desktop"
cp "$ROOT/LICENSE" "$SRC/LICENSE"

cat > "$SRC/PKGBUILD" <<EOF
pkgname=tecnokey-desktop-bin
pkgver=$VERSION
pkgrel=1
pkgdesc="Buscador Mouser e importador CAD para proyectos KiCad"
arch=('x86_64')
url="https://example.invalid/tecnokey"
license=('MIT')
depends=('gtk3' 'webkit2gtk-4.1' 'cairo' 'gdk-pixbuf2' 'glib2' 'pango')
source=('tecnokey' 'tecnokey-desktop' 'tecnokey-desktop.png' 'tecnokey-desktop.desktop' 'LICENSE')
sha256sums=('SKIP' 'SKIP' 'SKIP' 'SKIP' 'SKIP')

package() {
  install -Dm755 "\$srcdir/tecnokey" "\$pkgdir/usr/bin/tecnokey"
  install -Dm755 "\$srcdir/tecnokey-desktop" "\$pkgdir/usr/bin/tecnokey-desktop"
  install -Dm644 "\$srcdir/tecnokey-desktop.png" "\$pkgdir/usr/share/icons/hicolor/128x128/apps/tecnokey-desktop.png"
  install -Dm644 "\$srcdir/tecnokey-desktop.desktop" "\$pkgdir/usr/share/applications/tecnokey-desktop.desktop"
  install -Dm644 "\$srcdir/LICENSE" "\$pkgdir/usr/share/licenses/\$pkgname/LICENSE"
}
EOF

mkdir -p "$OUT"
(cd "$SRC" && PKGEXT='.pkg.tar.zst' makepkg -f --nodeps)
cp "$SRC"/tecnokey-desktop-bin-*.pkg.tar.* "$OUT/"
(cd "$OUT" && sha256sum tecnokey-desktop-bin-*.pkg.tar.* > SHA256SUMS.txt && cat SHA256SUMS.txt)
