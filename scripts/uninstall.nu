# AtomCode uninstaller for Nushell
#
#   curl -fsSL https://atomgit.com/atomgit_atomcode/atomcode/raw/main/scripts/uninstall.nu | nu -- --yes
#   (or save locally and run interactively: nu scripts/uninstall.nu)
#
# Flags:
#   --yes          skip prompts (use defaults: G2=no, G3=yes)
#   --purge        delete everything including $ATOMCODE_HOME config/data
#   --keep-data    only delete binary + PATH entry
#   --dry-run      print plan, do nothing
#   --print-manifest  emit the path manifest used for parity tests, exit
#
# This is the fallback uninstaller. Prefer `atomcode uninstall` if the
# binary is still working.

# ---- manifest (must mirror crates/atomcode-cli/src/uninstall/paths.rs) ----
const GROUP2_FILES = ["auth.toml", "mcp.json", "config.toml", "ATOMCODE.md"]
const GROUP3_FILES = ["history", "input_history.txt", "recent_dirs.txt", "codingplan_sync.json", "device_id"]
const GROUP3_DIRS = ["staged", "telemetry", "plugins", "commands", "skills"]
const GROUP3_PREFIXES = ["notice."]

def main [
  --yes             # skip prompts
  --purge           # delete everything
  --keep-data       # only binary + PATH
  --dry-run         # print plan, do nothing
  --print-manifest  # emit manifest for parity tests
] {
  if $print_manifest {
    print $"group2_files=($GROUP2_FILES | str join ' ')"
    print $"group3_files=($GROUP3_FILES | str join ' ')"
    print $"group3_dirs=($GROUP3_DIRS | str join ' ')"
    print $"group3_prefixes=($GROUP3_PREFIXES | str join ' ')"
    exit 0
  }

  if $purge and $keep_data {
    print -e "--purge and --keep-data conflict"
    exit 2
  }

  # ---- detect whether we can prompt interactively ----
  let can_prompt = (is_interactive)
  let has_flags = ($yes or $purge or $keep_data or $dry_run)
  if not $can_prompt and not $has_flags {
    print -e "atomcode uninstall: refusing to run interactively without a TTY."
    print -e "Pass one of: --yes (use defaults), --purge (delete everything),"
    print -e "             --keep-data (binary only), --dry-run."
    exit 2
  }

  # ---- detect binary location ----
  let bin = (try {
    # 'which' can hang on Windows with inaccessible PATH entries.
    # Wrap in a quick fallback to avoid blocking indefinitely.
    which atomcode | get path.0
  } catch {
    # Try default locations
    let candidates = [
      $"/usr/local/bin/atomcode"
      $"($env.HOME)/.local/bin/atomcode"
    ]
    if ($nu.os-info.name == "windows") {
      let candidates_win = [
        $"($env.LOCALAPPDATA)\\AtomCode\\atomcode.exe"
      ]
      $candidates_win
    } else {
      $candidates
    } | where ($it | path exists) | first
  })

  let bin_dir = (if ($bin | is-not-empty) { $bin | path dirname } else { "" })

  # ---- detect data dir ----
  let data_dir = (if ($env.ATOMCODE_HOME? | is-not-empty) {
    $env.ATOMCODE_HOME
  } else if ($nu.os-info.name == "windows") {
    $"($env.USERPROFILE)\\.atomcode"
  } else {
    $"($env.HOME)/.atomcode"
  })

  # ---- resolve decisions ----
  # When can_prompt is false but we have flags, the flag branch is taken.
  # The else branch is only reached when can_prompt is true (guaranteed above).
  let do_g2 = (if $purge { true } else if $keep_data { false } else if $yes { false } else {
    interactive_prompt "g2"
  })
  let do_g3 = (if $purge { true } else if $keep_data { false } else if $yes { true } else {
    interactive_prompt "g3"
  })

  if not $yes and (not $purge) and (not $keep_data) {
    if not (interactive_prompt "continue") { print "aborted"; exit 1 }
  }

  # ---- plan ----
  print "Will remove (Group 1):"
  if ($bin | is-not-empty) { print $"  ($bin)" }
  if ($bin_dir | is-not-empty) {
    for f in ["atomcode.bak", ".atomcode.rolling", ".atomcode.download", ".atomcode.writable-probe"] {
      let p = $"($bin_dir)/($f)"
      if ($p | path exists) { print $"  ($p)" }
    }
  }

  # Check for Nushell config PATH additions
  let home_dir = ($env.HOME? | default ($env.USERPROFILE? | default ''))
  let nu_config = ($nu.env-path | default (if ($nu.os-info.name == "windows") { $"($env.APPDATA)/nushell/env.nu" } else { $"($home_dir)/.config/nushell/env.nu" }))
  if ($nu_config | path exists) {
    let has_atomcode = (open $nu_config | lines | any { |it| ($it | str trim | str starts-with "# Added by AtomCode installer") })
    if $has_atomcode { print $"  ($nu_config) (PATH line)" }
  }

  print ""
  if not $keep_data {
    let g2_label = (if $do_g2 { "Will remove" } else { "Keep" })
    print $"($g2_label) \(Group 2 - credentials\):"
    for f in $GROUP2_FILES {
      let p = $"($data_dir)/($f)"
      if ($p | path exists) { print $"  ($p)" }
    }
    print ""
    let g3_label = (if $do_g3 { "Will remove" } else { "Keep" })
    print $"($g3_label) \(Group 3 - state\):"
    for f in $GROUP3_FILES {
      let p = $"($data_dir)/($f)"
      if ($p | path exists) { print $"  ($p)" }
    }
    for d in $GROUP3_DIRS {
      let p = $"($data_dir)/($d)"
      if ($p | path exists) { print $"  ($p)" }
    }
    for pre in $GROUP3_PREFIXES {
      let pattern = ($data_dir | path join $"($pre)*" | str replace --all '\' '/')
      for entry in (glob $pattern) {
        print $"  ($entry)"
      }
    }
  }

  if $dry_run { exit 0 }

  # ---- execute (state -> credentials -> rc -> binary) ----
  if $do_g3 {
    for f in $GROUP3_FILES {
      let p = $"($data_dir)/($f)"
      rm --force $p
    }
    for d in $GROUP3_DIRS {
      let p = $"($data_dir)/($d)"
      rm --recursive --force $p
    }
    for pre in $GROUP3_PREFIXES {
      let pattern = ($data_dir | path join $"($pre)*" | str replace --all '\' '/')
      for entry in (glob $pattern) {
        rm --force $entry
      }
    }
  }
  if $do_g2 {
    for f in $GROUP2_FILES {
      let p = $"($data_dir)/($f)"
      rm --force $p
    }
  }
  # Try to remove data dir if empty
  try { rm $data_dir } catch {}

  # rc cleanup (Nushell config)
  if ($nu_config | path exists) {
    let content = (open $nu_config | lines | str trim)
    let has_atomcode_line = ($content | any { |it| ($it | str starts-with "# Added by AtomCode installer") })
    if $has_atomcode_line {
      # Backup
      cp $nu_config $"($nu_config).atomcode-uninstall.bak"
      # Remove lines added by installer (comment line + next PATH line)
      let filtered = ($content | reduce --fold [] { |acc, it|
        if ($it | str starts-with "# Added by AtomCode installer") {
          # Skip this line and the next non-empty line if it sets PATH
          $acc | append "SKIP_NEXT"
        } else if (($acc | last) == "SKIP_NEXT" and ($it | str starts-with "$env.PATH")) {
          # Remove the first item (SKIP_NEXT marker) and skip this line
          $acc | drop 1
        } else if (($acc | last) == "SKIP_NEXT") {
          # Remove the marker but keep this line
          ($acc | drop 1) | append $it
        } else {
          $acc | append $it
        }
      })
      $filtered | str join "\n" | save --force $nu_config
      print $"edited ($nu_config) (backup: ($nu_config).atomcode-uninstall.bak)"
    }
  }

  # binary
  if ($bin | is-not-empty) and (($bin | path exists)) {
    let bin_dir = ($bin | path dirname)
    try {
      rm --force $bin
      for f in ["atomcode.bak", ".atomcode.rolling", ".atomcode.download", ".atomcode.writable-probe"] {
        let p = $"($bin_dir)/($f)"
        rm --force $p
      }
    } catch {
      # If we can't delete, try sudo (Unix)
      if ($nu.os-info.name != "windows") {
        ^sudo rm -f $bin
        for f in ["atomcode.bak", ".atomcode.rolling", ".atomcode.download", ".atomcode.writable-probe"] {
          ^sudo rm -f $"($bin_dir)/($f)"
        }
      } else {
        print -e $"could not remove ($bin) — close any running atomcode.exe and re-run."
        exit 4
      }
    }
  }

  print "uninstall complete."
}

# --- interactive detection ---
def is_interactive [] {
  # Primary check: is stdin a terminal?  (Aligns with Rust `std::io::stdin().is_terminal()`)
  # This is the correct gate — `input` reads from fd 0; we only care whether that
  # fd is a terminal, not whether nu itself is in REPL mode.
  if ($nu.os-info.name == "windows") {
    # On Windows, use PowerShell's [Console]::IsInputRedirected.
    # PowerShell is a core OS component (available Win7+); the catch branch
    # handles the extremely rare case where it is missing.
    try {
      let redirected = (^powershell -NoProfile -Command "[Console]::IsInputRedirected" | str trim | str downcase)
      if $redirected == "true" { return false }
    } catch {
      # PowerShell unavailable — fall back to a rough heuristic.
      if not ($nu | get -o is-interactive | default false) {
        return false
      }
    }
  } else {
    # On Unix, test -t 0 checks whether fd 0 (stdin) is a terminal.
    try {
      let result = (^test -t 0 | complete)
      if $result.exit_code != 0 { return false }
    } catch {
      if not ($nu | get -o is-interactive | default false) {
        return false
      }
    }
  }

  # Belt-and-suspenders: also ensure stdout is a terminal.
  try { term size | ignore } catch { return false }

  true
}

# --- interactive prompts ---
def interactive_prompt [group: string] {
  match $group {
    "g2" => {
      let ans = (input "[Group 2] Remove credentials and global config? [y/N]: ")
      ($ans | str downcase | str starts-with "y")
    }
    "g3" => {
      let ans = (input "[Group 3] Remove local state and extensions? [Y/n]: ")
      not ($ans | str downcase | str starts-with "n")
    }
    "continue" => {
      let ans = (input "Continue? [y/N]: ")
      ($ans | str downcase | str starts-with "y")
    }
    _ => { false }
  }
}
