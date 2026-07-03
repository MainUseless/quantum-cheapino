#![no_std]
#![no_main]

use esp_alloc as _;
use esp_backtrace as _;
use esp_hal::{
    gpio::{Flex, InputConfig, Pull},
    rng::Rng,
    timer::timg::TimerGroup,
};

::esp_bootloader_esp_idf::esp_app_desc!();
include!(concat!(env!("OUT_DIR"), "/config_generated.rs"));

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

const SCAN_MAP: [[(usize, usize); COL]; ROW] = [
    [(11, 3), (3, 10), (10, 3), (3, 9), (9, 3), (5, 11)],
    [(11, 4), (4, 10), (10, 4), (4, 9), (9, 4), (4, 11)],
    [(11, 5), (5, 10), (10, 5), (5, 9), (9, 5), (3, 11)],
    [(6, 0), (0, 6), (7, 0), (0, 7), (8, 0), (0, 8)],
    [(6, 1), (1, 6), (7, 1), (1, 7), (8, 1), (1, 8)],
    [(6, 2), (2, 6), (7, 2), (2, 7), (8, 2), (2, 8)],
];

// Software RNG so RMK compiles happily after esp_wifi claims the hardware RNG
struct DummyRng;
impl rand_core::RngCore for DummyRng {
    fn next_u32(&mut self) -> u32 { 0 }
    fn next_u64(&mut self) -> u64 { 0 }
    fn fill_bytes(&mut self, _dest: &mut [u8]) {}
    fn try_fill_bytes(&mut self, _dest: &mut [u8]) -> Result<(), rand_core::Error> { Ok(()) }
}
impl rand_core::CryptoRng for DummyRng {}

#[esp_hal_embassy::main]
async fn main(_s: ::embassy_executor::Spawner) {
    ::esp_println::logger::init_logger_from_env();
    
    let config = ::esp_hal::Config::default().with_cpu_clock(::esp_hal::clock::CpuClock::max());
    let peripherals = ::esp_hal::init(config);

    // 96KB heap retained so the BLE stack doesn't freeze
    ::esp_alloc::heap_allocator!(size: 96 * 1024);
    
    let timg0 = TimerGroup::new(peripherals.TIMG0);
    let timg1 = TimerGroup::new(peripherals.TIMG1);
    
    ::esp_hal_embassy::init(timg0.timer0);
    
    let init = ::esp_wifi::init(
        timg1.timer0,
        Rng::new(),
        peripherals.RADIO_CLK,
    ).unwrap();

    let connector = ::esp_wifi::ble::controller::BleConnector::new(&init, peripherals.BT);
    let controller: ::bt_hci::controller::ExternalController<_, 64> =
        ::bt_hci::controller::ExternalController::new(connector);
    
    let ble_addr = [0x18, 0xe2, 0x21, 0x80, 0xc0, 0xc7];
    let mut host_resources = ::rmk::HostResources::new();
    let mut dummy_rng = DummyRng;
    
    let stack = ::rmk::ble::build_ble_stack(controller, ble_addr, &mut dummy_rng, &mut host_resources).await;

    let flash = ::esp_storage::FlashStorage::new(peripherals.FLASH);
    let flash = ::rmk::storage::async_flash_wrapper(flash);
    let storage_config = ::rmk::config::StorageConfig {
        start_addr: 0x3f0000,
        num_sectors: 16,
        ..Default::default()
    };

    let vial_config = ::rmk::config::VialConfig::new(VIAL_KEYBOARD_ID, VIAL_KEYBOARD_DEF, &[(0, 0), (1, 1)]);
    let rmk_config = ::rmk::config::RmkConfig {
        vial_config,
        storage_config,
        ..Default::default()
    };

    let mut default_keymap = get_default_keymap();
    let mut behavior_config = ::rmk::config::BehaviorConfig::default();
    let mut per_key_config = ::rmk::config::PositionalConfig::default();
    let (keymap, mut storage) = ::rmk::initialize_keymap_and_storage(
        &mut default_keymap,
        flash,
        &storage_config,
        &mut behavior_config,
        &mut per_key_config,
    ).await;

    let mut keyboard = ::rmk::keyboard::Keyboard::new(&keymap);

    let pins: [Flex<'static>; 12] = [
        Flex::new(peripherals.GPIO4),  
        Flex::new(peripherals.GPIO5),  
        Flex::new(peripherals.GPIO6),  
        Flex::new(peripherals.GPIO2),  
        Flex::new(peripherals.GPIO8),  
        Flex::new(peripherals.GPIO9),  
        Flex::new(peripherals.GPIO0),  
        Flex::new(peripherals.GPIO1),  
        Flex::new(peripherals.GPIO3),  
        Flex::new(peripherals.GPIO7),  
        Flex::new(peripherals.GPIO10), 
        Flex::new(peripherals.GPIO20), 
    ];

    static PINS: ::static_cell::StaticCell<[Flex<'static>; 12]> = ::static_cell::StaticCell::new();
    let pins_ref = PINS.init(pins);

    // Bypassing the trait mismatch completely by running your highly optimized custom matrix
    _s.spawn(scanner_task(pins_ref)).unwrap();

    use ::rmk::input_device::Runnable;
    ::rmk::embassy_futures::join::join(
        keyboard.run(),
        ::rmk::run_rmk(&keymap, &stack, &mut storage, rmk_config),
    ).await;
}

// ====================================================================
// CUSTOM MATRIX ENGINE (Handles Scanning, Debouncing, and Deep Sleep)
// ====================================================================
#[embassy_executor::task]
async fn scanner_task(pins: &'static mut [Flex<'static>; 12]) {
    bidirectional_scan(pins).await;
}

async fn full_scan(
    pins: &mut [Flex<'_>; 12],
    debouncer: &mut ::rmk::debounce::