//! What the user is told about the Wi-Fi.

use twist_api::Problem;

use crate::radio::JoinError;

fn problem(code: &str, message: impl Into<String>, fix: &str) -> Problem {
    Problem { code: code.into(), message: message.into(), fix: (!fix.is_empty()).then(|| fix.into()) }
}

pub fn failed(name: &str, why: JoinError) -> Problem {
    match why {
        JoinError::WrongPassword => {
            problem("wifi_password", format!("The password for \"{name}\" is wrong."), "Type it again.")
        }
        JoinError::OutOfReach => problem(
            "wifi_out_of_reach",
            format!("\"{name}\" is out of reach."),
            "Check that it's on, or move the machine closer to it.",
        ),
        JoinError::NoAddress => problem(
            "wifi_no_address",
            format!("\"{name}\" let the machine in, but gave it no address."),
            "Restart that router, or choose another network.",
        ),
        JoinError::Refused => problem(
            "wifi_refused",
            format!("\"{name}\" didn't let the machine in."),
            "Check the password, then try again.",
        ),
    }
}

pub fn own_failed() -> Problem {
    problem(
        "wifi_own_failed",
        "The machine couldn't open its own network.",
        "Try again, or switch it off and on.",
    )
}

pub fn not_kept(name: &str) -> Problem {
    problem(
        "wifi_not_kept",
        format!("The machine is on \"{name}\" now, but couldn't save it."),
        "After switching off and on, choose it again.",
    )
}

pub fn busy() -> Problem {
    problem("busy", "The machine is trying a network already.", "Wait until it's done.")
}

pub fn missing() -> Problem {
    problem("wifi_missing", "The machine's Wi-Fi doesn't answer.", "Switch the machine off and on.")
}

pub fn in_use() -> Problem {
    problem("wifi_in_use", "The machine is on this network now.", "Choose another one first.")
}

pub fn not_possible(name: &str) -> Problem {
    problem(
        "wifi_not_possible",
        format!("\"{name}\" wants more than a password, and the machine can't do that."),
        "Choose another network.",
    )
}

pub fn bad_name() -> Problem {
    problem("invalid_wifi", "That isn't the name of a network.", "It has 1 to 32 letters.")
}

pub fn needs_password(name: &str) -> Problem {
    problem("invalid_wifi", format!("\"{name}\" needs a password."), "Type it, then connect.")
}

pub fn bad_password() -> Problem {
    problem("invalid_wifi", "A Wi-Fi password has 8 to 63 letters.", "Check it, then try again.")
}
