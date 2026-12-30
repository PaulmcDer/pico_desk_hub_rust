# Pico Desk Hub (Rust + Embassy on RP2350)

A bare-metal Rust USB HID macro keypad built for the **Raspberry Pi Pico 2 W (RP2350)** using the **Embassy** async embedded framework.

## Current Features
- **One-Button Hermes Launcher (`GP14`):** Sends `Ctrl + Alt + H` over USB HID to launch `konsole --hold -e hermes` on TUXEDO OS (KDE Plasma).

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
