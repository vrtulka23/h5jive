use crate::platform::dialogs::show_error_dialog;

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
}
