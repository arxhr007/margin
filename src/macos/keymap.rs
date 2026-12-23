//! Maps the Windows virtual-key codes used by the shared shortcut parser to Mac key codes.
//! `Ctrl` is Control, `Alt` is Option and `Win` is Command.

use super::sys::*;
use crate::keys;

/// The keys Apple keyboards send as special events (NX_KEYTYPE_* in IOKit's ev_keymap.h).
#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Media {
    VolumeUp = 0,
    VolumeDown = 1,
    BrightnessUp = 2,
    BrightnessDown = 3,
    Mute = 7,
    Play = 16,
    Next = 17,
    Previous = 18,
}

pub fn media_key(vk: u16) -> Option<Media> {
    Some(match vk {
        keys::VOLUME_UP => Media::VolumeUp,
        keys::VOLUME_DOWN => Media::VolumeDown,
        keys::VOLUME_MUTE => Media::Mute,
        keys::MEDIA_PLAY_PAUSE => Media::Play,
        keys::MEDIA_NEXT => Media::Next,
        keys::MEDIA_PREV => Media::Previous,
        _ => return None,
    })
}

/// Mac key codes of the letters A..Z, in alphabet order.
const LETTERS: [u16; 26] = [
    0, 11, 8, 2, 14, 3, 5, 4, 34, 38, 40, 37, 46, 45, 31, 35, 12, 15, 1, 17, 32, 9, 13, 7, 16, 6,
];
/// Mac key codes of the digits 0..9.
const DIGITS: [u16; 10] = [29, 18, 19, 20, 21, 23, 22, 26, 28, 25];
/// Mac key codes of F1..F20.
const FUNCTION: [u16; 20] = [122, 120, 99, 118, 96, 97, 98, 100, 101, 109, 103, 111, 105, 107, 113, 106, 64, 79, 80, 90];

/// The key code and the flags a real press of that key carries by itself.
pub fn vk_to_key(vk: u16) -> Option<(u16, u64)> {
    let arrow = FLAG_FN | FLAG_NUMPAD;
    Some(match vk {
        0x41..=0x5A => (LETTERS[(vk - 0x41) as usize], 0),
        0x30..=0x39 => (DIGITS[(vk - 0x30) as usize], 0),
        0x70..=0x83 => (FUNCTION[(vk - 0x70) as usize], FLAG_FN),
        0x08 => (51, 0),         // backspace, "delete" on a Mac keyboard
        0x09 => (48, 0),         // tab
        0x0D => (36, 0),         // return
        0x1B => (53, 0),         // esc
        0x20 => (49, 0),         // space
        0x21 => (116, FLAG_FN),  // page up
        0x22 => (121, FLAG_FN),  // page down
        0x23 => (119, FLAG_FN),  // end
        0x24 => (115, FLAG_FN),  // home
        0x25 => (123, arrow),    // left
        0x26 => (126, arrow),    // up
        0x27 => (124, arrow),    // right
        0x28 => (125, arrow),    // down
        0x2E => (117, FLAG_FN),  // forward delete
        0xBA => (41, 0),         // ;
        0xBB => (24, 0),         // =
        0xBC => (43, 0),         // ,
        0xBD => (27, 0),         // -
        0xBE => (47, 0),         // .
        0xBF => (44, 0),         // /
        0xC0 => (50, 0),         // `
        0xDB => (33, 0),         // [
        0xDC => (42, 0),         // backslash
        0xDD => (30, 0),         // ]
        0xDE => (39, 0),         // '
        _ => return None,        // print screen and insert don't exist on a Mac
    })
}

/// A modifier's own key code and the flag it sets.
pub fn modifier(vk: u16) -> Option<(u16, u64)> {
    Some(match vk {
        keys::CTRL => (59, FLAG_CONTROL),
        keys::SHIFT => (56, FLAG_SHIFT),
        keys::ALT => (58, FLAG_OPTION),
        keys::WIN => (55, FLAG_COMMAND),
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn code(shortcut: &str) -> Option<u16> {
        vk_to_key(keys::parse_shortcut(shortcut).unwrap().0).map(|k| k.0)
    }

    #[test]
    fn keys_have_their_mac_codes() {
        // kVK_* values from Carbon's Events.h
        for (name, want) in [("A", 0), ("Z", 6), ("Q", 12), ("0", 29), ("5", 23), ("Tab", 48), ("Esc", 53), ("Left", 123), ("F1", 122), ("F12", 111), ("F20", 90), ("=", 24), ("-", 27), ("`", 50)] {
            assert_eq!(code(name), Some(want), "{name}");
        }
        assert_eq!(code("F24"), None);
        assert_eq!(code("PrintScreen"), None);
    }

    #[test]
    fn letters_and_digits_are_all_different() {
        let mut all: Vec<u16> = LETTERS.iter().chain(&DIGITS).chain(&FUNCTION).copied().collect();
        all.sort();
        all.dedup();
        assert_eq!(all.len(), 56);
    }

    #[test]
    fn cmd_is_the_command_key() {
        let (_, mods) = keys::parse_shortcut("Cmd+Shift+Tab").unwrap();
        let flags = mods.iter().fold(0, |f, &m| f | modifier(m).unwrap().1);
        assert_eq!(flags, FLAG_COMMAND | FLAG_SHIFT);
    }
}
