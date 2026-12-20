//! Hidden `SSH_ASKPASS` entrypoint used by spawned OpenSSH processes.
//!
//! The password travels only through process environment variables and is
//! never written to disk. The application binary exits immediately in this
//! mode instead of starting the GUI.

const ASKPASS_MODE_ENV: &str = "HARDWARE_WORKBENCH_SSH_ASKPASS";
const ASKPASS_PASSWORD_ENV: &str = "HARDWARE_WORKBENCH_SSH_PASSWORD";

/// If this process was spawned by OpenSSH as an askpass helper, answer the
/// password prompt and terminate the process. Returns only for normal startup.
pub(crate) fn maybe_run_askpass() -> bool {
    if std::env::var(ASKPASS_MODE_ENV).ok().as_deref() != Some("1") {
        return false;
    }
    let prompt_args: Vec<String> = std::env::args().skip(1).collect();
    if !is_password_prompt(&prompt_args) {
        std::process::exit(1);
    }
    let password = std::env::var(ASKPASS_PASSWORD_ENV).unwrap_or_default();
    let mut stdout = std::io::stdout();
    let written = std::io::Write::write_all(&mut stdout, password.as_bytes())
        .and_then(|_| std::io::Write::write_all(&mut stdout, b"\n"))
        .and_then(|_| std::io::Write::flush(&mut stdout));
    std::process::exit(if written.is_ok() { 0 } else { 1 });
}

fn is_password_prompt(args: &[String]) -> bool {
    args.iter().any(|arg| {
        let lower = arg.to_ascii_lowercase();
        lower.contains("password") || lower.contains("passphrase")
    })
}

#[cfg(test)]
mod tests {
    use super::is_password_prompt;

    #[test]
    fn only_answers_password_prompts() {
        assert!(is_password_prompt(&[
            "root@172.18.30.90's password: ".into()
        ]));
        assert!(is_password_prompt(&["(root@host) Password:".into()]));
        assert!(is_password_prompt(&["Enter passphrase for key:".into()]));
        assert!(!is_password_prompt(&["Verification code:".into()]));
        assert!(!is_password_prompt(&[]));
    }
}
