#!/usr/bin/env bash
# Roda dentro de um Ubuntu LIMPO (sem as dependências de build): instala o .deb
# com apt e confere se sobrou alguma biblioteca sem resolver.
# Chamado por apps/desktop/scripts/linux-dev.ps1 (comando verify-deb).
set -euo pipefail

deb="$(ls -1 /work/dist/linux-dev/*.deb | head -n 1)"
echo "Ubuntu: $(. /etc/os-release && echo "$VERSION_ID")  pacote: $(basename "$deb")"

export DEBIAN_FRONTEND=noninteractive
apt-get update -qq
apt-get install -y -qq "$deb"

package="$(dpkg-deb -f "$deb" Package)"
binary="$(dpkg -L "$package" | grep -m1 '^/usr/bin/')"
echo "Binário instalado: $binary"

missing="$(ldd "$binary" | grep 'not found' || true)"
if [ -n "$missing" ]; then
  echo "FALHA: bibliotecas sem resolver:" >&2
  echo "$missing" >&2
  exit 1
fi
echo "OK: dependências resolvidas pelo apt."
