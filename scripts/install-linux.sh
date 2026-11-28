#!/usr/bin/env bash
#
# Filen Menubar - Linux Install Script
# Builds from source and sets up autostart
#

set -e

# Colors for output
RED='\033[0;31m'
GREEN='\033[0;32m'
YELLOW='\033[1;33m'
BLUE='\033[0;34m'
NC='\033[0m' # No Color

INSTALL_DIR="/usr/local/bin"
RESOURCE_INSTALL_DIR="/usr/local/lib/Filen Menubar"
DESKTOP_FILE="$HOME/.local/share/applications/filen-menubar.desktop"
AUTOSTART_FILE="$HOME/.config/autostart/filen-menubar.desktop"
ICON_DIR="$HOME/.local/share/icons/hicolor"

print_step() {
    echo -e "${BLUE}==>${NC} $1"
}

print_success() {
    echo -e "${GREEN}✓${NC} $1"
}

print_warning() {
    echo -e "${YELLOW}!${NC} $1"
}

print_error() {
    echo -e "${RED}✗${NC} $1"
}

# Remove only the installer-owned native module tree at its fixed path.
remove_installed_cli_modules() {
    local modules_dir="$RESOURCE_INSTALL_DIR/filen-cli/node_modules"
    case "$modules_dir" in
        "/usr/local/lib/Filen Menubar/filen-cli/node_modules") ;;
        *)
            print_error "Refusing to remove unexpected resource path: $modules_dir"
            exit 1
            ;;
    esac

    if [ -d "$modules_dir" ]; then
        sudo rm -rf -- "$modules_dir"
    fi
}

# Detect package manager and distro
detect_distro() {
    if [ -f /etc/os-release ]; then
        . /etc/os-release
        DISTRO=$ID
        DISTRO_LIKE=$ID_LIKE
    else
        DISTRO="unknown"
        DISTRO_LIKE=""
    fi
}

# Install dependencies based on distro
install_dependencies() {
    print_step "Checking and installing dependencies..."

    detect_distro

    case "$DISTRO" in
        arch|cachyos|manjaro|endeavouros|garuda)
            print_step "Detected Arch-based distro: $DISTRO"
            print_warning "Installing missing build dependencies (requires sudo)..."
            sudo pacman -S --needed webkit2gtk-4.1 libappindicator-gtk3 librsvg \
                base-devel curl wget file openssl libxdo nodejs npm rust cmake clang pkgconf dbus
            ;;
        fedora|rhel|centos)
            print_step "Detected Fedora/RHEL-based distro: $DISTRO"
            print_warning "Installing build dependencies (requires sudo)..."
            sudo dnf install -y webkit2gtk4.1-devel openssl-devel curl wget file \
                libxdo-devel libappindicator-gtk3-devel librsvg2-devel nodejs npm rust cargo \
                cmake clang gcc-c++ pkgconf-pkg-config dbus-devel
            ;;
        ubuntu|debian|pop|linuxmint|elementary)
            print_step "Detected Debian-based distro: $DISTRO"
            print_warning "Installing build dependencies (requires sudo)..."
            sudo apt update
            sudo apt install -y libwebkit2gtk-4.1-dev build-essential curl wget file \
                libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev nodejs npm \
                cmake clang pkg-config libdbus-1-dev
            # Rust via rustup on Debian-based
            if ! command -v cargo &>/dev/null; then
                print_step "Installing Rust via rustup..."
                curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y
                source "$HOME/.cargo/env"
            fi
            ;;
        *)
            # Check ID_LIKE for derivative distros
            if [[ "$DISTRO_LIKE" == *"arch"* ]]; then
                print_step "Detected Arch-based distro (via ID_LIKE): $DISTRO"
                sudo pacman -S --needed webkit2gtk-4.1 libappindicator-gtk3 librsvg \
                    base-devel curl wget file openssl libxdo nodejs npm rust cmake clang pkgconf dbus
            elif [[ "$DISTRO_LIKE" == *"debian"* ]] || [[ "$DISTRO_LIKE" == *"ubuntu"* ]]; then
                print_step "Detected Debian-based distro (via ID_LIKE): $DISTRO"
                sudo apt update
                sudo apt install -y libwebkit2gtk-4.1-dev build-essential curl wget file \
                    libxdo-dev libssl-dev libayatana-appindicator3-dev librsvg2-dev nodejs npm \
                    cmake clang pkg-config libdbus-1-dev
            else
                print_error "Unknown distro: $DISTRO"
                print_warning "Please install dependencies manually. See README.md"
                exit 1
            fi
            ;;
    esac
}

# Build the application
build_app() {
    print_step "Building Filen Menubar..."

    # Get script directory and project root
    SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"

    cd "$PROJECT_ROOT"

    local node_major=""
    if command -v node &>/dev/null; then
        node_major="$(node -p 'process.versions.node.split(".")[0]' 2>/dev/null || true)"
    fi
    if [[ ! "$node_major" =~ ^[0-9]+$ ]] || ((node_major < 22)); then
        print_error "Node.js 22 or newer is required to build Filen Menubar."
        print_warning "This is a build dependency only; installed app bundles its own runtime."
        exit 1
    fi

    if ! command -v bun &>/dev/null || [ "$(bun --version)" != "1.4.4" ]; then
        print_error "Bun 1.4.4 is required to build the bundled Filen CLI."
        print_warning "Install that exact version from https://bun.sh before continuing."
        exit 1
    fi

    # Install npm dependencies
    print_step "Installing npm dependencies..."
    npm ci

    # Install Tauri CLI if not present
    if ! command -v cargo-tauri &>/dev/null; then
        print_step "Installing Tauri CLI..."
        cargo install tauri-cli --version "^2" --locked
    fi

    # Build release
    print_step "Building release binary (this may take a few minutes)..."
    npm run tauri build

    BINARY_PATH="$PROJECT_ROOT/src-tauri/target/release/filen-menubar"

    if [ -f "$BINARY_PATH" ]; then
        print_success "Build successful!"
    else
        print_error "Build failed - binary not found"
        exit 1
    fi
}

# Refuse to shadow a distro-packaged install.
#
# $INSTALL_DIR precedes /usr/bin on PATH, so dropping a binary here silently
# overrides a pacman-owned one. The package keeps updating, the user keeps
# running this build, and nothing indicates why.
check_shadowing() {
    command -v pacman >/dev/null 2>&1 || return 0

    local owner
    if owner="$(pacman -Qoq /usr/bin/filen-menubar 2>/dev/null)" && [ -n "$owner" ]; then
        print_warning "/usr/bin/filen-menubar is owned by the '$owner' package."
        print_warning "$INSTALL_DIR comes before /usr/bin on PATH, so installing"
        print_warning "here would shadow it and pin you to this build."
        echo ""
        echo "  Keep the package:  paru -Syu $owner"
        echo "  Drop the package:  sudo pacman -R $owner"
        echo "  Install anyway:    FORCE_INSTALL=1 $0 ${SUBCOMMAND:-install}"
        echo ""
        [ -n "${FORCE_INSTALL:-}" ] || exit 1
        print_warning "FORCE_INSTALL set, continuing over the '$owner' package."
    else
        print_warning "On Arch the packaged install is usually the better fit:"
        echo "    paru -S filen-menubar-bin"
        echo ""
    fi
}

# Install the binary
install_binary() {
    check_shadowing

    print_step "Installing binary to $INSTALL_DIR..."

    SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"
    BINARY_PATH="$PROJECT_ROOT/src-tauri/target/release/filen-menubar"

    local generated="$PROJECT_ROOT/src-tauri/generated"
    local notice
    local rust_notices=(AGPL-3.0.txt THIRD_PARTY_NOTICES.txt RUST-STDLIB.html README.md)
    if [[ ! -x "$generated/filen-cli-rs" ]]; then
        print_error "Missing bundled Rust CLI. Build Filen Menubar before running setup."
        return 1
    fi
    for notice in "${rust_notices[@]}"; do
        if [[ ! -s "$generated/licenses/filen-cli-rs/$notice" ]]; then
            print_error "Missing Rust CLI license file $notice. Rebuild before running setup."
            return 1
        fi
    done

    sudo install -Dm755 "$BINARY_PATH" "$INSTALL_DIR/filen-menubar"
    sudo install -Dm755 "$PROJECT_ROOT/src-tauri/generated/filen-cli-node" \
        "$RESOURCE_INSTALL_DIR/filen-cli/node"
    sudo install -Dm755 "$generated/filen-cli-rs" \
        "$RESOURCE_INSTALL_DIR/filen-cli/filen-cli-rs"
    sudo install -Dm644 "$PROJECT_ROOT/src-tauri/generated/filen-cli/filen-cli.cjs" \
        "$RESOURCE_INSTALL_DIR/filen-cli/filen-cli.cjs"
    remove_installed_cli_modules
    sudo cp -R "$PROJECT_ROOT/src-tauri/generated/filen-cli/node_modules" \
        "$RESOURCE_INSTALL_DIR/filen-cli/node_modules"
    sudo install -Dm644 "$PROJECT_ROOT/LICENSE" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-menubar/MIT.txt"
    sudo install -Dm644 "$PROJECT_ROOT/third-party/filen-cli/AGPL-3.0.txt" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli/AGPL-3.0.txt"
    sudo install -Dm644 "$PROJECT_ROOT/third-party/filen-cli/README.md" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli/README.md"
    sudo install -Dm644 "$PROJECT_ROOT/src-tauri/generated/licenses/filen-cli/NODE-LICENSE.txt" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli/NODE-LICENSE.txt"
    sudo install -Dm644 "$PROJECT_ROOT/src-tauri/generated/licenses/filen-cli/THIRD_PARTY_NOTICES.txt" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli/THIRD_PARTY_NOTICES.txt"
    sudo install -Dm644 "$PROJECT_ROOT/src-tauri/generated/licenses/filen-cli/runtime.cdx.json" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli/runtime.cdx.json"
    for notice in "${rust_notices[@]}"; do
        sudo install -Dm644 "$generated/licenses/filen-cli-rs/$notice" \
            "$RESOURCE_INSTALL_DIR/licenses/filen-cli-rs/$notice"
    done
    print_success "Binary installed to $INSTALL_DIR/filen-menubar"
    print_success "Bundled sync backends installed to $RESOURCE_INSTALL_DIR/filen-cli"
}

# Install icons
install_icons() {
    print_step "Installing icons..."

    SCRIPT_DIR="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
    PROJECT_ROOT="$(dirname "$SCRIPT_DIR")"
    ICONS_DIR="$PROJECT_ROOT/src-tauri/icons"

    mkdir -p "$ICON_DIR/32x32/apps"
    mkdir -p "$ICON_DIR/128x128/apps"
    mkdir -p "$ICON_DIR/256x256/apps"

    if [ -f "$ICONS_DIR/32x32.png" ]; then
        cp "$ICONS_DIR/32x32.png" "$ICON_DIR/32x32/apps/filen-menubar.png"
    fi
    if [ -f "$ICONS_DIR/128x128.png" ]; then
        cp "$ICONS_DIR/128x128.png" "$ICON_DIR/128x128/apps/filen-menubar.png"
    fi
    if [ -f "$ICONS_DIR/128x128@2x.png" ]; then
        cp "$ICONS_DIR/128x128@2x.png" "$ICON_DIR/256x256/apps/filen-menubar.png"
    fi

    # Update icon cache if available
    if command -v gtk-update-icon-cache &>/dev/null; then
        gtk-update-icon-cache -f -t "$ICON_DIR" 2>/dev/null || true
    fi

    print_success "Icons installed"
}

# Create desktop entry
create_desktop_entry() {
    print_step "Creating desktop entry..."

    mkdir -p "$(dirname "$DESKTOP_FILE")"

    cat > "$DESKTOP_FILE" << EOF
[Desktop Entry]
Name=Filen Menubar
Comment=Lightweight menubar app for Filen cloud sync
Exec=filen-menubar
Icon=filen-menubar
Type=Application
Terminal=false
Categories=Network;FileTransfer;Utility;
Keywords=filen;sync;cloud;backup;
StartupNotify=false
StartupWMClass=filen-menubar
EOF

    print_success "Desktop entry created at $DESKTOP_FILE"
}

# Setup autostart
setup_autostart() {
    print_step "Setting up autostart..."

    mkdir -p "$(dirname "$AUTOSTART_FILE")"

    cat > "$AUTOSTART_FILE" << EOF
[Desktop Entry]
Name=Filen Menubar
Comment=Lightweight menubar app for Filen cloud sync
Exec=filen-menubar
Icon=filen-menubar
Type=Application
Terminal=false
X-GNOME-Autostart-enabled=true
StartupNotify=false
EOF

    print_success "Autostart configured at $AUTOSTART_FILE"
}

# Uninstall function
uninstall() {
    print_step "Uninstalling Filen Menubar..."

    # Kill running instance
    pkill -f filen-menubar 2>/dev/null || true

    # Remove binary
    if [ -f "$INSTALL_DIR/filen-menubar" ]; then
        sudo rm -f "$INSTALL_DIR/filen-menubar"
        print_success "Removed binary"
    fi

    for resource in \
        "$RESOURCE_INSTALL_DIR/filen-cli/node" \
        "$RESOURCE_INSTALL_DIR/filen-cli/filen-cli-rs" \
        "$RESOURCE_INSTALL_DIR/filen-cli/filen-cli.cjs" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-menubar/MIT.txt" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli/AGPL-3.0.txt" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli/README.md" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli/NODE-LICENSE.txt" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli/THIRD_PARTY_NOTICES.txt" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli/runtime.cdx.json" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli-rs/AGPL-3.0.txt" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli-rs/THIRD_PARTY_NOTICES.txt" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli-rs/RUST-STDLIB.html" \
        "$RESOURCE_INSTALL_DIR/licenses/filen-cli-rs/README.md"; do
        if [ -f "$resource" ]; then
            sudo rm -f "$resource"
        fi
    done

    remove_installed_cli_modules

    # Remove desktop entry
    if [ -f "$DESKTOP_FILE" ]; then
        rm -f "$DESKTOP_FILE"
        print_success "Removed desktop entry"
    fi

    # Remove autostart
    if [ -f "$AUTOSTART_FILE" ]; then
        rm -f "$AUTOSTART_FILE"
        print_success "Removed autostart entry"
    fi

    # Remove icons
    rm -f "$ICON_DIR/32x32/apps/filen-menubar.png" 2>/dev/null || true
    rm -f "$ICON_DIR/128x128/apps/filen-menubar.png" 2>/dev/null || true
    rm -f "$ICON_DIR/256x256/apps/filen-menubar.png" 2>/dev/null || true
    print_success "Removed icons"

    print_success "Uninstall complete!"
}

# Show usage
usage() {
    echo "Filen Menubar - Linux Install Script"
    echo ""
    echo "Usage: $0 [command]"
    echo ""
    echo "Commands:"
    echo "  install     Full install (dependencies, build, install, autostart)"
    echo "  build       Build only (no install)"
    echo "  setup       Install pre-built binary and setup autostart"
    echo "  autostart   Setup autostart only"
    echo "  uninstall   Remove Filen Menubar"
    echo "  deps        Install dependencies only"
    echo ""
    echo "Examples:"
    echo "  $0 install     # Full installation from source"
    echo "  $0 setup       # Setup after manual build"
    echo "  $0 uninstall   # Remove everything"
}

# Main
main() {
    # Echoed back in check_shadowing's FORCE_INSTALL hint.
    SUBCOMMAND="${1:-install}"

    echo ""
    echo "╔═══════════════════════════════════════╗"
    echo "║       Filen Menubar Installer         ║"
    echo "╚═══════════════════════════════════════╝"
    echo ""

    case "${1:-install}" in
        install)
            install_dependencies
            build_app
            install_binary
            install_icons
            create_desktop_entry
            setup_autostart
            echo ""
            print_success "Installation complete!"
            echo ""
            echo "You can now:"
            echo "  • Run 'filen-menubar' from terminal"
            echo "  • Find 'Filen Menubar' in your application menu"
            echo "  • It will start automatically on login"
            echo ""
            print_warning "Open the tray menu and choose Login to create a Filen session."
            ;;
        build)
            install_dependencies
            build_app
            echo ""
            print_success "Build complete!"
            echo "Binary at: src-tauri/target/release/filen-menubar"
            ;;
        setup)
            install_binary
            install_icons
            create_desktop_entry
            setup_autostart
            echo ""
            print_success "Setup complete!"
            ;;
        autostart)
            setup_autostart
            print_success "Autostart enabled!"
            ;;
        uninstall)
            uninstall
            ;;
        deps)
            install_dependencies
            print_success "Dependencies installed!"
            ;;
        -h|--help|help)
            usage
            ;;
        *)
            print_error "Unknown command: $1"
            usage
            exit 1
            ;;
    esac
}

main "$@"
