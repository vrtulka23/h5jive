use std::ffi::OsString;
use std::process::Command;

const DIALOG_TITLE: &str = "H5Jive error";

pub(crate) fn report_startup_error(error: &dyn std::error::Error) {
    let message = error_chain(error);
    eprintln!("{DIALOG_TITLE}:\n{message}");
    if !show_error_dialog(DIALOG_TITLE, &message) {
        eprintln!("Could not open a graphical error dialog.");
    }
}

fn error_chain(error: &dyn std::error::Error) -> String {
    let mut message = error.to_string();
    let mut source = error.source();
    let mut previous = message.clone();
    while let Some(cause) = source {
        let cause_message = cause.to_string();
        if cause_message == previous {
            break;
        }
        message.push_str("\n\nCaused by: ");
        message.push_str(&cause_message);
        previous = cause_message;
        source = cause.source();
    }
    message
}

#[derive(Debug, PartialEq, Eq)]
struct DialogCommand {
    program: &'static str,
    args: Vec<OsString>,
    env: Vec<(&'static str, OsString)>,
}

impl DialogCommand {
    fn run(&self) -> bool {
        let mut command = Command::new(self.program);
        command.args(&self.args);
        for (name, value) in &self.env {
            command.env(name, value);
        }
        #[cfg(target_os = "windows")]
        {
            use std::os::windows::process::CommandExt;

            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            command.creation_flags(CREATE_NO_WINDOW);
        }
        command.status().is_ok_and(|status| status.success())
    }
}

fn show_error_dialog(title: &str, message: &str) -> bool {
    dialog_commands(title, message)
        .into_iter()
        .any(|command| command.run())
}

#[cfg(target_os = "macos")]
fn dialog_commands(title: &str, message: &str) -> Vec<DialogCommand> {
    const SCRIPT: &str = r#"on run argv
display dialog (item 1 of argv) with title (item 2 of argv) buttons {"OK"} default button "OK" with icon stop
end run"#;
    vec![DialogCommand {
        program: "osascript",
        args: ["-e", SCRIPT, "--", message, title]
            .into_iter()
            .map(OsString::from)
            .collect(),
        env: Vec::new(),
    }]
}

#[cfg(target_os = "windows")]
fn dialog_commands(title: &str, message: &str) -> Vec<DialogCommand> {
    const SCRIPT: &str = "Add-Type -AssemblyName PresentationFramework; [System.Windows.MessageBox]::Show($env:H5JIVE_ERROR_MESSAGE, $env:H5JIVE_ERROR_TITLE, 'OK', 'Error') | Out-Null";
    ["powershell.exe", "pwsh.exe"]
        .into_iter()
        .map(|program| DialogCommand {
            program,
            args: ["-NoProfile", "-NonInteractive", "-STA", "-Command", SCRIPT]
                .into_iter()
                .map(OsString::from)
                .collect(),
            env: vec![
                ("H5JIVE_ERROR_MESSAGE", OsString::from(message)),
                ("H5JIVE_ERROR_TITLE", OsString::from(title)),
            ],
        })
        .collect()
}

#[cfg(all(unix, not(target_os = "macos")))]
fn dialog_commands(title: &str, message: &str) -> Vec<DialogCommand> {
    vec![
        DialogCommand {
            program: "zenity",
            args: [
                "--error",
                "--no-markup",
                "--title",
                title,
                "--text",
                message,
            ]
            .into_iter()
            .map(OsString::from)
            .collect(),
            env: Vec::new(),
        },
        DialogCommand {
            program: "kdialog",
            args: ["--title", title, "--error", message]
                .into_iter()
                .map(OsString::from)
                .collect(),
            env: Vec::new(),
        },
        DialogCommand {
            program: "xmessage",
            args: ["-center", "-title", title, message]
                .into_iter()
                .map(OsString::from)
                .collect(),
            env: Vec::new(),
        },
    ]
}

#[cfg(not(any(target_os = "macos", target_os = "windows", unix)))]
fn dialog_commands(_title: &str, _message: &str) -> Vec<DialogCommand> {
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::fmt;

    #[derive(Debug)]
    struct Inner;

    impl fmt::Display for Inner {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("invalid viewer setting")
        }
    }

    impl std::error::Error for Inner {}

    #[derive(Debug)]
    struct Outer(Inner);

    impl fmt::Display for Outer {
        fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
            formatter.write_str("DIPL parse failed")
        }
    }

    impl std::error::Error for Outer {
        fn source(&self) -> Option<&(dyn std::error::Error + 'static)> {
            Some(&self.0)
        }
    }

    #[test]
    fn startup_error_includes_causes() {
        assert_eq!(
            error_chain(&Outer(Inner)),
            "DIPL parse failed\n\nCaused by: invalid viewer setting"
        );
    }

    #[test]
    fn startup_dialog_uses_platform_prompt_arguments() {
        let commands = dialog_commands("H5Jive error", "DIPL parse failed");
        assert!(!commands.is_empty());
        #[cfg(target_os = "macos")]
        {
            assert_eq!(commands[0].program, "osascript");
            assert_eq!(commands[0].args[3], OsString::from("DIPL parse failed"));
            assert_eq!(commands[0].args[4], OsString::from("H5Jive error"));
        }
        #[cfg(target_os = "windows")]
        {
            assert_eq!(commands[0].program, "powershell.exe");
            assert_eq!(
                commands[0].env[0],
                ("H5JIVE_ERROR_MESSAGE", OsString::from("DIPL parse failed"))
            );
        }
        #[cfg(all(unix, not(target_os = "macos")))]
        {
            assert_eq!(commands[0].program, "zenity");
            assert!(commands[0]
                .args
                .contains(&OsString::from("DIPL parse failed")));
        }
    }
}
