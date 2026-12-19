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

if [[ ! -x "$ROOT/target/release/kiparthub" || ! -x "$ROOT/target/release/kiparthub-desktop" ]]; then
  echo "Faltan los binarios release (kiparthub y kiparthub-desktop). Ejecuta: cargo build --release -p kiparthub-cli y tauri build --no-bundle" >&2
  exit 1
fi
if ! command -v makepkg >/dev/null 2>&1; then
  echo "makepkg no está instalado (instala base-devel en Arch/CachyOS)." >&2
  exit 1
fi

SRC="$WORK/kiparthub-desktop-bin-$VERSION"
mkdir -p "$SRC"
cp "$ROOT/target/release/kiparthub" "$SRC/kiparthub"
cp "$ROOT/target/release/kiparthub-desktop" "$SRC/kiparthub-desktop"
cp "$ROOT/desktop/src-tauri/icons/128x128.png" "$SRC/kiparthub-desktop.png"
cp "$ROOT/packaging/com.kiparthub.desktop.desktop" "$SRC/kiparthub-desktop.desktop"
cp "$ROOT/LICENSE" "$SRC/LICENSE"

cat > "$SRC/PKGBUILD" <<EOF
pkgname=kiparthub-desktop-bin
pkgver=$VERSION
pkgrel=1
pkgdesc="Buscador multi-proveedor e importador CAD para proyectos KiCad"
arch=('x86_64')
url="https://github.com/wcervini/kiparthub"
license=('MIT')
depends=('gtk3' 'webkit2gtk-4.1' 'cairo' 'gdk-pixbuf2' 'glib2' 'pango')
source=('kiparthub' 'kiparthub-desktop' 'kiparthub-desktop.png' 'kiparthub-desktop.desktop' 'LICENSE')
sha256sums=('SKIP' 'SKIP' 'SKIP' 'SKIP' 'SKIP')

package() {
  install -Dm755 "\$srcdir/kiparthub" "\$pkgdir/usr/bin/kiparthub"
  install -Dm755 "\$srcdir/kiparthub-desktop" "\$pkgdir/usr/bin/kiparthub-desktop"
  install -Dm644 "\$srcdir/kiparthub-desktop.png" "\$pkgdir/usr/share/icons/hicolor/128x128/apps/kiparthub-desktop.png"
  install -Dm644 "\$srcdir/kiparthub-desktop.desktop" "\$pkgdir/usr/share/applications/kiparthub-desktop.desktop"
  install -Dm644 "\$srcdir/LICENSE" "\$pkgdir/usr/share/licenses/\$pkgname/LICENSE"
}
EOF

mkdir -p "$OUT"
(cd "$SRC" && PKGEXT='.pkg.tar.zst' makepkg -f --nodeps)
cp "$SRC"/kiparthub-desktop-bin-*.pkg.tar.* "$OUT/"
(cd "$OUT" && sha256sum kiparthub-desktop-bin-*.pkg.tar.* > SHA256SUMS.txt && cat SHA256SUMS.txt)
