//! The hardware-free half of the serial protocol: which pins may be driven,
//! how commands are read and how telemetry lines are written.
//!
//! Nothing here touches Embassy, so the same file also compiles on the PC and
//! its tests run there (see `host-tests/`).

use core::fmt::Write;

use heapless::String;
use serde::Deserialize;

/// The button pin. It is an input, so commands for it are ignored.
pub const BUTTON_PIN: u8 = 14;

/// Length of a table indexed directly by GPIO number (GP0..=GP22).
pub const PIN_TABLE_LEN: usize = 23;

/// Room for one telemetry line. All 21 pins need a little under 600 bytes.
pub const LINE_CAPACITY: usize = 1024;

/// True for the pins the PC is allowed to drive: GP2..=GP13 and GP15..=GP22.
pub fn is_output_pin(pin: u8) -> bool {
    matches!(pin, 2..=13 | 15..=22)
}

/// The shape of an incoming command. `serde` generates the parsing code.
#[derive(Deserialize)]
struct Command<'a> {
    cmd: &'a str,
    pin: u8,
    val: u8,
}

/// Return `(pin, high)` for a valid request, or `None` for anything else:
/// bad JSON, another command, a reserved pin or a value other than 0 and 1.
pub fn parse_command(line: &[u8]) -> Option<(u8, bool)> {
    let (command, _) = serde_json_core::from_slice::<Command>(line).ok()?;
    if command.cmd != "set_pin" || !is_output_pin(command.pin) {
        return None;
    }
    match command.val {
        0 => Some((command.pin, false)),
        1 => Some((command.pin, true)),
        _ => None,
    }
}

/// Build one newline-terminated JSON line.
///
/// `outputs` is indexed by GPIO number; entries for pins that aren't outputs
/// are skipped. `no_std` has no heap, so the text goes into a fixed-size
/// `heapless::String`.
pub fn format_line(
    button_high: bool,
    outputs: &[bool; PIN_TABLE_LEN],
    temp: Option<f32>,
) -> String<LINE_CAPACITY> {
    let mut line = String::new();
    // Writing can only fail if the buffer is too small, and it is big enough
    // for every pin (the tests check this), so the results are ignored.
    let _ = line.write_str(r#"{"board":"pico2w","pins":{"#);

    let mut separator = "";
    // `zip` pairs each table entry with its index, which is the GPIO number.
    for (pin, &high) in (0u8..).zip(outputs) {
        let (mode, high) = if pin == BUTTON_PIN {
            ("IN", button_high)
        } else if is_output_pin(pin) {
            ("OUT", high)
        } else {
            continue;
        };
        let _ = write!(
            line,
            r#"{separator}"{pin}":{{"mode":"{mode}","val":{}}}"#,
            high as u8
        );
        separator = ",";
    }

    let _ = line.write_str(r#"},"temp":"#);
    let _ = match temp {
        Some(t) => write!(line, "{t:.1}"),
        None => line.write_str("null"), // the ADC conversion failed
    };
    let _ = line.write_str("}\n");
    line
}

#[cfg(test)]
mod tests {
    use super::*;

    fn command(pin: u32, val: u32) -> Option<(u8, bool)> {
        let mut text = String::<64>::new();
        write!(text, r#"{{"cmd":"set_pin","pin":{pin},"val":{val}}}"#).unwrap();
        parse_command(text.as_bytes())
    }

    #[test]
    fn every_output_pin_can_be_switched() {
        let mut count = 0;
        for pin in (2u8..=13).chain(15..=22) {
            assert_eq!(command(pin.into(), 1), Some((pin, true)));
            assert_eq!(command(pin.into(), 0), Some((pin, false)));
            count += 1;
        }
        assert_eq!(count, 20);
    }

    #[test]
    fn reserved_and_unknown_pins_are_ignored() {
        for pin in (0..=300).filter(|p| !matches!(p, 2..=13 | 15..=22)) {
            assert_eq!(command(pin, 1), None, "pin {pin}");
        }
    }

    #[test]
    fn bad_commands_are_ignored() {
        assert_eq!(command(15, 2), None);
        for line in [
            "",
            "junk",
            "[1]",
            r#"{"cmd":"reboot","pin":15,"val":1}"#,
            r#"{"cmd":"set_pin","pin":15}"#,
            r#"{"cmd":"set_pin","pin":"15","val":1}"#,
            r#"{"cmd":"set_pin","pin":-1,"val":1}"#,
        ] {
            assert_eq!(parse_command(line.as_bytes()), None, "{line}");
        }
    }

    #[test]
    fn line_lists_all_pins_with_their_levels() {
        let mut outputs = [false; PIN_TABLE_LEN];
        outputs[2] = true;
        outputs[22] = true;
        let line = format_line(true, &outputs, Some(24.14));

        assert!(line.starts_with(r#"{"board":"pico2w","pins":{"2":{"mode":"OUT","val":1},"3":"#));
        assert!(line.contains(r#""14":{"mode":"IN","val":1},"15":{"mode":"OUT","val":0}"#));
        assert!(line.ends_with("\"22\":{\"mode\":\"OUT\",\"val\":1}},\"temp\":24.1}\n"));
        assert_eq!(line.matches(r#""mode":"OUT""#).count(), 20);
        assert_eq!(line.matches(r#""mode":"IN""#).count(), 1);
        for reserved in [r#""0":"#, r#""1":"#] {
            assert!(!line.contains(reserved));
        }
    }

    #[test]
    fn longest_line_is_complete() {
        let line = format_line(true, &[true; PIN_TABLE_LEN], Some(-1234.5));
        assert!(line.ends_with("-1234.5}\n"));
        assert!(line.len() < LINE_CAPACITY);
        let line = format_line(false, &[false; PIN_TABLE_LEN], None);
        assert!(line.ends_with("\"temp\":null}\n"));
    }
}
