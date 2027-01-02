//! Terminal and remote-desktop executables whose paste goes through the terminal shortcut key.
//!
//! The list lives in the settings so users can add an app the defaults miss; matching only ever
//! looks at the executable basename, never at a window title, path or URL.

/// The list the settings page starts with; the user can edit it there.
pub fn default_terminal_processes() -> Vec<String> {
    [
        "windowsterminal.exe",
        "windowsterminalpreview.exe",
        "wt.exe",
        "conhost.exe",
        "openconsole.exe",
        "powershell.exe",
        "pwsh.exe",
        "cmd.exe",
        "mintty.exe",
        "putty.exe",
        "kitty.exe",
        "wezterm-gui.exe",
        "alacritty.exe",
        "tabby.exe",
        "securecrt.exe",
        "xshell.exe",
        "mobaxterm.exe",
        "termius.exe",
        "finalshell.exe",
        "windterm.exe",
        "rustdesk.exe",
        "mstsc.exe",
        "msrdc.exe",
        "emacs.exe",
        "runemacs.exe",
        "emacs-unicode.exe",
    ]
    .into_iter()
    .map(str::to_string)
    .collect()
}

/// Cleans a user-entered executable name: `C:\Tools\emacs-29.4` and `emacs-29.4` both become
/// `emacs-29.4.exe`.
pub fn normalize_terminal_process_entry(raw: &str) -> Option<String> {
    let name = raw.trim().trim_matches(['"', '\'']);
    let name = name.rsplit(['\\', '/']).next().unwrap_or(name).trim();
    if name.is_empty() {
        return None;
    }
    Some(if name.to_ascii_lowercase().ends_with(".exe") { name.to_string() } else { format!("{name}.exe") })
}

/// Whether a runtime executable basename belongs to the user's terminal process list.
/// Paths and URLs never match, even when their tail copies a listed name.
pub fn is_terminal_process_name(executable: &str, processes: &[String]) -> bool {
    let name = executable.trim();
    if name.is_empty() || name.contains(['\\', '/']) {
        return false;
    }
    processes
        .iter()
        .any(|p| normalize_terminal_process_entry(p).is_some_and(|entry| entry.eq_ignore_ascii_case(name)))
}
