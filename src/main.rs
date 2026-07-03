#![no_std]
#![no_main]

use esp_alloc as _;
use esp_backtrace as _;
use esp_hal::{
    clock::ClockControl,
    peripherals::Peripherals,
    prelude::*,
    system::SystemControl,
    timer::timg::TimerGroup,
    rng::Rng,
};
use rmk::matrix::bidirectional_matrix::{BidirectionalMatrix, ScanLocation};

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

const fn p(out_idx: usize, in_idx: usize) -> ScanLocation { ScanLocation::Pins(out_idx, in_idx) }

const SCAN_MAP: [[ScanLocation; COL]; ROW] = [
    [p(11, 3), p(3, 10), p(10, 3), p(3, 9), p(9, 3), p(5, 11)],
    [p(11, 4), p(4, 10), p(10, 4), p(4, 9), p(9, 4), p(4, 11)],
    [p(11, 5), p(5, 10), p(10, 5), p(5, 9), p(9, 5), p(3, 11)],
    [p(6, 0), p(0, 6), p(7, 0), p(0, 7), p(8, 0), p(0, 8)],
    [p(6, 1), p(1, 6), p(7, 1), p(1, 7), p(8, 1), p(1, 8)],
    [p(6, 2), p(2, 6), p(7, 2), p(2, 7), p(8, 2), p(2, 8)],
];

// Dummy RNG to pass to RMK's BLE stack so the hardware RNG is free for esp-wifi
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
    
    // esp-hal 0.22.0 Initialization API
    let peripherals = Peripherals::take();
    let system = SystemControl::new(peripherals.SYSTEM);
    let clocks = ClockControl::max(system.clock_control).freeze();

    ::esp_alloc::heap_allocator!(size: 96 * 1024);
    
    let timg0 = TimerGroup::new(peripherals.TIMG0, &clocks, None);
    let timg1 = TimerGroup::new(peripherals.TIMG1, &clocks, None);
    
    ::esp_hal_embassy::init(&clocks, timg0.timer0);
    
    // ---- BLE Init ----
    let init = ::esp_wifi::init(
        timg1.timer0,
        Rng::new(peripherals.RNG),
        system.radio_clock_control,
        &clocks,
    ).unwrap();

    let connector = ::esp_wifi::ble::controller::BleConnector::new(&init, peripherals.BT);
    let controller: ::bt_hci::controller::ExternalController<_, 64> =
        ::bt_hci::controller::ExternalController::new(connector);
    
    let ble_addr = [0x18, 0xe2, 0x21, 0x80, 0xc0, 0xc7];
    let mut host_resources = ::rmk::HostResources::new();
    let mut dummy_rng = DummyRng;
    
    let stack = ::rmk::ble::build_ble_stack(controller, ble_addr, &mut dummy_rng, &mut host_resources).await;

    // ---- Flash + Storage ----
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

    // ---- Native Bidirectional Matrix! ----
    // In esp-hal 0.22.0, AnyPin automatically implements RMK's FlexPin trait
    let pins: [::esp_hal::gpio::AnyPin; 12] = [
        peripherals.GPIO4.into(),  
        peripherals.GPIO5.into(),  
        peripherals.GPIO6.into(),  
        peripherals.GPIO2.into(),  
        peripherals.GPIO8.into(),  
        peripherals.GPIO9.into(),  
        peripherals.GPIO0.into(),  
        peripherals.GPIO1.into(),  
        peripherals.GPIO3.into(),  
        peripherals.GPIO7.into(),  
        peripherals.GPIO10.into(), 
        peripherals.GPIO20.into(), 
    ];

    let debouncer = ::rmk::debounce::default_debouncer::DefaultDebouncer::<ROW, COL>::new();
    let matrix = BidirectionalMatrix::<_, _, 12, ROW, COL>::new(pins, debouncer, SCAN_MAP);

    // FIXED: Do not spawn a custom loop! 
    // Hand the matrix straight to run_rmk_with_matrix, and RMK manages the iterators and sleep states natively.
    use ::rmk::input_device::Runnable;
    ::rmk::embassy_futures::join::join(
        keyboard.run(),
        ::rmk::run_rmk_with_matrix(&keymap, &stack, &mut storage, matrix, rmk_config),
    ).await;
}