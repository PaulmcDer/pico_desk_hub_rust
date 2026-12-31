//! HID keyboard: pressing the GP14 button sends Ctrl+Alt+H to launch Hermes.
//!
//! HID ("Human Interface Device") is the USB class for keyboards and mice, so
//! the PC needs no driver. The keyboard sends small "reports" listing the keys
//! held down right now: one report with the keys pressed, then an empty one to
//! release them. In the composite device this is one interface, alongside the
//! serial port set up in `main.rs`.

use core::sync::atomic::Ordering;

use embassy_rp::gpio::Input;
use embassy_time::{Duration, Timer};
use embassy_usb::class::hid::HidWriter;
use usbd_hid::descriptor::KeyboardReport;

use crate::telemetry::GP14_HIGH;

// Left Ctrl (0x01) + Left Alt (0x04) = 0x05
const MOD_CTRL_ALT: u8 = 0x05;
// HID keycode 0x0B = 'H'
const KEY_H: u8 = 0x0B;

/// Read the button and publish its level for the telemetry task. This task owns
/// the pin, so sharing a copy of its value through an `AtomicBool` is how other
/// tasks get to see it. Returns true while the button is pressed.
fn sample(button: &Input<'static>) -> bool {
    let low = button.is_low();
    GP14_HIGH.store(!low, Ordering::Relaxed);
    low
}

/// An Embassy task: its own endless loop. Every `.await` lets other tasks run.
#[embassy_executor::task]
pub async fn button_launcher_task(
    mut writer: HidWriter<'static, embassy_rp::usb::Driver<'static, embassy_rp::peripherals::USB>, 8>,
    button: Input<'static>,
) {
    loop {
        // Low means pressed, because the button connects the pin to ground.
        if sample(&button) {
            let press = KeyboardReport {
                modifier: MOD_CTRL_ALT,
                reserved: 0,
                leds: 0,
                keycodes: [KEY_H, 0, 0, 0, 0, 0],
            };
            let _ = writer.write_serialize(&press).await;

            Timer::after(Duration::from_millis(50)).await;

            let release = KeyboardReport::default();
            let _ = writer.write_serialize(&release).await;

            // Wait for the button to be let go, so one press launches once.
            while sample(&button) {
                Timer::after(Duration::from_millis(20)).await;
            }
            // Debounce: ignore the contacts "bouncing" just after release.
            Timer::after(Duration::from_millis(250)).await;
        }
        Timer::after(Duration::from_millis(15)).await;
    }
}
