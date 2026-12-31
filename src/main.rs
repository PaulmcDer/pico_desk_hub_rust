//! Pico Desk Hub: one USB cable, two devices.
//!
//!   * A HID keyboard: the GP14 button launches Hermes (see `usb_hid.rs`).
//!   * A CDC-ACM serial port: telemetry and pin control (see `telemetry.rs`).
//!
//! `no_std` means there is no operating system or standard library, and
//! `no_main` means Embassy provides the real entry point for us.
#![no_std]
#![no_main]

mod protocol;
mod telemetry;
mod usb_hid;

use embassy_executor::Spawner;
use embassy_rp::adc::{self, Adc, Channel};
use embassy_rp::bind_interrupts;
use embassy_rp::gpio::{Input, Level, Output, Pull};
use embassy_rp::peripherals::USB;
use embassy_rp::usb::{Driver, InterruptHandler};
use embassy_usb::class::cdc_acm::{self, CdcAcmClass};
use embassy_usb::class::hid::{self, HidWriter};
use embassy_usb::{Builder, Config};
use panic_halt as _;
use static_cell::StaticCell;
use usbd_hid::descriptor::{KeyboardReport, SerializedDescriptor};

// Connect hardware interrupts to Embassy's handlers. When the USB or ADC
// hardware finishes something, its handler wakes the task that was awaiting it.
bind_interrupts!(struct Irqs {
    USBCTRL_IRQ => InterruptHandler<USB>;
    ADC_IRQ_FIFO => adc::InterruptHandler;
});

/// Runs the USB protocol itself (enumeration, control requests). The keyboard
/// and serial tasks only work while this task is running.
#[embassy_executor::task]
async fn usb_runner(mut usb: embassy_usb::UsbDevice<'static, Driver<'static, USB>>) -> ! {
    usb.run().await
}

// `main` is itself a task. It sets up the hardware, starts ("spawns") the other
// tasks and returns; the spawned tasks keep running.
#[embassy_executor::main]
async fn main(spawner: Spawner) {
    // `p` holds one value per peripheral. Moving `p.PIN_15` into a driver means
    // the compiler won't let anything else use that pin.
    let p = embassy_rp::init(Default::default());

    let driver = Driver::new(p.USB, Irqs);

    // ---- USB composite descriptors ----
    // On plug-in the PC asks the device to describe itself through
    // "descriptors". A composite device has several independent functions,
    // each made of one or more "interfaces":
    //   HID keyboard  : 1 interface
    //   CDC-ACM serial: 2 interfaces (control + data)
    // An Interface Association Descriptor (IAD) tells the PC that the two CDC
    // interfaces belong together. The class triple EF/02/01 announces "this
    // device uses IADs". The builder writes the descriptors for us.
    let mut config = Config::new(0x2e8a, 0x000f);
    config.manufacturer = Some("Paul");
    config.product = Some("Pico Desk Hub F13");
    config.serial_number = Some("0001");
    config.device_class = 0xEF;
    config.device_sub_class = 0x02;
    config.device_protocol = 0x01;
    config.composite_with_iads = true;

    // The USB stack keeps references to these buffers forever, so they must be
    // `'static`. `StaticCell` safely hands out such a reference exactly once.
    static CONFIG_DESC: StaticCell<[u8; 256]> = StaticCell::new();
    static BOS_DESC: StaticCell<[u8; 256]> = StaticCell::new();
    static CONTROL_BUF: StaticCell<[u8; 64]> = StaticCell::new();
    static HID_STATE: StaticCell<hid::State> = StaticCell::new();
    static CDC_STATE: StaticCell<cdc_acm::State> = StaticCell::new();

    let mut builder = Builder::new(
        driver,
        config,
        CONFIG_DESC.init([0; 256]),
        BOS_DESC.init([0; 256]),
        &mut [], // Microsoft OS descriptors: not needed
        CONTROL_BUF.init([0; 64]),
    );

    // Function 1: the keyboard.
    let hid_config = hid::Config {
        report_descriptor: KeyboardReport::desc(),
        request_handler: None,
        poll_ms: 10,
        max_packet_size: 64,
    };
    let writer = HidWriter::<_, 8>::new(&mut builder, HID_STATE.init(hid::State::new()), hid_config);

    // Function 2: the serial port (/dev/ttyACM* on Linux). The PC may request
    // 115200 baud; there is no real UART wire here, so data moves at USB speed
    // whatever baud rate is chosen.
    let serial = CdcAcmClass::new(
        &mut builder,
        CDC_STATE.init(cdc_acm::State::new()),
        telemetry::PACKET_SIZE as u16,
    );
    // Separate halves let one task send while another waits to receive.
    let (sender, receiver) = serial.split();

    // All functions are added, so finish the descriptors.
    let usb = builder.build();
    spawner.spawn(usb_runner(usb)).unwrap();

    // GP14: button to GND. The pull-up keeps it high until pressed.
    let button = Input::new(p.PIN_14, Pull::Up);
    spawner.spawn(usb_hid::button_launcher_task(writer, button)).unwrap();

    // ---- Output pins ----
    // Ownership: `p.PIN_2` has the type `Peri<'static, PIN_2>`, a token that
    // is the only permission to use GP2. `Output::new` takes the token by value
    // and returns an `Output<'static>`, so GP2 can't be set up a second time.
    // `'static` means the driver may live as long as the program does.
    //
    // Each pin has its own `Peri` type, but the resulting `Output` type is the
    // same for all of them, which is why they can share one array.
    // The array position is the GPIO number; `None` marks a reserved pin.
    let outputs: [Option<Output<'static>>; protocol::PIN_TABLE_LEN] = [
        None, // GP0
        None, // GP1
        Some(Output::new(p.PIN_2, Level::Low)),
        Some(Output::new(p.PIN_3, Level::Low)),
        Some(Output::new(p.PIN_4, Level::Low)),
        Some(Output::new(p.PIN_5, Level::Low)),
        Some(Output::new(p.PIN_6, Level::Low)),
        Some(Output::new(p.PIN_7, Level::Low)),
        Some(Output::new(p.PIN_8, Level::Low)),
        Some(Output::new(p.PIN_9, Level::Low)),
        Some(Output::new(p.PIN_10, Level::Low)),
        Some(Output::new(p.PIN_11, Level::Low)),
        Some(Output::new(p.PIN_12, Level::Low)),
        Some(Output::new(p.PIN_13, Level::Low)),
        None, // GP14: the button
        Some(Output::new(p.PIN_15, Level::Low)),
        Some(Output::new(p.PIN_16, Level::Low)),
        Some(Output::new(p.PIN_17, Level::Low)),
        Some(Output::new(p.PIN_18, Level::Low)),
        Some(Output::new(p.PIN_19, Level::Low)),
        Some(Output::new(p.PIN_20, Level::Low)),
        Some(Output::new(p.PIN_21, Level::Low)),
        Some(Output::new(p.PIN_22, Level::Low)),
    ];

    // The ADC reads the temperature sensor built into the RP2350.
    let adc = Adc::new(p.ADC, Irqs, adc::Config::default());
    let sensor = Channel::new_temp_sensor(p.ADC_TEMP_SENSOR);
    spawner.spawn(telemetry::telemetry_task(sender, adc, sensor)).unwrap();
    spawner.spawn(telemetry::command_task(receiver, outputs)).unwrap();
}
