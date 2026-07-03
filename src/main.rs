#![no_std]
#![no_main]

use esp_alloc as _;
use esp_backtrace as _;
use rmk::matrix::bidirectional_matrix::ScanLocation;
use embedded_hal::digital::{ErrorType, InputPin, OutputPin};
use embedded_hal_async::digital::Wait;
use rmk::matrix::bidirectional_matrix::FlexPin;

::esp_bootloader_esp_idf::esp_app_desc!();
include!(concat!(env!("OUT_DIR"), "/config_generated.rs"));

// ==========================================
// 1. THE TRAIT WRAPPER (Fixes the compiler)
// ==========================================
pub struct EspFlex<'a>(pub ::esp_hal::gpio::Flex<'a>);

impl<'a> ErrorType for EspFlex<'a> {
    type Error = core::convert::Infallible;
}

impl<'a> InputPin for EspFlex<'a> {
    fn is_high(&mut self) -> Result<bool, Self::Error> { Ok(self.0.is_high()) }
    fn is_low(&mut self) -> Result<bool, Self::Error> { Ok(self.0.is_low()) }
}

impl<'a> OutputPin for EspFlex<'a> {
    fn set_low(&mut self) -> Result<(), Self::Error> { self.0.set_low(); Ok(()) }
    fn set_high(&mut self) -> Result<(), Self::Error> { self.0.set_high(); Ok(()) }
}

// THIS is the magic trait that saves your battery. 
// It tells RMK how to sleep the CPU while waiting for a hardware pin interrupt.
impl<'a> Wait for EspFlex<'a> {
    async fn wait_for_high(&mut self) -> Result<(), Self::Error> { self.0.wait_for_high().await; Ok(()) }
    async fn wait_for_low(&mut self) -> Result<(), Self::Error> { self.0.wait_for_low().await; Ok(()) }
    async fn wait_for_rising_edge(&mut self) -> Result<(), Self::Error> { self.0.wait_for_rising_edge().await; Ok(()) }
    async fn wait_for_falling_edge(&mut self) -> Result<(), Self::Error> { self.0.wait_for_falling_edge().await; Ok(()) }
    async fn wait_for_any_edge(&mut self) -> Result<(), Self::Error> { self.0.wait_for_any_edge().await; Ok(()) }
}

impl<'a> FlexPin for EspFlex<'a> {
    fn set_high_z(&mut self) -> Result<(), Self::Error> {
        self.0.set_output_enable(false);
        self.0.apply_input_config(&::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::None));
        self.0.set_input_enable(true);
        Ok(())
    }
    
    fn set_output(&mut self) -> Result<(), Self::Error> {
        self.0.set_input_enable(false);
        self.0.set_output_enable(true);
        Ok(())
    }
    
    fn set_pull_up(&mut self) -> Result<(), Self::Error> {
        self.0.set_output_enable(false);
        self.0.apply_input_config(&::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::Up));
        self.0.set_input_enable(true);
        Ok(())
    }
}

// ==========================================
// 2. CONFIGURATION
// ==========================================
const ROW: usize = 6;
const COL: usize = 6;
const NUM_LAYER: usize = 4;

fn get_default_keymap() -> [[[::rmk::types::action::KeyAction; COL]; ROW]; NUM_LAYER] {
    use ::rmk::types::action::{Action, KeyAction, MorseProfile};
    use ::rmk::types::keycode::KeyCode::{self, *};
    const TRNS: KeyAction = KeyAction::Transparent;
    const NO: KeyAction = KeyAction::No;
    let k = |kc| KeyAction::Single(Action::Key(kc));
    let mt = |tap_kc: KeyCode, hold_kc: KeyCode| KeyAction::TapHold(
        Action::Key(tap_kc), Action::Key(hold_kc), MorseProfile::default(),
    );
    let lt = |layer, tap_kc| KeyAction::TapHold(
        Action::Key(tap_kc), Action::LayerOn(layer), MorseProfile::default(),
    );
    [
        [
            [k(Q),    k(W),     k(E),          k(R),     k(T),          mt(Escape, LShift)],
            [k(A),    k(S),     k(D),          k(F),     lt(1, G),      k(LCtrl)],
            [k(Z),    k(X),     k(C),          k(V),     k(B),          k(LCtrl)],
            [k(Y),    k(U),     k(I),          k(O),     k(P),          lt(1, Space)],
            [k(H),    k(J),     k(K),          k(L),     k(Semicolon), mt(Enter, LAlt)],
            [k(N),    k(M),     k(LeftBracket), k(RightBracket), k(Slash), k(Backspace)],
        ],
        [
            [k(Kc1),      k(Kc2),    k(Kc3),    k(Kc4),    k(Kc5),        TRNS],
            [k(Tab),      k(Equal),  k(Minus),  k(Quote),  k(Backslash), TRNS],
            [k(Grave),    NO,        NO,        NO,        NO,          TRNS],
            [k(Kc6),      k(Kc7),    k(Kc8),    k(Kc9),    k(Kc0),        TRNS],
            [k(PageUp),   k(Left),   k(Up),     k(Down),   k(Right),      TRNS],
            [k(PageDown), NO,        NO,        k(Comma),  k(Dot),        k(Delete)],
        ],
        [[TRNS; COL]; ROW],
        [[TRNS; COL]; ROW],
    ]
}

const fn p(out_idx: usize, in_idx: usize) -> ScanLocation { ScanLocation::Pins(out_idx, in_idx) }

const SCAN_MAP: [[ScanLocation; COL]; ROW] = [
    [p(11, 3), p(3, 10), p(10, 3), p(3, 9), p(9, 3), p(5, 11)],
    [p(11, 4), p(4, 10), p(10, 4), p(4, 9), p(9, 4), p(4, 11)],
    [p(11, 5), p(5, 10), p(10, 5), p(5, 9), p(9, 5), p(3, 11)],
    [p(6, 0), p(0, 6), p(7, 0), p(0, 7), p(8, 0), p(0, 8)],
    [p(6, 1), p(1, 6), p(7, 1), p(1, 7), p(8, 1), p(1, 8)],
    [p(6, 2), p(2, 6), p(7, 2), p(2, 7), p(8, 2), p(2, 8)],
];

#[esp_rtos::main]
async fn main(_s: ::embassy_executor::Spawner) {
    ::esp_println::logger::init_logger_from_env();
    let peripherals = ::esp_hal::init(
        ::esp_hal::Config::default()
            .with_cpu_clock(::esp_hal::clock::CpuClock::_80MHz),
    );

    // FIXED: Heap expanded to prevent freezes
    ::esp_alloc::heap_allocator!(size: 96 * 1024);
    
    let timg0 = ::esp_hal::timer::timg::TimerGroup::new(peripherals.TIMG0);
    let software_interrupt =
        ::esp_hal::interrupt::software::SoftwareInterruptControl::new(peripherals.SW_INTERRUPT);
    ::esp_rtos::start(timg0.timer0, software_interrupt.software_interrupt0);
    
    let _trng_source = ::esp_hal::rng::TrngSource::new(peripherals.RNG, peripherals.ADC1);
    let mut rng = ::esp_hal::rng::Trng::try_new().unwrap();

    // ---- BLE ----
    static RADIO: ::static_cell::StaticCell<::esp_radio::Controller<'static>> =
        ::static_cell::StaticCell::new();
    let radio = RADIO.init(::esp_radio::init().unwrap());
    let bluetooth = peripherals.BT;
    let connector =
        ::esp_radio::ble::controller::BleConnector::new(radio, bluetooth, Default::default())
            .unwrap();
    let controller: ::bt_hci::controller::ExternalController<_, 64> =
        ::bt_hci::controller::ExternalController::new(connector);
    let ble_addr = [0x18, 0xe2, 0x21, 0x80, 0xc0, 0xc7];
    let mut host_resources = ::rmk::HostResources::new();
    let stack =
        ::rmk::ble::build_ble_stack(controller, ble_addr, &mut rng, &mut host_resources).await;

    // ---- Flash + Storage ----
    let flash = ::esp_storage::FlashStorage::new(peripherals.FLASH);
    let flash = ::rmk::storage::async_flash_wrapper(flash);
    let storage_config = ::rmk::config::StorageConfig {
        start_addr: 0x3f0000,
        num_sectors: 16,
        ..Default::default()
    };

    // ---- RMK Config ----
    let vial_config =
        ::rmk::config::VialConfig::new(VIAL_KEYBOARD_ID, VIAL_KEYBOARD_DEF, &[(0, 0), (1, 1)]);
    let rmk_config = ::rmk::config::RmkConfig {
        vial_config,
        storage_config,
        ..Default::default()
    };

    // ---- Keymap ----
    let mut default_keymap = get_default_keymap();
    let mut behavior_config = ::rmk::config::BehaviorConfig::default();
    let mut per_key_config = ::rmk::config::PositionalConfig::default();
    let (keymap, mut storage) = ::rmk::initialize_keymap_and_storage(
        &mut default_keymap,
        flash,
        &storage_config,
        &mut behavior_config,
        &mut per_key_config,
    )
    .await;

    let keyboard = ::rmk::keyboard::Keyboard::new(&keymap);

    // ---- Native Bidirectional Matrix! ----
    // We wrap the raw beta Flex pins in our EspFlex struct so RMK accepts them cleanly
    let pins: [EspFlex; 12] = [
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO4)),  
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO5)),  
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO6)),  
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO2)),  
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO8)),  
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO9)),  
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO0)),  
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO1)),  
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO3)),  
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO7)),  
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO10)), 
        EspFlex(::esp_hal::gpio::Flex::new(peripherals.GPIO20)), 
    ];

    let debouncer = ::rmk::debounce::default_debouncer::DefaultDebouncer::<ROW, COL>::new();
    let mut matrix = ::rmk::matrix::bidirectional_matrix::BidirectionalMatrix::<_, _, 12, ROW, COL>::new(
        pins, 
        debouncer, 
        SCAN_MAP
    );

    // FIXED: join3 runs the matrix asynchronously using low-power hardware interrupts!
    use ::rmk::input_device::Runnable;
    ::rmk::embassy_futures::join::join3(
        keyboard.run(),
        matrix.run(),
        ::rmk::run_rmk(&keymap, &stack, &mut storage, rmk_config),
    )
    .await;
}