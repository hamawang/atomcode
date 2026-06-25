#!/usr/bin/env nu
# AtomCode dev environment setup for Nushell
# Usage: nu scripts/setup.nu [--release] [--cross]
#   --release  also do a release build to verify everything compiles
#   --cross    also add cross-compilation targets (darwin-arm64/x64, windows-gnu)

def main [
  --release   # also do a release build
  --cross     # also add cross-compilation targets
] {
  let script_dir = ($"(($env.CURRENT_FILE | path dirname))" | path expand)
  let project_root = ($script_dir | path join ".." | path expand)

  # ── Color helpers ────────────────────────────────────────────────────────────
  let c_cyan = (ansi cyan)
  let c_green = (ansi green)
  let c_yellow = (ansi yellow)
  let c_red = (ansi red)
  let c_bold = (ansi bold)
  let c_reset = (ansi reset)

  def info [msg: string] { print $"($c_cyan)[setup]($c_reset) ($msg)" }
  def success [msg: string] { print $"($c_green)[ok]($c_reset)    ($msg)" }
  def warn [msg: string] { print $"($c_yellow)[warn]($c_reset)  ($msg)" }
  def error [msg: string] { print -e $"($c_red)[error]($c_reset) ($msg)"; exit 1 }
  def step [msg: string] { print $"\n($c_bold)==> ($msg)($c_reset)" }

  # ── OS detection ─────────────────────────────────────────────────────────────
  let os = $nu.os-info.name
  let arch = $nu.os-info.arch

  let platform = (match $os {
    "macos" => "macos"
    "linux" => "linux"
    _       => { error $"Unsupported OS: ($os). Only macOS and Linux are supported." }
  })

  info $"Platform: ($platform) / ($arch)"
  info $"Project:  ($project_root)"

  # ── 1. System dependencies ───────────────────────────────────────────────────
  step "System dependencies"

  if ($platform == "macos") {
    if (which brew | is-empty) {
      warn "Homebrew not found. Installing..."
      ^/bin/bash -c "$(curl -fsSL https://raw.githubusercontent.com/Homebrew/install/HEAD/install.sh)"
      # The Homebrew installer modifies PATH only inside the bash subprocess.
      # On Apple Silicon brew lands in /opt/homebrew/bin, which may not be on
      # PATH yet.  Probe the two standard locations explicitly.
      for candidate in ["/opt/homebrew/bin" "/usr/local/bin"] {
        if ($candidate | path join "brew" | path exists) {
          $env.PATH = $"($candidate):($env.PATH)"
          break
        }
      }
      if (which brew | is-not-empty) {
        success $"Homebrew install finished"
      } else {
        warn "Homebrew install script ran but brew is still not on PATH"
      }
    } else {
      success $"Homebrew (^(brew --version | head -1 | str trim))"
    }

    let brew_pkgs = []
    let brew_pkgs = (if (which git | is-empty) { $brew_pkgs | append "git" } else { $brew_pkgs })
    let brew_pkgs = (if (which curl | is-empty) { $brew_pkgs | append "curl" } else { $brew_pkgs })
    let brew_pkgs = (if (which cmake | is-empty) { $brew_pkgs | append "cmake" } else { $brew_pkgs })
    let brew_pkgs = (if (which pkg-config | is-empty) { $brew_pkgs | append "pkg-config" } else { $brew_pkgs })

    if (($brew_pkgs | length) > 0) {
      info $"Installing: ($brew_pkgs | str join ', ')"
      ^brew install ...$brew_pkgs
    }

    if $cross {
      if (which x86_64-w64-mingw32-gcc | is-empty) {
        info "Installing mingw-w64 for Windows cross-compilation..."
        ^brew install mingw-w64
      }
    }
  } else if ($platform == "linux") {
    if (which apt-get | is-not-empty) {
      info "Updating apt cache..."
      ^sudo apt-get update -qq
      let pkgs = ["build-essential", "curl", "git", "cmake", "pkg-config", "libssl-dev"]
      let pkgs = (if $cross { $pkgs | append "gcc-mingw-w64-x86-64" } else { $pkgs })
      ^sudo apt-get install -y ...$pkgs
    } else if (which dnf | is-not-empty) {
      let pkgs = ["gcc", "gcc-c++", "curl", "git", "cmake", "pkgconf-pkg-config", "openssl-devel"]
      let pkgs = (if $cross { $pkgs | append "mingw64-gcc" } else { $pkgs })
      ^sudo dnf install -y ...$pkgs
    } else if (which pacman | is-not-empty) {
      let pkgs = ["base-devel", "curl", "git", "cmake", "pkgconf", "openssl"]
      let pkgs = (if $cross { $pkgs | append "mingw-w64-gcc" } else { $pkgs })
      ^sudo pacman -Sy --noconfirm ...$pkgs
    } else {
      warn "Unknown package manager. Please manually install: gcc, curl, git, cmake, pkg-config, openssl-dev"
    }
  }

  success "System dependencies OK"

  # ── 2. Rust toolchain ────────────────────────────────────────────────────────
  step "Rust toolchain"

  if (which rustup | is-empty) {
    info "Installing rustup..."
    ^curl --proto '=https' --tlsv1.2 -sSf https://sh.rustup.rs | sh -s -- -y --no-modify-path
    # Ensure cargo is in PATH
    $env.PATH = ($"($env.HOME)/.cargo/bin" + (char esep) + $env.PATH)
  }

  # Ensure PATH includes cargo
  $env.PATH = ($"($env.HOME)/.cargo/bin" + (char esep) + $env.PATH)

  if (which cargo | is-empty) {
    error "cargo not found after rustup install. Please restart your shell and re-run this script."
  }

  let rust_version = (try { ^rustup show active-toolchain } catch { ^rustc --version } | str trim)
  success $"Rust: ($rust_version)"

  # Ensure stable is up-to-date
  info "Updating stable toolchain..."
  ^rustup update stable --no-self-update

  # Required components
  info "Ensuring rustfmt + clippy are installed..."
  ^rustup component add rustfmt clippy

  if $cross {
    step "Cross-compilation targets"
    let targets = [
      "aarch64-apple-darwin"
      "x86_64-apple-darwin"
      "x86_64-pc-windows-gnu"
    ]
    for t in $targets {
      info $"Adding target: ($t)"
      ^rustup target add $t
    }
    success "Cross targets added"
  }

  # ── 3. Verify project builds ─────────────────────────────────────────────────
  step "Building atomcode (debug)"
  cd $project_root
  # Use 'complete' to reliably capture exit code even with piped output
  let build_result = (^cargo build | complete)
  print ($build_result.stdout | lines | last 5 | str join "\n")
  if $build_result.exit_code != 0 { error "Debug build failed" }
  success "Debug build OK"

  if $release {
    step "Building atomcode (release)"
    let build_result = (^cargo build --release | complete)
    print ($build_result.stdout | lines | last 5 | str join "\n")
    if $build_result.exit_code != 0 { error "Release build failed" }
    success "Release build OK: target/release/atomcode"
  }

  # ── 4. Optional: site (Node.js / Tailwind) ───────────────────────────────────
  if (($project_root | path join "site" "package.json" | path exists) and (which node | is-not-empty)) {
    step "Site dependencies (npm)"
    cd $"($project_root)/site"
    ^npm install --silent
    if ($env.LAST_EXIT_CODE != 0) { warn "npm install failed" } else { success "Site npm deps installed" }
  } else if ($project_root | path join "site" "package.json" | path exists) {
    warn "Node.js not found — skipping site setup. Install Node 18+ if you need to work on the site."
  }

  # ── Done ─────────────────────────────────────────────────────────────────────
  cd $project_root
  print ""
  print $"($c_green)($c_bold)AtomCode dev environment ready.($c_reset)"
  print ""
  print "  Quick start:"
  print "    cargo run                   # debug build + run"
  print "    cargo test                  # run tests"
  print "    cargo clippy                # lint"
  print "    nu scripts/release.nu       # build release artifacts"
  print ""

  let cargo_bin = $"($env.HOME)/.cargo/bin"
  if not ($env.PATH | split row (char esep) | any { |p| $p == $cargo_bin }) {
    warn "Add Cargo to your PATH permanently:"
    let nu_env_path = ($nu.env-path | default (if ($nu.os-info.name == "windows") { $"($env.APPDATA)/nushell/env.nu" } else { $"($env.HOME)/.config/nushell/env.nu" }))
    print $"    Add this to ($nu_env_path):"
    print "      $env.PATH = ($cargo_bin) + ':' + ($env.PATH)"
  }
}
