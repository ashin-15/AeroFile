//! What both screens say about a transfer, so Linux and Android cannot drift apart.

use crate::{
    appearance::size_label,
    engine::{Device, Direction, Failure, Job, Phase, Transfer},
};
use std::time::Duration;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Tone {
    Active,
    Good,
    Attention,
}

pub fn tone(transfer: &Transfer) -> Tone {
    match transfer.phase {
        Phase::Saved => Tone::Good,
        Phase::Declined | Phase::Stopped | Phase::Failed(_) => Tone::Attention,
        _ => Tone::Active,
    }
}

pub fn title(transfer: &Transfer) -> String {
    let device = &transfer.device;
    let send = transfer.direction == Direction::Send;
    match &transfer.phase {
        Phase::Preparing => "Preparing to send".into(),
        Phase::Connecting => format!("Connecting to {device}"),
        Phase::Comparing => "Compare codes".into(),
        Phase::Waiting => format!("Waiting for {device} to accept"),
        Phase::Choosing => "Choosing a save location".into(),
        Phase::Transferring if send => format!("Sending to {device}"),
        Phase::Transferring => format!("Receiving from {device}"),
        Phase::Paused => "Paused on metered data".into(),
        Phase::Confirming if send => "All bytes sent".into(),
        Phase::Confirming => "Verifying and saving".into(),
        Phase::Saved => "Saved and verified".into(),
        Phase::Declined if send => format!("{device} declined"),
        Phase::Declined => "You declined the request".into(),
        Phase::Stopped if send => "Sending stopped".into(),
        Phase::Stopped => "Receiving stopped".into(),
        Phase::Failed(Failure::Unreachable) => format!("Could not reach {device}"),
        Phase::Failed(Failure::Lost) => "Transfer interrupted".into(),
        Phase::Failed(Failure::PeerStopped) => format!("{device} stopped the transfer"),
        Phase::Failed(Failure::SystemStopped) => "Android stopped the transfer".into(),
        Phase::Failed(Failure::Unverified) => "Pairing was not confirmed".into(),
        Phase::Failed(Failure::Other(_)) => "Transfer failed".into(),
    }
}

/// Grouped so two people can read it to each other.
pub fn code(code: &str) -> String {
    let mut grouped = String::new();
    for (i, c) in code.chars().enumerate() {
        if i != 0 && i % 4 == 0 {
            grouped.push(' ');
        }
        grouped.push(c);
    }
    grouped
}

pub fn request_title(from: &Device, files: usize) -> String {
    let plural = if files == 1 { "" } else { "s" };
    format!("{} wants to send {files} file{plural}", heading_name(from))
}

/// Shown while the sender compares codes, before anything about the files has arrived.
pub fn pairing_title(from: &Device) -> String {
    format!("{} wants to send files", heading_name(from))
}

/// A new device is called new under the heading, so the heading carries no mark.
fn heading_name(from: &Device) -> String {
    if from.new { from.name() } else { from.label() }
}

pub fn compare_prompt(new: bool) -> &'static str {
    if new {
        "New device. Check that both screens show"
    } else {
        "Check that both screens show"
    }
}

pub const PAIRING_WAIT: &str = "File names appear after the sender confirms the codes match.";

/// The file's name, or how many files there are.
pub fn subject(transfer: &Transfer) -> String {
    match transfer.files.as_slice() {
        [] => String::new(),
        [file] => file.name.clone(),
        files => format!("{} files", files.len()),
    }
}

pub fn detail(transfer: &Transfer) -> Option<String> {
    let device = &transfer.device;
    let send = transfer.direction == Direction::Send;
    let count = transfer.files.len();
    let selected = transfer
        .files
        .iter()
        .filter(|file| file.path.is_some())
        .count();
    let kept = match selected {
        _ if !send => String::new(),
        0 => String::new(),
        1 if count == 1 => " Your file is still selected.".into(),
        all if all == count => " Your files are still selected.".into(),
        1 => " The other file is still selected.".into(),
        rest => format!(" The other {rest} files are still selected."),
    };
    // A file counts only once the recipient confirms it, never because its bytes moved.
    let outcome = if transfer.saved > 0 {
        format!("{} of {count} files saved and verified.", transfer.saved)
    } else if send && transfer.total > 0 && transfer.done == transfer.total {
        format!("{device} did not confirm saving. Check there.")
    } else {
        "Nothing was saved.".into()
    };
    let again = match (&transfer.direction, count) {
        (Direction::Send, _) => "",
        (Direction::Receive, 1) => " Ask the sender to send it again to resume.",
        (Direction::Receive, _) => " Ask the sender to resume.",
    };
    Some(match &transfer.phase {
        Phase::Confirming if send => format!("Waiting for {device} to save and verify."),
        Phase::Saved if send => format!("{} sent to {device}", size_label(transfer.total)),
        Phase::Saved => format!("{} received from {device}", size_label(transfer.total)),
        Phase::Declined if send => format!("Nothing was sent.{kept}"),
        Phase::Declined => "Nothing was saved.".into(),
        Phase::Failed(Failure::Unreachable | Failure::Unverified) => {
            format!("Nothing was sent.{kept}")
        }
        Phase::Stopped | Phase::Failed(Failure::PeerStopped | Failure::SystemStopped) => {
            format!("{outcome}{kept}{again}")
        }
        Phase::Failed(Failure::Lost) => {
            format!("The connection ended. {outcome}{kept}{again}")
        }
        Phase::Failed(Failure::Other(error)) => {
            if kept.is_empty() {
                error.clone()
            } else {
                format!("{}.{kept}", error.trim_end_matches('.'))
            }
        }
        _ => return None,
    })
}

/// What to check when the other device cannot be reached.
pub fn hints(transfer: &Transfer) -> Vec<String> {
    if transfer.phase != Phase::Failed(Failure::Unreachable) {
        return Vec::new();
    }
    vec![
        format!(
            "On {}, open Receive and turn on receiving.",
            transfer.device
        ),
        "Put both devices on the same network.".into(),
        "If it runs Linux, allow port 41735 in its firewall.".into(),
    ]
}

/// The label of the button that starts a failed or stopped send again.
pub fn retry(transfer: &Transfer) -> Option<&'static str> {
    if !matches!(transfer.phase, Phase::Stopped | Phase::Failed(_)) {
        return None;
    }
    transfer.retry.as_ref().map(|job| match job {
        // An unreachable batch was never started, so there is nothing to resume yet.
        Job::Resume(_) if transfer.phase != Phase::Failed(Failure::Unreachable) => "Resume",
        _ => "Try again",
    })
}

pub fn bytes(transfer: &Transfer) -> String {
    format!(
        "{} of {}",
        size_label(transfer.done),
        size_label(transfer.total)
    )
}

pub fn time_left(left: Duration) -> String {
    match left.as_secs() {
        0..=4 => "A few seconds left".into(),
        seconds @ 5..=57 => format!("About {} seconds left", (seconds + 2) / 5 * 5),
        58..=89 => "About 1 minute left".into(),
        seconds => format!("About {} minutes left", (seconds + 30) / 60),
    }
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;
    use crate::engine::Item;

    fn files(names: &[&str]) -> Vec<Item> {
        names
            .iter()
            .map(|name| Item {
                name: (*name).into(),
                size: std::fs::metadata(name).unwrap().len(),
                path: Some((*name).into()),
            })
            .collect()
    }

    // Desktop receipt requirement: byte completion is not a verified save.
    #[test]
    fn full_progress_waits_for_confirmation() {
        let mut transfer = Transfer::sample(Direction::Send, "Studio", files(&["Cargo.toml"]));
        transfer.phase = Phase::Confirming;
        transfer.done = transfer.total;
        assert_eq!(title(&transfer), "All bytes sent");
        assert_eq!(tone(&transfer), Tone::Active);
        transfer.phase = Phase::Stopped;
        assert_eq!(
            detail(&transfer).unwrap(),
            "Studio did not confirm saving. Check there. Your file is still selected."
        );
    }

    // AeroFile plan, piece 1: a result names the files and device.
    #[test]
    fn both_directions_name_files_and_device_in_a_receipt() {
        for (direction, words) in [
            (Direction::Send, "sent to Studio"),
            (Direction::Receive, "received from Studio"),
        ] {
            let mut transfer =
                Transfer::sample(direction, "Studio", files(&["Cargo.toml", "README.md"]));
            transfer.phase = Phase::Saved;
            assert_eq!(title(&transfer), "Saved and verified");
            assert_eq!(tone(&transfer), Tone::Good);
            assert_eq!(subject(&transfer), "2 files");
            assert!(detail(&transfer).unwrap().ends_with(words));
        }
    }
}
