//! The core for C. `include/screen_core.h` is made from this file.
//!
//! There is one screen per program, so there is one core, and no pointer to it that C could get wrong.
#![allow(unsafe_code)] // C can't be called, or call, without it. Nothing outside this file needs any.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char};
use core::slice;
use core::sync::atomic::{AtomicBool, Ordering};

use twist_screen::{List, Name};

use crate::{Core, Look, ScreenAct, ScreenFlash, ScreenList, SolveRow, words};

/// C passes numbers, and could pass one that no act has.
const fn act_of(number: u8) -> Option<ScreenAct> {
    use ScreenAct as A;
    const ALL: [A; 22] = [
        A::OpenMore,
        A::OpenPatterns,
        A::OpenSpeed,
        A::OpenTimes,
        A::OpenConnect,
        A::Back,
        A::Solve,
        A::Scramble,
        A::Pattern,
        A::Speed,
        A::Stop,
        A::Dismiss,
        A::OpenTimer,
        A::OpenYours,
        A::OpenHealth,
        A::Rest,
        A::Race,
        A::DeleteLast,
        A::Delete,
        A::Undo,
        A::OpenSessions,
        A::Session,
    ];
    let number = number as usize;
    if number < ALL.len() { Some(ALL[number]) } else { None }
}

struct Shared {
    taken: AtomicBool,
    core: UnsafeCell<Core>,
}

// SAFETY: `with` is the only way to the core, and it lets one caller in at a time.
unsafe impl Sync for Shared {}

static SHARED: Shared = Shared { taken: AtomicBool::new(false), core: UnsafeCell::new(Core::new()) };

/// Runs `f` on the core. A call from a second task while the first is still in here does nothing and
/// returns `busy`.
fn with<R>(busy: R, f: impl FnOnce(&mut Core) -> R) -> R {
    if SHARED.taken.swap(true, Ordering::Acquire) {
        return busy;
    }
    // SAFETY: `taken` was false and is true now, so no other reference to the core exists until it is
    // false again. `f` can't keep one, since its result doesn't borrow.
    let result = f(unsafe { &mut *SHARED.core.get() });
    SHARED.taken.store(false, Ordering::Release);
    result
}

/// Begins afresh. `version` is the program's own, or NULL. `chip` is the chip's revision times 100, or 0
/// where there is none to update. `now` is in milliseconds here and everywhere, and must not go back.
///
/// # Safety
/// `version` is NULL or points to text that ends in a zero.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn screen_start(now: u64, version: *const c_char, chip: u16) {
    let mut name = Name::new();
    if !version.is_null() {
        // SAFETY: the caller promises that the text ends in a zero.
        let text = unsafe { CStr::from_ptr(version) };
        for c in text.to_str().unwrap_or_default().chars() {
            if name.push(c).is_err() {
                break;
            }
        }
    }
    with((), |core| core.start(now, name, chip));
}

/// Lets the Pi replace the program. Call it after `screen_start`. Without it every update is turned down.
/// `on_trial` if the program runs for the first time after an update, and has yet to prove itself.
///
/// # Safety
/// `flash` is NULL or points to a `ScreenFlash`, with functions that can be called at any later time.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn screen_allow_updates(now: u64, flash: *const ScreenFlash, on_trial: bool) {
    // SAFETY: the caller promises that it is NULL or can be read. It is copied during this call.
    if let Some(flash) = unsafe { flash.as_ref() } {
        with((), |core| core.allow_updates(now, *flash, on_trial));
    }
}

/// Call this at least ten times a second.
#[unsafe(no_mangle)]
pub extern "C" fn screen_tick(now: u64) {
    with((), |core| core.tick(now));
}

/// Takes bytes from the Pi, in pieces of any size.
///
/// # Safety
/// `bytes` points to `len` readable bytes, or `len` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn screen_receive(now: u64, bytes: *const u8, len: usize) {
    if bytes.is_null() || len == 0 {
        return;
    }
    // SAFETY: the caller promises that these bytes can be read. They are only read during this call.
    let bytes = unsafe { slice::from_raw_parts(bytes, len) };
    with((), |core| core.receive(now, bytes));
}

/// Moves bytes for the Pi into `into`, at most `len`, and returns how many. Call it after each of the others
/// until it returns 0.
///
/// # Safety
/// `into` points to `len` bytes that can be written and hold some value already, or `len` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn screen_send(into: *mut u8, len: usize) -> usize {
    if into.is_null() || len == 0 {
        return 0;
    }
    // SAFETY: the caller promises that these bytes can be written, and nobody else has them meanwhile.
    let into = unsafe { slice::from_raw_parts_mut(into, len) };
    with(0, |core| core.take(into))
}

/// A finger came down. If this returns false, the pages must not hear of this touch.
#[unsafe(no_mangle)]
pub extern "C" fn screen_press(now: u64) -> bool {
    with(false, |core| core.press(now))
}

/// The finger lifted. Call it before the pages hear of it.
#[unsafe(no_mangle)]
pub extern "C" fn screen_lift(now: u64) {
    with((), |core| core.lift(now));
}

/// The finger is gone without having lifted.
#[unsafe(no_mangle)]
pub extern "C" fn screen_lose_finger() {
    with((), Core::lose_finger);
}

/// Something was tapped. `act` is a `ScreenAct`. For an entry of a list, `revision` and `index` say which one
/// was drawn there, and otherwise they are 0.
#[unsafe(no_mangle)]
pub extern "C" fn screen_act(now: u64, act: u8, revision: u16, index: u8) {
    if let Some(act) = act_of(act) {
        with((), |core| core.act(now, act, revision, index));
    }
}

/// Fills in what the pages show.
///
/// # Safety
/// `look` is NULL or points to a `Look` that can be written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn screen_look(now: u64, look: *mut Look) {
    if look.is_null() {
        return;
    }
    // C may not have filled it in yet, so it gets a value before there is a reference to it.
    // SAFETY: the caller promises that it can be written, and nobody else has it meanwhile.
    let look = unsafe {
        look.write(Look::EMPTY);
        &mut *look
    };
    with((), |core| core.look(now, look));
}

/// Writes the name of an entry into `name`, with a zero at the end. `list` is a `ScreenList`. Returns false
/// if there is no such entry.
///
/// # Safety
/// `name` points to `len` bytes that can be written and hold some value already, or `len` is 0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn screen_entry(list: u8, index: u8, name: *mut u8, len: usize) -> bool {
    let list = match list {
        l if l == ScreenList::Patterns as u8 => List::Patterns,
        l if l == ScreenList::Speeds as u8 => List::Speeds,
        l if l == ScreenList::Sessions as u8 => List::Sessions,
        _ => return false,
    };
    if name.is_null() || len == 0 {
        return false;
    }
    // SAFETY: the caller promises that these bytes can be written, and nobody else has them meanwhile.
    let name = unsafe { slice::from_raw_parts_mut(name, len) };
    with(false, |core| {
        let entry = core.entry(list, index);
        words::copy(name, entry.unwrap_or_default());
        entry.is_some()
    })
}

/// Fills in one of the last times that were taken by hand. Returns false if there is no such entry.
///
/// # Safety
/// `row` is NULL or points to a `SolveRow` that can be written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn screen_solve(index: u8, row: *mut SolveRow) -> bool {
    let Some(found) = with(None, |core| core.solve(index)) else { return false };
    if row.is_null() {
        return false;
    }
    // SAFETY: the caller promises that it can be written, and nobody else has it meanwhile.
    unsafe { row.write(found) };
    true
}

/// Nothing here should ever panic. If it does, the board restarts and the page in the browser stops.
#[cfg(all(feature = "panic-handler", not(test)))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo) -> ! {
    unsafe extern "C" {
        fn abort() -> !;
    }
    // SAFETY: it takes nothing and never returns. Every C library has it.
    unsafe { abort() }
}

#[cfg(test)]
mod tests {
    extern crate std;

    use std::string::ToString;

    use super::*;
    use crate::ScreenPage;

    #[test]
    fn numbers_stand_for_their_own_act_or_for_none() {
        for number in 0..=u8::MAX {
            assert_eq!(
                act_of(number).map(|a| a as u8),
                (number <= ScreenAct::Session as u8).then_some(number)
            );
        }
    }

    /// One test for all functions, since they share one core.
    #[test]
    fn c_can_call_everything_with_anything() {
        let mut look = Look::EMPTY;
        let mut bytes = [0xAA; 64];
        // SAFETY: every pointer is NULL or to something of the given size.
        unsafe {
            screen_start(0, core::ptr::null(), 0);
            screen_start(0, c"a version that is far too long to fit into its place".as_ptr(), 301);
            screen_receive(0, core::ptr::null(), 5);
            screen_receive(0, [0, 1, 2, 0].as_ptr(), 4);
            screen_tick(10);
            screen_allow_updates(10, core::ptr::null(), true);
            screen_allow_updates(10, &ScreenFlash::default(), true);
            assert_eq!(screen_send(core::ptr::null_mut(), 9), 0);
            let sent = screen_send(bytes.as_mut_ptr(), bytes.len());
            assert!(sent > 32 && bytes[0] == 0 && bytes[sent - 1] == 0);
            assert_eq!(screen_send(bytes.as_mut_ptr(), bytes.len()), 0);
            screen_look(10, core::ptr::null_mut());
            screen_look(10, &mut look);
            assert_eq!(look.page, ScreenPage::Startup);
            for list in 0..=u8::MAX {
                assert!(!screen_entry(list, 0, bytes.as_mut_ptr(), bytes.len()));
            }
            assert!(!screen_entry(0, 0, core::ptr::null_mut(), 3));
            assert!(!screen_solve(0, core::ptr::null_mut()));
        }
        screen_lift(10);
        screen_lose_finger();
        assert!(screen_press(10));
        for act in 0..=u8::MAX {
            screen_act(10, act, 1, 2);
        }
    }

    #[test]
    fn text_for_c_ends_in_a_zero_and_never_in_half_a_letter() {
        for (text, room, expected) in [
            ("abc", 4, "abc"),
            ("abcd", 4, "abc"),
            ("aé", 3, "a"),
            ("aé", 4, "aé"),
            ("a\0b\nc", 9, "a b c"),
            ("a", 1, ""),
            ("a", 0, ""),
        ] {
            let mut buffer = std::vec![0xFF; room];
            words::copy(&mut buffer, text);
            let end = buffer.iter().position(|b| *b == 0);
            assert_eq!(end.is_some(), room > 0);
            assert_eq!(std::str::from_utf8(&buffer[..end.unwrap_or(0)]).unwrap().to_string(), expected);
        }
    }
}
