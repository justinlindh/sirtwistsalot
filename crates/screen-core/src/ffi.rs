//! The core for C. `include/screen_core.h` is made from this file.
//!
//! There is one screen per program, so there is one core, and no pointer to it that C could get wrong.
#![allow(unsafe_code)] // C can't be called, or call, without it. Nothing outside this file needs any.

use core::cell::UnsafeCell;
use core::ffi::{CStr, c_char};
use core::slice;
use core::sync::atomic::{AtomicBool, Ordering};

use twist_screen::{List, Name};

use crate::{Core, Look, RowLook, ScreenAct, ScreenFlash, ScreenList};

/// C passes numbers, and could pass one that no act has.
const fn act_of(number: u8) -> Option<ScreenAct> {
    use ScreenAct as A;
    const ALL: [A; 56] = [
        A::GoHome,
        A::GoPractice,
        A::GoTimer,
        A::GoPlay,
        A::OpenSettings,
        A::OpenWifi,
        A::OpenPart,
        A::OpenPick,
        A::OpenTimes,
        A::OpenPatterns,
        A::OpenFamous,
        A::OpenRace,
        A::OpenPuppet,
        A::OpenYourself,
        A::OpenDuel,
        A::OpenTime,
        A::Solve,
        A::Scramble,
        A::Pattern,
        A::Speed,
        A::Stop,
        A::Word,
        A::Rest,
        A::Race,
        A::Level,
        A::Cubes,
        A::OtherCube,
        A::Skip,
        A::Puppet,
        A::Duel,
        A::SecondCube,
        A::LeaveDuel,
        A::Delete,
        A::Undo,
        A::Session,
        A::NewSession,
        A::Again,
        A::Stage,
        A::Set,
        A::NextCase,
        A::Which,
        A::Case,
        A::ClearCases,
        A::UseOwnNet,
        A::Way,
        A::Group,
        A::FamousSolve,
        A::AddSolve,
        A::Notice,
        A::Surprise,
        A::Watch,
        A::Slow,
        A::Fast,
        A::Beat,
        A::Repeat,
        A::Other,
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

/// One of two fingers came down on the page of a duel, in its left half 0 or right half 1. `on_clock` if it's on
/// the large area with the time. True if it was for a clock. Then call `screen_lift_half` once it lifts, and
/// none of the other functions for touches.
#[unsafe(no_mangle)]
pub extern "C" fn screen_press_half(now: u64, finger: u8, half: u8, on_clock: bool) -> bool {
    with(false, |core| core.press_half(now, finger.into(), half.into(), on_clock))
}

#[unsafe(no_mangle)]
pub extern "C" fn screen_lift_half(now: u64, finger: u8) {
    with((), |core| core.lift_half(now, finger.into()));
}

/// The finger is gone without having lifted.
#[unsafe(no_mangle)]
pub extern "C" fn screen_lose_finger() {
    with((), Core::lose_finger);
}

/// Something was tapped. `act` is a `ScreenAct`. For an entry of a list, `revision` and `index` say which one
/// was drawn there, and otherwise they are 0.
#[unsafe(no_mangle)]
pub extern "C" fn screen_act(now: u64, act: u8, revision: u16, index: u16) {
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

/// Fills in one row of a list, which is a `ScreenList`. Returns false if it isn't here yet, or there is none.
/// If there is one, it's on its way from then on, and `Look.rows` changes once it's here.
///
/// # Safety
/// `row` is NULL or points to a `RowLook` that can be written.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn screen_row(now: u64, list: u8, index: u16, row: *mut RowLook) -> bool {
    let list = match list {
        l if l == ScreenList::Patterns as u8 => List::Patterns,
        l if l == ScreenList::Speeds as u8 => List::Speeds,
        l if l == ScreenList::Sessions as u8 => List::Sessions,
        l if l == ScreenList::Times as u8 => List::Times,
        l if l == ScreenList::Cases as u8 => List::Cases,
        l if l == ScreenList::Groups as u8 => List::Groups,
        l if l == ScreenList::Solves as u8 => List::Solves,
        _ => return false,
    };
    let Some(found) = with(None, |core| core.row(now, list, index)) else { return false };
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
    use crate::{ScreenPage, words};

    #[test]
    fn numbers_stand_for_their_own_act_or_for_none() {
        for number in 0..=u8::MAX {
            assert_eq!(act_of(number).map(|a| a as u8), (number <= ScreenAct::Other as u8).then_some(number));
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
                assert!(!screen_row(10, list, 0, core::ptr::null_mut()));
            }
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
