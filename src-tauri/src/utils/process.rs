use std::process::Command;

/// Creates a new Command with Windows-specific configuration to hide console windows.
/// On Windows, this prevents the "terminal opening" issue that users report during
/// FFmpeg operations (normalization, video creation, etc.).
pub fn create_hidden_command<S: AsRef<std::ffi::OsStr>>(program: S) -> Command {
    #[allow(unused_mut)] // mut needed for Windows-specific creation_flags() call
    #[allow(clippy::disallowed_methods)] // the one place allowed to build a Command
    let mut cmd = Command::new(program);
    
    // On Windows, set CREATE_NO_WINDOW flag to prevent console window from appearing
    #[cfg(target_os = "windows")]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000); // CREATE_NO_WINDOW
    }
    
    cmd
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_create_hidden_command() {
        // Test that the function creates a command without panicking
        let cmd = create_hidden_command("echo");
        assert_eq!(cmd.get_program(), "echo");
    }

    /// Clippy (clippy.toml) only sees the code compiled for the host, so this also reads
    /// the Windows-only blocks when tests run elsewhere.
    #[test]
    fn no_command_is_built_outside_this_module() {
        fn scan(dir: &std::path::Path, offenders: &mut Vec<String>) {
            for entry in std::fs::read_dir(dir).unwrap() {
                let path = entry.unwrap().path();
                if path.is_dir() {
                    scan(&path, offenders);
                } else if !path.ends_with("utils/process.rs")
                    && std::fs::read_to_string(&path).unwrap().contains("Command::new(")
                {
                    offenders.push(path.display().to_string());
                }
            }
        }
        let mut offenders = Vec::new();
        scan(&std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("src"), &mut offenders);
        assert!(offenders.is_empty(), "use create_hidden_command instead: {offenders:?}");
    }
}
