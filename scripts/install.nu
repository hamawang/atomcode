# AtomCode installer for Nushell
#
#   curl -fsSL https://raw.atomgit.com/atomgit_atomcode/atomcode/raw/main/scripts/install.nu | nu
#   (or save locally and run: nu scripts/install.nu)
#
# Env overrides:
#   $env.ATOMCODE_VERSION   release tag to install (default: latest release,
#                             auto-detected from the AtomGit API)
#   $env.ATOMCODE_PREFIX    install dir (default: see per-OS logic below)
# IMPORTANT: when changing install paths, registry edits, or filenames here,
# also update scripts/uninstall.nu AND
# crates/atomcode-cli/src/uninstall/paths.rs. The CI parity test guards
# the manifest, but binary path / PATH edit are not checked.

# --- constants ---
const DEFAULT_VERSION = "v4.25.3"
const REPO_BASE = "https://atomgit.com/atomgit_atomcode/atomcode/releases/download"
const REPO_LATEST_API = "https://api.atomgit.com/api/v5/repos/atomgit_atomcode/atomcode/releases/latest"

# --- parse args ---
def main [
  --invite: string   # referral invite code (8 alphanumeric chars)
] {
  let invite_code = (if ($invite | is-empty) { $env.ATOMCODE_INVITE? | default "" } else { $invite })

  # --- detect platform ---
  let os_name = $nu.os-info.name
  let os_arch = $nu.os-info.arch

  let platform = (match $os_name {
    "windows" => { "windows" }
    "macos"   => { "darwin" }
    "linux"   => { "linux" }
    _         => {
      print $"Unsupported OS: ($os_name)"
      exit 1
    }
  })

  let arch_tag = (match $os_arch {
    "x86_64"  => { "x64" }
    "amd64"   => { "x64" }
    "aarch64" => { "arm64" }
    "arm64"   => { "arm64" }
    _         => {
      print $"Unsupported architecture: ($os_arch) (supported: x86_64, aarch64)"
      exit 1
    }
  })

  # --- resolve version ---
  let version = (if ($env.ATOMCODE_VERSION? | is-not-empty) {
    $env.ATOMCODE_VERSION
  } else {
    print "==> Detecting latest version"
    let latest = (try {
      http get --max-time 15sec $REPO_LATEST_API
    } catch {
      null
    })
    if ($latest | is-not-empty) {
      $latest.tag_name
    } else {
      $DEFAULT_VERSION
    }
  })

  let bin_name = if ($platform == "windows") {
    $"atomcode-($version)-($platform)-($arch_tag).exe"
  } else {
    $"atomcode-($version)-($platform)-($arch_tag)"
  }
  let url = $"($REPO_BASE)/($version)/($bin_name)"

  # --- pick install dir ---
  let prefix = (if ($env.ATOMCODE_PREFIX? | is-not-empty) {
    $env.ATOMCODE_PREFIX
  } else if ($platform == "windows") {
    $"($env.LOCALAPPDATA)\\AtomCode"
  } else if ($platform == "darwin" or $platform == "linux") {
    # Check if /usr/local/bin is writable
    let test_path = "/usr/local/bin"
    let test_file = $"($test_path)/.atomcode-writable-probe"
    let writable = (try {
      touch $test_file
      rm $test_file
      true
    } catch {
      false
    })
    if $writable { $test_path } else { $"($env.HOME)/.local/bin" }
  } else {
    $"($env.HOME)/.local/bin"
  })

  if not ($prefix | path exists) {
    if ($platform == "windows") {
      mkdir $prefix
    } else {
      try {
        mkdir $prefix
      } catch {
        ^sudo mkdir -p $prefix
      }
    }
  }

  # --- referral invite code handling ---
  if ($invite_code | is-not-empty) {
    let code_pattern = '^[A-Za-z0-9]{8}$'
    if ($invite_code =~ $code_pattern) {
      let atomcode_dir = (if ($env.ATOMCODE_HOME? | is-not-empty) {
        $env.ATOMCODE_HOME
      } else if ($nu.os-info.name == "windows") {
        $"($env.USERPROFILE)\\.atomcode"
      } else {
        $"($env.HOME)/.atomcode"
      })
      if not ($atomcode_dir | path exists) { mkdir $atomcode_dir }

      let install_uuid = (try {
        (^uuidgen | str trim)
      } catch {
        (random uuid)
      })

      let pending = $"invite_code=($invite_code)\ninstall_uuid=($install_uuid)\nattempted_at=((date now | format date '%s'))"
      $pending | save --force $"($atomcode_dir)/pending_invite"
    } else {
      print -e $"Warning: invalid invite code format, skipping referral"
    }
  }
  # --- end referral handling ---

  # --- download ---
  let dest = (if ($platform == "windows") {
    $"($prefix)\\atomcode.exe"
  } else {
    $"($prefix)/atomcode"
  })
  let tmp_file = (if ($platform == "windows") {
    $"($env.TEMP)\\atomcode-download.exe"
  } else {
    $"/tmp/atomcode-download"
  })

  print $"==> Downloading ($bin_name)"
  print $"    from ($url)"

  try {
    http get --max-time 600sec $url | save --raw --force $tmp_file
  } catch {
    print -e "Error: download failed."
    print -e $"       URL: ($url)"
    exit 1
  }

  # Sanity check: must not be an HTML page
  # Check first 4 bytes for '<' (0x3c) which indicates an HTML response
  let header = (open --raw $tmp_file | bytes at 0..3)
  if ($header | bytes starts-with 0x[3c]) {
    print -e "Error: download looks like an HTML page, not a binary."
    print -e "       The release may not exist, or the URL is wrong."
    print -e $"       URL: ($url)"
    rm $tmp_file
    exit 1
  }

  # --- install ---
  print $"==> Installing to ($dest)"
  if ($platform == "windows") {
    if ($dest | path exists) {
      try {
        rm $dest
      } catch {
        print -e $"Error: cannot replace existing ($dest)"
        print -e "       It may be in use. Close any running atomcode.exe and re-run this installer."
        rm $tmp_file
        exit 1
      }
    }
    mv $tmp_file $dest
  } else {
    chmod +x $tmp_file
    try {
      mv $tmp_file $dest
    } catch {
      print $"==> Installing to ($dest) (sudo required)"
      ^sudo mv $tmp_file $dest
    }
  }

  # --- add to PATH ---
  if ($platform == "windows") {
    # Update User PATH
    let user_path = (^powershell -Command "[Environment]::GetEnvironmentVariable('Path', 'User')" | str trim)
    let prefix_escaped = ($prefix | str replace '\' '\\' -a)
    if not ($user_path =~ $prefix_escaped) {
      let ps_cmd = ("[Environment]::SetEnvironmentVariable('Path', '" + $prefix + ";" + $user_path + "', 'User')")
      ^powershell -Command $ps_cmd
      # Also update current session
      $env.Path = $"($prefix);($env.Path)"
      print ""
      print "Added $prefix to user PATH." | ansi green
      print "New terminal windows will pick it up automatically."
    }
  } else {
    # Check if prefix is already in PATH
    let paths = ($env.PATH | split row (char esep))
    if ($prefix not-in $paths) {
      let rc_path = ($nu.env-path | default (if ($nu.os-info.name == "windows") { $"($env.APPDATA)/nushell/env.nu" } else { $"($env.HOME)/.config/nushell/env.nu" }))
      let line = "$env.PATH = ($env.PATH | prepend '" + $prefix + "')"
      if ($rc_path | path exists) {
        let has_line = (open $rc_path | lines | any { |it| ($it | str trim) == ($line | str trim) })
        if not $has_line {
          $"\n# Added by AtomCode installer\n($line)\n" | save --append $rc_path
          print $"Added ($prefix) to PATH in ($rc_path)"
          print ""
          print "To start using atomcode right now, run:"
          print ""
          print $"    source ($rc_path)"
          print ""
        }
      } else {
        let rc_dir = ($rc_path | path dirname)
        if not ($rc_dir | path exists) { mkdir $rc_dir }
        $"\n# Added by AtomCode installer\n($line)\n" | save $rc_path
        print $"Created ($rc_path) and added ($prefix) to PATH"
        print ""
        print "To start using atomcode right now, run:"
        print ""
        print $"    source ($rc_path)"
        print ""
      }
    }
  }

  # --- done ---
  print ""
  print $"Installed: ($dest)" | ansi green
  try {
    ^$dest --version
  } catch {
    # ignore
  }
  print ""
  print "Run 'atomcode' to get started." | ansi cyan
}
