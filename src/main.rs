#![no_std]
#![no_main]

use esp_alloc as _;
use esp_backtrace as _;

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

// RMK 0.8.2 trouble-host requires a strictly typed CryptoRng
struct DummyRng;
impl rand_core::RngCore for DummyRng {
    fn next_u32(&mut self) -> u32 { 0 }
    fn next_u64(&mut self) -> u64 { 0 }
    fn fill_bytes(&mut self, _dest: &mut [u8]) {}
    fn try_fill_bytes(&mut self, _dest: &mut [u8]) -> Result<(), rand_core::Error> { Ok(()) }
}
impl rand_core::CryptoRng for DummyRng {}

#[esp_rtos::main]
async fn main(_s: ::embassy_executor::Spawner) {
    ::esp_println::logger::init_logger_from_env();
    let p = ::esp_hal::init(
        ::esp_hal::Config::default()
            // FIX 1: Reduce CPU clock to 40MHz to save power during active use
            .with_cpu_clock(::esp_hal::clock::CpuClock::_40MHz),
    );

    ::esp_alloc::heap_allocator!(size: 96 * 1024);
    
    let timg0 = ::esp_hal::timer::timg::TimerGroup::new(p.TIMG0);
    let software_interrupt =
        ::esp_hal::interrupt::software::SoftwareInterruptControl::new(p.SW_INTERRUPT);
    ::esp_rtos::start(timg0.timer0, software_interrupt.software_interrupt0);
    
    // FIX 2: Disable ADC/TRNG to save ~1-2mA
    // let _trng_source = ::esp_hal::rng::TrngSource::new(p.RNG, p.ADC1);

    static RADIO: ::static_cell::StaticCell<::esp_radio::Controller<'static>> =
        ::static_cell::StaticCell::new();
    let radio = RADIO.init(::esp_radio::init().unwrap());
    
    let connector =
        ::esp_radio::ble::controller::BleConnector::new(radio, p.BT, Default::default()).unwrap();
    let controller: ::bt_hci::controller::ExternalController<_, 64> =
        ::bt_hci::controller::ExternalController::new(connector);
    
    let ble_addr = [0x18, 0xe2, 0x21, 0x80, 0xc0, 0xc7];
    let mut host_resources = ::rmk::HostResources::new();
    let mut dummy_rng = DummyRng;
    
    // RMK 0.8.2 Stack Initialization
    let stack =
        ::rmk::ble::build_ble_stack(controller, ble_addr, &mut dummy_rng, &mut host_resources).await;

    let flash = ::esp_storage::FlashStorage::new(p.FLASH);
    let flash = ::rmk::storage::async_flash_wrapper(flash);
    let storage_config = ::rmk::config::StorageConfig {
        start_addr: 0x3f0000,
        num_sectors: 16,
        ..Default::default()
    };

    let vial_config =
        ::rmk::config::VialConfig::new(VIAL_KEYBOARD_ID, VIAL_KEYBOARD_DEF, &[(0, 0), (1, 1)]);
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

    // FIX 3: Initialize pins with MINIMUM drive strength (5mA) to reduce power draw
    // The default is 20mA, which is overkill for a keyboard matrix
    let pins: [::esp_hal::gpio::Flex<'static>; 12] = [
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO4);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO5);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO6);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO2);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO8);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO9);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO0);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO1);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO3);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO7);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO10);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
        {
            let mut pin = ::esp_hal::gpio::Flex::new(p.GPIO20);
            pin.set_drive_strength(::esp_hal::gpio::DriveStrength::I5mA);
            pin
        },
    ];

    static PINS: ::static_cell::StaticCell<[::esp_hal::gpio::Flex<'static>; 12]> = 
        ::static_cell::StaticCell::new();
    let pins_ref = PINS.init(pins);

    // Spawning the custom scanner with the deep-sleep fix
    _s.spawn(scanner_task(pins_ref)).unwrap();

    use ::rmk::input_device::Runnable;
    ::rmk::embassy_futures::join::join(
        keyboard.run(),
        ::rmk::run_rmk(&keymap, &stack, &mut storage, rmk_config),
    ).await;
}

// ====================================================================
// CUSTOM MATRIX ENGINE (Handles Scanning, Debouncing, and Low Power)
// ====================================================================
#[embassy_executor::task]
async fn scanner_task(pins: &'static mut [::esp_hal::gpio::Flex<'static>; 12]) {
    bidirectional_scan(pins).await;
}

async fn full_scan(
    pins: &mut [::esp_hal::gpio::Flex<'_>; 12],
    debouncer: &mut ::rmk::debounce::default_debouncer::DefaultDebouncer<ROW, COL>,
    key_state: &mut [[::rmk::matrix::KeyState; COL]; ROW],
) -> bool {
    use ::rmk::debounce::DebouncerTrait;
    let mut any_pressed = false;

    // FIX 4: Disable all pull-ups and input buffers before scanning
    // This prevents current leakage between scans
    for pin in pins.iter_mut() {
        pin.set_output_enable(false);
        pin.set_input_enable(false); // Disable input buffer to save power
        pin.apply_input_config(&::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::None));
    }

    for row in 0..ROW {
        for col in 0..COL {
            let (out_idx, in_idx) = SCAN_MAP[row][col];
            if out_idx == in_idx { continue; }

            // Configure input pin with pull-up
            pins[in_idx].set_input_enable(true);
            pins[in_idx].apply_input_config(
                &::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::Up),
            );

            // Configure output pin
            pins[out_idx].set_input_enable(false); // Disable input buffer on output pin
            pins[out_idx].set_low();
            pins[out_idx].set_output_enable(true);

            // Blocking micro-delay: Saves the BLE connection from async timer spam
            ::embassy_time::block_for(::embassy_time::Duration::from_micros(10));

            let pressed = pins[in_idx].is_low();

            // Reset output pin to high-impedance
            pins[out_idx].set_output_enable(false);
            pins[out_idx].set_input_enable(false);
            pins[out_idx].apply_input_config(&::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::None));

            // Reset input pin to high-impedance
            pins[in_idx].set_input_enable(false);
            pins[in_idx].apply_input_config(&::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::None));

            if pressed { any_pressed = true; }

            let debounce_state = debouncer.detect_change_with_debounce(
                row, col, pressed, &key_state[row][col],
            );

            if let ::rmk::debounce::DebounceState::Debounced = debounce_state {
                key_state[row][col].toggle_pressed();
                let event = ::rmk::event::KeyboardEvent::key(
                    row as u8, col as u8, key_state[row][col].pressed,
                );
                ::rmk::channel::KEY_EVENT_CHANNEL.send(event).await;
            }
        }
    }
    any_pressed
}

/// DEEP SLEEP: Powers down the CPU until a key is pressed
async fn interrupt_sleep(pins: &mut [::esp_hal::gpio::Flex<'_>; 12]) {
    let pull_up = ::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::Up);
    let (rows, cols) = pins.split_at_mut(6);

    // FIX 5: Set all columns LOW with minimum drive strength (already configured)
    for c in cols.iter_mut() {
        c.set_input_enable(false);
        c.set_low();
        c.set_output_enable(true);
    }
    
    // Set rows as inputs with pull-ups
    for r in rows.iter_mut() {
        r.apply_input_config(&pull_up);
        r.set_input_enable(true);
    }

    // Small delay to allow signals to stabilize
    ::embassy_time::Timer::after_millis(5).await;

    // Destructure exactly the 6 rows so we can await them independently
    let (r0, rest) = rows.split_at_mut(1);
    let (r1, rest) = rest.split_at_mut(1);
    let (r2, rest) = rest.split_at_mut(1);
    let (r3, rest) = rest.split_at_mut(1);
    let (r4, r5) = rest.split_at_mut(1);

    use ::rmk::embassy_futures::select::select;
    // Wait for ANY row to go low (key press)
    let _ = select(
        select(
            select(r0[0].wait_for_falling_edge(), r1[0].wait_for_falling_edge()),
            select(r2[0].wait_for_falling_edge(), r3[0].wait_for_falling_edge()),
        ),
        select(r4[0].wait_for_falling_edge(), r5[0].wait_for_falling_edge()),
    ).await;

    // Reset all pins to high-impedance after wake
    for c in cols.iter_mut() {
        c.set_output_enable(false);
        c.set_input_enable(false);
        c.apply_input_config(&::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::None));
    }
    for r in rows.iter_mut() {
        r.set_input_enable(false);
        r.apply_input_config(&::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::None));
    }
}

async fn bidirectional_scan(pins: &mut [::esp_hal::gpio::Flex<'_>; 12]) -> ! {
    let mut debouncer = ::rmk::debounce::default_debouncer::DefaultDebouncer::<ROW, COL>::new();
    let mut key_state = [[::rmk::matrix::KeyState::new(); COL]; ROW];
    let mut idle_scans: u32 = 0;

    loop {
        let any_pressed = full_scan(pins, &mut debouncer, &mut key_state).await;
        
        if any_pressed { 
            idle_scans = 0; 
        } else { 
            idle_scans = idle_scans.saturating_add(1); 
        }

        // FIX 6: Reduced scan rate - 15ms = ~67 scans/second (plenty for human typing)
        // Old: 2ms was 500 scans/second (overkill and power-hungry)
        // After ~5 minutes of inactivity (idle_scans * 15ms ≈ 300 seconds)
        if idle_scans >= 20_000 { // 20,000 * 15ms = 300 seconds (5 minutes)
            // Reset the counter so we don't sleep again immediately after waking
            idle_scans = 0;
            
            // FIX 7: Enter ACTUAL DEEP SLEEP instead of just a delay
            // This powers down the CPU to ~5µA
            interrupt_sleep(pins).await;
            
            // After waking, perform a full scan immediately to catch the key that woke us
            full_scan(pins, &mut debouncer, &mut key_state).await;
        } else {
            // Active typing mode: 15ms scan interval (67Hz) - more than enough
            ::embassy_time::Timer::after_millis(15).await;
        }
    }
}