#!/usr/bin/env bash
# Roda DENTRO do container (imagem linux-dev.Dockerfile); o repositório está em /work.
# Chamado por apps/desktop/scripts/linux-dev.ps1. Não depende de aspas do PowerShell.
set -euo pipefail

APP=/work/apps/desktop
MANIFEST=/work/apps/desktop/src-tauri/Cargo.toml
FEATURES="${QDESK_LINUX_FEATURES:-native-notifications}"

install_node_modules() {
  # node_modules vive num volume do Docker: não toca os módulos do Windows.
  (cd "$APP" && npm ci --no-audit --no-fund)
}

case "${1:-}" in
  test)
    install_node_modules
    (cd "$APP" && npm run test:ui)
    # xvfb: tela virtual; dbus-run-session: barramento de sessão para o libsecret.
    dbus-run-session -- xvfb-run -a \
      cargo test --manifest-path "$MANIFEST" --lib --locked --features "$FEATURES"
    ;;
  check)
    cargo fmt --manifest-path "$MANIFEST" --check
    cargo clippy --manifest-path "$MANIFEST" --locked --all-targets --features "$FEATURES"
    ;;
  bundle)
    install_node_modules
    (cd "$APP" && npm run tauri -- build --bundles deb,appimage --features "$FEATURES")
    out=/work/dist/linux-dev
    rm -rf "$out"
    mkdir -p "$out"
    cp "$CARGO_TARGET_DIR"/release/bundle/deb/*.deb "$out"/
    cp "$CARGO_TARGET_DIR"/release/bundle/appimage/*.AppImage "$out"/
    (cd "$out" && sha256sum -- * > SHA256SUMS.txt)
    ls -l "$out"
    ;;
  shell)
    exec bash
    ;;
  *)
    echo "uso: linux-dev.sh test|check|bundle|shell" >&2
    exit 2
    ;;
esac
