//! Policy for the Chrome/Edge download worker. The worker owns the async
//! handles. Each call computes one next effect from a fresh browser snapshot.
//! No cookies, URLs, filenames or host credentials enter the Wasm module.
#![crate_type = "cdylib"]

// Values are part of the worker ABI. The staged decisions are serialized as
// strings by the adapter so paused downloads survive extension upgrades.
#[derive(Debug, Copy, Clone, Eq, PartialEq)]
#[repr(u32)]
pub enum Step {
    Done,
    Ping,
    CheckOriginal,
    SaveResume,
    Pause,
    CheckPaused,
    SaveWaiting,
    Capture,
    Wait,
    Inspect,
    Status,
    Abort,
    Reconnect,
    SaveCancel,
    Restore,
    InspectOriginal,
    Cancel,
    Resume,
    CheckCancelled,
    Erase,
    Forget,
}

impl Step {
    fn decode(code: u32) -> Option<Self> {
        use Step::*;
        const STEPS: &[Step] = &[
            Done,
            Ping,
            CheckOriginal,
            SaveResume,
            Pause,
            CheckPaused,
            SaveWaiting,
            Capture,
            Wait,
            Inspect,
            Status,
            Abort,
            Reconnect,
            SaveCancel,
            Restore,
            InspectOriginal,
            Cancel,
            Resume,
            CheckCancelled,
            Erase,
            Forget,
        ];
        STEPS.get(code as usize).copied()
    }
}

#[derive(Debug, Copy, Clone, Eq, PartialEq)]
#[repr(u32)]
pub enum Reply {
    Other,
    Installed,
    Pending,
    Accepted,
    Offline,
}

#[derive(Clone, Copy)]
struct Download(u32);
impl Download {
    const ACTIVE: u32 = 1;
    const PAUSED: u32 = 2;
    const PRIVATE: u32 = 4;
    const FROM_EXTENSION: u32 = 8;
    const UNSAFE: u32 = 16;
    const WEB: u32 = 32;
    const USER_CANCELLED: u32 = 64;

    fn has(self, flag: u32) -> bool {
        self.0 & flag != 0
    }
    fn eligible(self) -> bool {
        self.has(Self::ACTIVE)
            && self.has(Self::WEB)
            && !self.has(Self::PRIVATE | Self::FROM_EXTENSION | Self::UNSAFE)
    }
    fn available(self) -> bool {
        self.eligible() && !self.has(Self::PAUSED)
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn begin(flags: u32, enabled: bool) -> Step {
    if enabled && Download(flags).available() {
        Step::Ping
    } else {
        Step::Done
    }
}

// Only an explicit acceptance may take the download away from Chrome.
fn resolve(reply: u32) -> Step {
    if reply == Reply::Accepted as u32 {
        Step::SaveCancel
    } else {
        Step::Restore
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn advance(step: u32, flags: u32, reply: u32, expired: bool, cancel: bool) -> Step {
    use Step::*;
    let item = Download(flags);
    let Some(step) = Step::decode(step) else {
        return Done;
    };
    match step {
        Done | Forget => Done,
        Ping if reply == Reply::Installed as u32 => CheckOriginal,
        Ping => Done,
        CheckOriginal if item.available() => SaveResume,
        CheckOriginal => Done,
        // An interruption between the pause and the capture must default
        // to resume. Persist that intent before changing the original.
        SaveResume => Pause,
        Pause => CheckPaused,
        CheckPaused if item.eligible() && item.has(Download::PAUSED) => SaveWaiting,
        CheckPaused => Restore,
        SaveWaiting => Capture,
        Capture | Status if reply == Reply::Pending as u32 => Wait,
        Capture | Status | Abort if reply == Reply::Offline as u32 => Reconnect,
        Capture | Status | Abort | Reconnect => resolve(reply),
        Wait => Inspect,
        Inspect if item.eligible() && item.has(Download::PAUSED) && !expired => Status,
        Inspect => Abort,
        SaveCancel | Restore => InspectOriginal,
        InspectOriginal if !item.has(Download::ACTIVE) => Forget,
        InspectOriginal if cancel => Cancel,
        InspectOriginal if item.has(Download::PAUSED) => Resume,
        InspectOriginal => Forget,
        Cancel => CheckCancelled,
        CheckCancelled if item.has(Download::USER_CANCELLED) => Erase,
        CheckCancelled | Erase | Resume => Forget,
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn recover(waiting: bool) -> Step {
    if waiting {
        Step::Status
    } else {
        Step::InspectOriginal
    }
}

#[unsafe(no_mangle)]
pub extern "C" fn should_reload(
    a: u32,
    b: u32,
    c: u32,
    x: u32,
    y: u32,
    z: u32,
    busy: bool,
) -> bool {
    !busy && (x, y, z) > (a, b, c)
}

#[cfg(test)]
mod tests {
    use super::*;
    use Step::*;
    const VALID: u32 = Download::WEB | Download::ACTIVE;
    const HELD: u32 = VALID | Download::PAUSED;
    fn next(step: Step, item: u32, answer: Reply) -> Step {
        advance(step as u32, item, answer as u32, false, false)
    }
    #[test]
    fn numeric_codes_match_steps() {
        for n in 0..=Forget as u32 {
            assert_eq!(Step::decode(n).unwrap() as u32, n)
        }
        assert!(Step::decode(100).is_none());
    }
    #[test]
    fn never_capture_a_private_or_unsafe_download() {
        for flag in [
            Download::PRIVATE,
            Download::UNSAFE,
            Download::FROM_EXTENSION,
        ] {
            assert_eq!(begin(VALID | flag, true), Done);
            assert_eq!(next(CheckOriginal, VALID | flag, Reply::Other), Done);
            assert_eq!(next(CheckPaused, HELD | flag, Reply::Other), Restore);
            assert_eq!(next(Inspect, HELD | flag, Reply::Other), Abort);
        }
    }
    #[test]
    fn recheck_after_ping_and_before_capture() {
        assert_eq!(begin(HELD, true), Done);
        assert_eq!(begin(VALID, false), Done);
        assert_eq!(next(Ping, VALID, Reply::Offline), Done);
        assert_eq!(next(CheckOriginal, HELD, Reply::Installed), Done);
        assert_eq!(next(CheckPaused, VALID, Reply::Other), Restore);
    }
    #[test]
    fn a_lost_acknowledgement_needs_one_last_check() {
        for stage in [Capture, Status, Abort] {
            assert_eq!(next(stage, HELD, Reply::Offline), Reconnect);
        }
        assert_eq!(next(Reconnect, HELD, Reply::Accepted), SaveCancel);
        assert_eq!(next(Reconnect, HELD, Reply::Offline), Restore);
    }
    #[test]
    fn deadline_or_manual_resume_aborts_the_review() {
        assert_eq!(next(Inspect, HELD, Reply::Pending), Status);
        assert_eq!(next(Inspect, VALID, Reply::Pending), Abort);
        assert_eq!(advance(Inspect as u32, HELD, 0, true, false), Abort);
    }
    #[test]
    fn persist_before_changing_browser_state() {
        assert_eq!(next(CheckOriginal, VALID, Reply::Other), SaveResume);
        assert_eq!(next(SaveResume, VALID, Reply::Other), Pause);
        assert_eq!(next(Status, HELD, Reply::Accepted), SaveCancel);
        assert_eq!(recover(true), Status);
        assert_eq!(recover(false), InspectOriginal);
        assert_eq!(
            advance(InspectOriginal as u32, HELD, 0, false, true),
            Cancel
        );
        assert_eq!(
            advance(InspectOriginal as u32, HELD, 0, false, false),
            Resume
        );
        assert_eq!(next(CheckCancelled, 0, Reply::Other), Forget);
        assert_eq!(
            next(CheckCancelled, Download::USER_CANCELLED, Reply::Other),
            Erase
        );
    }
    #[test]
    fn updates_compare_components_numerically_and_wait_for_idle() {
        assert!(should_reload(2, 9, 9, 2, 10, 0, false));
        assert!(!should_reload(2, 9, 9, 2, 10, 0, true));
        assert!(!should_reload(2, 9, 9, 2, 9, 9, false));
        assert!(!should_reload(2, 9, 9, 1, 99, 99, false));
    }
}
