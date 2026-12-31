//! Telemetry and remote control over USB serial (used by BoardInspector).
//!
//! Pico -> PC: one JSON line every 250 ms with the pin states and chip temperature.
//! PC -> Pico: `{"cmd":"set_pin","pin":15,"val":1}` switches an output pin
//! (GP2..=GP13 or GP15..=GP22). The text format itself lives in `protocol.rs`.
//!
//! # Embassy tasks
//! An `async fn` marked `#[embassy_executor::task]` is a task: an independent
//! loop. All tasks share one CPU core. A task runs until it reaches an `.await`
//! that isn't ready yet (a timer, a USB transfer...), then the executor runs
//! another one. This is "cooperative" multitasking, so a task must never
//! busy-wait without awaiting, or every other task freezes.
//!
//! # Sharing state between tasks
//! Each piece of hardware is *owned* by exactly one task: `command_task` owns
//! every output pin. Other tasks don't touch them. They only need to know the
//! current level, so the owner publishes it in an `AtomicBool`: a flag that can
//! be read and written without tearing or locking.
//!
//! `Ordering::Relaxed` is enough for the flags because each one stands alone:
//! no other memory has to become visible along with it.
//!
//! # The pin table: `[Option<Output<'static>>; 23]`
//! The table is indexed by GPIO number, so `table[7]` is GP7. Every slot is an
//! `Option`: `Some(output)` holds the driver for a controllable pin, and `None`
//! marks a number we must not drive (GP0, GP1, and GP14, the button). The
//! compiler makes us check for `None` before using a slot, so a reserved pin
//! can't be switched by accident.

use core::sync::atomic::{AtomicBool, Ordering};

use embassy_rp::adc::{Adc, Async, Channel};
use embassy_rp::gpio::{Level, Output};
use embassy_rp::peripherals::USB;
use embassy_rp::usb::Driver;
use embassy_time::{Duration, Instant, Ticker};
use embassy_usb::class::cdc_acm::{Receiver, Sender};
use heapless::Vec;

use crate::protocol::{PIN_TABLE_LEN, format_line, parse_command};

/// Electrical level of GP14 (true = high). Written by the button task.
/// GP14 has a pull-up, so it starts high and reads low while pressed.
pub static GP14_HIGH: AtomicBool = AtomicBool::new(true);

/// Level each output is driving, indexed by GPIO number like the pin table.
/// Written only by `command_task`. All outputs start low.
static OUTPUT_HIGH: [AtomicBool; PIN_TABLE_LEN] =
    [const { AtomicBool::new(false) }; PIN_TABLE_LEN];

/// How often a telemetry line is sent.
const PERIOD: Duration = Duration::from_millis(250);

/// Largest USB packet for a full-speed serial port.
pub const PACKET_SIZE: usize = 64;

/// Convert a raw ADC reading of the internal sensor into degrees Celsius.
///
/// 1. The ADC is 12-bit: 0..4095 maps linearly onto 0..3.3 V, so
///    `volts = raw * 3.3 / 4096`.
/// 2. The sensor is a diode whose voltage *falls* as it warms up. From the
///    RP2350 datasheet: 0.706 V at 27 °C, dropping 1.721 mV per degree:
///    `temp = 27 - (volts - 0.706) / 0.001721`
///
/// One ADC step is about 0.47 °C, and accuracy depends on the 3.3 V supply, so
/// treat this as the approximate chip temperature, not the room temperature.
fn adc_to_celsius(raw: f32) -> f32 {
    let volts = raw * 3.3 / 4096.0;
    27.0 - (volts - 0.706) / 0.001721
}

/// Sends the telemetry line every 250 ms.
#[embassy_executor::task]
pub async fn telemetry_task(
    mut sender: Sender<'static, Driver<'static, USB>>,
    mut adc: Adc<'static, Async>,
    mut sensor: Channel<'static>,
) {
    loop {
        sender.wait_connection().await; // USB cable connected and configured
        // A Ticker keeps a steady rhythm: the time spent working doesn't add up.
        let mut ticker = Ticker::every(PERIOD);
        loop {
            ticker.next().await;

            // Average a few readings to smooth out ADC noise.
            let mut sum = 0u32;
            let mut count = 0u32;
            for _ in 0..16 {
                if let Ok(raw) = adc.read(&mut sensor).await {
                    sum += u32::from(raw);
                    count += 1;
                }
            }
            let temp = (count > 0).then(|| adc_to_celsius(sum as f32 / count as f32));

            let outputs = core::array::from_fn(|pin| OUTPUT_HIGH[pin].load(Ordering::Relaxed));
            let line = format_line(GP14_HIGH.load(Ordering::Relaxed), &outputs, temp);

            // Chunked CDC write. A full-speed USB packet holds at most 64
            // bytes and our line is several hundred, so `chunks` cuts it into
            // 64-byte slices (the last one may be shorter) and we send them in
            // order. The PC sees one continuous byte stream and splits it into
            // lines at '\n'. A short packet tells USB the transfer is over, so
            // if the length is an exact multiple of 64 we add an empty packet.
            let started = Instant::now();
            let mut result = Ok(());
            for packet in line.as_bytes().chunks(PACKET_SIZE) {
                result = sender.write_packet(packet).await;
                if result.is_err() {
                    break;
                }
            }
            if result.is_ok() && line.len().is_multiple_of(PACKET_SIZE) {
                result = sender.write_packet(&[]).await;
            }
            if result.is_err() {
                break; // unplugged or reset: wait for the connection again
            }
            // While no program has the port open, sending stalls. Restart the
            // rhythm afterwards instead of firing all the missed ticks at once.
            if started.elapsed() > PERIOD {
                ticker.reset();
            }
        }
    }
}

/// Owns the output pins. Receives bytes from the PC and switches a pin as soon
/// as a complete command has arrived.
///
/// Taking `outputs` by value *moves* the whole table into this task, so no
/// other code can drive these pins.
///
/// Serial data is a stream: one command may arrive split across several
/// packets, or several commands in one. So we collect bytes until a command is
/// complete. Our commands contain no nested objects, so `}` or a newline ends one.
#[embassy_executor::task]
pub async fn command_task(
    mut receiver: Receiver<'static, Driver<'static, USB>>,
    mut outputs: [Option<Output<'static>>; PIN_TABLE_LEN],
) {
    let mut packet = [0u8; PACKET_SIZE];
    let mut line: Vec<u8, 128> = Vec::new();
    loop {
        receiver.wait_connection().await;
        line.clear();
        let mut too_long = false;
        while let Ok(n) = receiver.read_packet(&mut packet).await {
            for &byte in &packet[..n] {
                let end = byte == b'}' || byte == b'\n';
                if line.push(byte).is_err() {
                    too_long = true; // drop the whole oversized message
                    line.clear();
                }
                if end {
                    if !too_long && let Some((pin, high)) = parse_command(&line) {
                        set_pin(&mut outputs, pin, high);
                    }
                    line.clear();
                    too_long = false;
                }
            }
        }
    }
}

/// Drive one pin and record its new level. Does nothing for a reserved pin.
fn set_pin(outputs: &mut [Option<Output<'static>>; PIN_TABLE_LEN], pin: u8, high: bool) {
    let index = usize::from(pin);
    // `get_mut` returns `None` past the end of the table instead of panicking,
    // and `as_mut` borrows the driver inside the slot without moving it out.
    if let Some(output) = outputs.get_mut(index).and_then(Option::as_mut) {
        output.set_level(Level::from(high));
        OUTPUT_HIGH[index].store(high, Ordering::Relaxed);
    }
}
