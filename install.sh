#!/bin/sh
# Instalación o actualización voluntaria en la cuenta actual.
set -eu
version=${HARNESS_VERSION:-latest}
dest=${HARNESS_BIN_DIR:-"$HOME/.local/bin"}
base=https://github.com/FranciscoCV2707/harness-sdd-cli/releases
case "$(uname -s)-$(uname -m)" in
  Linux-x86_64) name=harness-linux-x86_64 ;;
  Darwin-x86_64) name=harness-macos-x86_64 ;;
  Darwin-arm64) name=harness-macos-arm64 ;;
  *) echo "Plataforma sin binario. Consulta la instalación con Cargo en README.md." >&2; exit 1 ;;
esac
case "$version" in
  latest) url=$base/latest/download ;;
  *) echo "$version" | grep -Eq '^v[0-9]+\.[0-9]+\.[0-9]+$' || exit 2; url=$base/download/$version ;;
esac
case "$dest" in /*) ;; *) echo 'Usa una carpeta absoluta' >&2; exit 2 ;; esac
mkdir -p "$dest"
work=$(mktemp -d "$dest/.harness-XXXXXXXX")
trap 'rm -rf "$work"' EXIT
trap 'exit 1' TERM HUP INT
get_asset() {
  if [ -n "${HARNESS_OFFLINE_DIR:-}" ]; then
    cp "$HARNESS_OFFLINE_DIR/$1" "$work/$1"
  else
    curl --proto '=https' --proto-redir '=https' -fsSL --retry 3 "$url/$1" -o "$work/$1"
  fi
}
get_asset "$name"
get_asset "$name.sha256"
if command -v sha256sum >/dev/null 2>&1; then
  hash=$(sha256sum <"$work/$name" | cut -d' ' -f1)
else
  hash=$(shasum -a 256 <"$work/$name" | cut -d' ' -f1)
fi
[ "$hash" = "$(cut -d' ' -f1 <"$work/$name.sha256")" ] || { echo 'SHA-256 incorrecto, se cancela la instalación.' >&2; exit 1; }
chmod 755 "$work/$name"
"$work/$name" --version
[ ! -d "$dest/harness" ] || exit 2
mv -f "$work/$name" "$dest/harness"
echo "Instalado en $dest/harness"
case ":$PATH:" in
  *":$dest:"*) ;;
  *) echo 'Agrega la carpeta a tu PATH. Para el destino por defecto ejecuta'
     echo 'export PATH="$HOME/.local/bin:$PATH"' ;;
esac
