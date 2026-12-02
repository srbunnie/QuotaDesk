# Ambiente de desenvolvimento Linux do QuotaDesk (Tauri 2).
#
# Base Ubuntu 22.04: o binário gerado aqui roda no 22.04, 24.04 e mais novos
# (a compatibilidade com glibc vem do sistema mais antigo da build).
# A imagem traz só a cadeia de ferramentas; o código-fonte é montado em /work
# pelo script scripts/linux-dev.ps1. Nada do repositório é copiado para dentro.
#
# Uso: powershell -File apps/desktop/scripts/linux-dev.ps1 image

FROM ubuntu:22.04

ARG DEBIAN_FRONTEND=noninteractive
ARG NODE_VERSION=22.12.0
ARG RUST_TOOLCHAIN=stable

# Dependências de build do Tauri 2 no Linux, mais o necessário para testes
# sem tela (xvfb) e para o armazenamento de credenciais via libsecret.
RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential \
        ca-certificates \
        curl \
        dbus \
        dbus-x11 \
        file \
        git \
        gnome-keyring \
        libayatana-appindicator3-dev \
        libgtk-3-dev \
        libsecret-tools \
        libssl-dev \
        libwebkit2gtk-4.1-dev \
        libxdo-dev \
        librsvg2-dev \
        patchelf \
        pkg-config \
        wget \
        xauth \
        xvfb \
        xz-utils \
    && rm -rf /var/lib/apt/lists/*

# Node.js oficial, com conferência do SHA-256 publicado pelo projeto.
RUN set -eux; \
    arch="$(dpkg --print-architecture)"; \
    case "$arch" in amd64) node_arch=x64 ;; arm64) node_arch=arm64 ;; *) echo "arquitetura sem suporte: $arch" >&2; exit 1 ;; esac; \
    file="node-v${NODE_VERSION}-linux-${node_arch}.tar.xz"; \
    curl -fsSLO "https://nodejs.org/dist/v${NODE_VERSION}/${file}"; \
    curl -fsSLO "https://nodejs.org/dist/v${NODE_VERSION}/SHASUMS256.txt"; \
    grep " ${file}\$" SHASUMS256.txt | sha256sum -c -; \
    tar -xJf "$file" -C /usr/local --strip-components=1 --no-same-owner; \
    rm -f "$file" SHASUMS256.txt; \
    node --version && npm --version

# Rust via rustup (a edição 2024 do projeto exige Rust 1.85 ou mais novo).
ENV RUSTUP_HOME=/opt/rustup \
    CARGO_HOME=/opt/cargo \
    PATH=/opt/cargo/bin:$PATH
RUN set -eux; \
    curl -fsSL https://sh.rustup.rs -o /tmp/rustup-init.sh; \
    sh /tmp/rustup-init.sh -y --no-modify-path --profile minimal \
        --default-toolchain "${RUST_TOOLCHAIN}" --component rustfmt --component clippy; \
    rm -f /tmp/rustup-init.sh; \
    rustc --version && cargo --version

# O AppImage é gerado sem FUSE dentro do container.
ENV APPIMAGE_EXTRACT_AND_RUN=1 \
    CARGO_TARGET_DIR=/cache/target \
    CARGO_TERM_COLOR=always

WORKDIR /work
CMD ["bash"]
