use embassy_rp::gpio::Input;
use embassy_time::{Duration, Timer};
use embassy_usb::class::hid::HidWriter;
use usbd_hid::descriptor::KeyboardReport;

// Left Ctrl (0x01) + Left Alt (0x04) = 0x05
const MOD_CTRL_ALT: u8 = 0x05;
// HID keycode 0x0B = 'H'
const KEY_H: u8 = 0x0B;

#[embassy_executor::task]
pub async fn button_launcher_task(
    mut writer: HidWriter<'static, embassy_rp::usb::Driver<'static, embassy_rp::peripherals::USB>, 8>,
    button: Input<'static>,
) {
    loop {
        if button.is_low() {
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

            while button.is_low() {
                Timer::after(Duration::from_millis(20)).await;
            }
            Timer::after(Duration::from_millis(250)).await;
        }
        Timer::after(Duration::from_millis(15)).await;
    }
}
