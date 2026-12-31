# Pico Desk Hub (Rust + Embassy on RP2350)

A bare-metal Rust USB HID macro keypad built for the **Raspberry Pi Pico 2 W (RP2350)** using the **Embassy** async embedded framework.

## Current Features
- **One-Button Hermes Launcher (`GP14`):** Sends `Ctrl + Alt + H` over USB HID to launch `konsole --hold -e hermes` on TUXEDO OS (KDE Plasma).
- **USB serial telemetry (BoardInspector):** The same cable also provides a CDC-ACM port (`/dev/ttyACM*`, 115200 baud). Every 250 ms it sends one JSON line:
  `{"board":"pico2w","pins":{"2":{"mode":"OUT","val":0}, ... "14":{"mode":"IN","val":1}, ... "22":{"mode":"OUT","val":0}},"temp":24.1}`
  `val` is the electrical level, so GP14 reads 1 when idle and 0 when pressed. The line is under 600 bytes and is sent in 64-byte USB packets.
- **Pin control:** Send `{"cmd":"set_pin","pin":X,"val":1}` (or `0`), followed by a newline, where X is 2–13 or 15–22. Other pins are ignored.

All 20 controllable pins are outputs that start low. Don't wire anything that drives a voltage into them (a button to 3V3, a sensor output): that shorts against the output and can damage the Pico.

## Breadboard Pinout

| Component | Pico 2 W Pin | Breadboard Row (Left Side) |
| :--- | :--- | :--- |
| Push-Button Pin 1 | `GP14` (Physical Pin 19) | Row 2 |
| Push-Button Pin 2 | `GND` (Physical Pin 18) | Row 3 |

## Build & Flash
1. Hold **BOOTSEL** on the Pico 2 W while plugging in USB.
2. Run:
   ```bash
   cargo run --release
   ```

## Tests
The protocol logic is tested on the PC:
```bash
cargo test --manifest-path host-tests/Cargo.toml --target x86_64-unknown-linux-gnu
```
