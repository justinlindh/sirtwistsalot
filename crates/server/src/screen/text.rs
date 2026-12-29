//! Fits text into the screen's messages. Its fonts have the letters of most languages that use Latin ones.

use heapless::String;

fn push<const N: usize>(out: &mut String<N>, c: char) -> bool {
    match c {
        ' '..='~' | '\u{a0}'..='\u{17f}' | 'ơ' | 'Ơ' | 'ư' | 'Ư' | 'Ș'..='ț' | 'Ạ'..='ỹ' => {
            out.push(c).is_ok()
        }
        '“' | '”' => out.push('"').is_ok(),
        '‘' | '’' => out.push('\'').is_ok(),
        '–' | '—' => out.push('-').is_ok(),
        '…' => out.push_str("...").is_ok(),
        '\n' | '\t' => out.push(' ').is_ok(),
        _ => out.push('?').is_ok(),
    }
}

/// As much of a name as there is room for.
pub fn name<const N: usize>(text: &str) -> String<N> {
    let mut out = String::new();
    for c in text.chars() {
        if !push(&mut out, c) {
            break;
        }
    }
    out
}

/// The whole text, or else the whole sentences that there is room for, or else whole words.
pub fn sentences<const N: usize>(text: &str) -> String<N> {
    let mut out = String::new();
    if text.chars().all(|c| push(&mut out, c)) {
        return out;
    }
    if let Some(end) = out.rfind(". ") {
        out.truncate(end + 1);
        return out;
    }
    // Room for the dots, without cutting a letter in two.
    let most = (0..=N.saturating_sub(3)).rev().find(|n| out.is_char_boundary(*n)).unwrap_or(0);
    out.truncate(most.min(out.len()));
    out.truncate(out.rfind(' ').unwrap_or(out.len()));
    let _ = out.push_str("...");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn long_text_ends_after_a_sentence_or_a_word() {
        assert_eq!(sentences::<20>("Close the lid."), "Close the lid.");
        assert_eq!(sentences::<20>("Wait. Close the lid now."), "Wait.");
        assert_eq!(sentences::<20>("Close the lid and the lever"), "Close the lid...");
        assert_eq!(sentences::<9>("öööööööö"), "ööö...");
    }

    #[test]
    fn letters_that_the_screen_lacks_are_replaced() {
        assert_eq!(name::<32>("Für “schnell” … 速"), "Für \"schnell\" ... ?");
        assert_eq!(name::<4>("aöö"), "aö");
        assert_eq!(name::<32>("Kolasiński, Nguyễn, Șerban"), "Kolasiński, Nguyễn, Șerban");
    }
}
