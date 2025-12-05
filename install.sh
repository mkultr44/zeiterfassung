#!/usr/bin/env bash
set -euo pipefail

REPO_DIR=$(cd "$(dirname "$0")" && pwd)
INSTALL_DIR=/opt/huthcard
BIN_DIR="$INSTALL_DIR/bin"
DATA_DIR="$INSTALL_DIR/data"
CONFIG_DIR=/etc/huthcard
SERVICE_USER=huthcard
NODE_SETUP_SCRIPT=https://deb.nodesource.com/setup_20.x

require_root() {
    if [[ "$EUID" -ne 0 ]]; then
        echo "Dieses Script muss als root laufen" >&2
        exit 1
    fi
}

ensure_packages() {
    apt-get update
    DEBIAN_FRONTEND=noninteractive apt-get install -y --no-install-recommends \
        curl git build-essential pkg-config libssl-dev libudev-dev \
        libsqlite3-dev sqlite3 nginx unzip ca-certificates rsync

    if ! command -v node >/dev/null 2>&1 || [[ $(node -v | cut -c2-3) -lt 18 ]]; then
        curl -fsSL "$NODE_SETUP_SCRIPT" | bash -
        apt-get install -y nodejs
    fi
}

ensure_rust() {
    if ! command -v cargo >/dev/null 2>&1; then
        curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --profile minimal
    fi
    if [[ -f "$HOME/.cargo/env" ]]; then
        # shellcheck disable=SC1090
        source "$HOME/.cargo/env"
    fi
}

create_user() {
    if ! id -u "$SERVICE_USER" >/dev/null 2>&1; then
        useradd --system --home "$INSTALL_DIR" --create-home --shell /usr/sbin/nologin "$SERVICE_USER"
    fi
}

build_rust_binaries() {
    export CARGO_TARGET_DIR="$INSTALL_DIR/target"
    cargo build --release --manifest-path "$INSTALL_DIR/server/Cargo.toml"
    cargo build --release --manifest-path "$INSTALL_DIR/reader-daemon/Cargo.toml"

    install -Dm755 "$INSTALL_DIR/target/release/huthcard-server" "$BIN_DIR/huthcard-server"
    install -Dm755 "$INSTALL_DIR/target/release/huthcard-reader" "$BIN_DIR/huthcard-reader"
}

prepare_web() {
    pushd "$INSTALL_DIR/web" >/dev/null
    npm ci
    npm run build
    popd >/dev/null
}

copy_configs() {
    install -d "$CONFIG_DIR"
    [[ -f "$CONFIG_DIR/server.env" ]] || cp "$INSTALL_DIR/config/server.env.example" "$CONFIG_DIR/server.env"
    [[ -f "$CONFIG_DIR/reader.env" ]] || cp "$INSTALL_DIR/config/reader.env.example" "$CONFIG_DIR/reader.env"
    [[ -f "$CONFIG_DIR/web.env" ]] || cp "$INSTALL_DIR/config/web.env.example" "$CONFIG_DIR/web.env"
}

install_systemd() {
    install -m 644 "$INSTALL_DIR/systemd/huthcard-server.service" /etc/systemd/system/
    install -m 644 "$INSTALL_DIR/systemd/huthcard-reader.service" /etc/systemd/system/
    install -m 644 "$INSTALL_DIR/systemd/huthcard-web.service" /etc/systemd/system/
    systemctl daemon-reload
    systemctl enable --now huthcard-server.service
    systemctl enable --now huthcard-reader.service
    systemctl enable --now huthcard-web.service
}

configure_nginx() {
    cp "$INSTALL_DIR/nginx/huthcard.conf" /etc/nginx/sites-available/huthcard.conf
    ln -sf /etc/nginx/sites-available/huthcard.conf /etc/nginx/sites-enabled/huthcard.conf
    if [[ -f /etc/nginx/sites-enabled/default ]]; then
        rm /etc/nginx/sites-enabled/default
    fi
    nginx -t
    systemctl reload nginx
}

prepare_directories() {
    install -d "$INSTALL_DIR" "$BIN_DIR" "$DATA_DIR"
}

sync_source() {
    rsync -a --delete \
        --exclude ".git/" \
        --exclude "target/" \
        --exclude "server/target/" \
        --exclude "reader-daemon/target/" \
        --exclude "web/node_modules/" \
        --exclude "web/.next/" \
        --exclude "web/.turbo/" \
        "$REPO_DIR"/ "$INSTALL_DIR"/
}

finalize_permissions() {
    chown -R "$SERVICE_USER":"$SERVICE_USER" "$INSTALL_DIR"
    chmod 750 "$DATA_DIR"
}

main() {
    require_root
    ensure_packages
    ensure_rust
    create_user
    prepare_directories
    sync_source
    build_rust_binaries
    prepare_web
    copy_configs
    finalize_permissions
    install_systemd
    configure_nginx

    printf "\nInstallation abgeschlossen. Bitte prüfen Sie /etc/huthcard/*.env und passen Sie den Kartenleser-Pfad an.\n"
}

main "$@"
