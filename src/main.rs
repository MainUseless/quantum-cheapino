#![no_std]
#![no_main]

use esp_alloc as _;
use esp_backtrace as _;
use core::future::Future;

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

// Duplex matrix scan map - your original mapping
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

// ================================================================
// CUSTOM DUPLEX MATRIX IMPLEMENTATION
// ================================================================

/// A custom matrix for Japanese duplex matrix scanning
/// This implements both InputDevice (required by MatrixTrait) and MatrixTrait
pub struct DuplexMatrix<'a, const ROW: usize, const COL: usize> {
    pins: &'a mut [::esp_hal::gpio::Flex<'static>; 12],
    debouncer: ::rmk::debounce::default_debouncer::DefaultDebouncer<ROW, COL>,
    key_states: [[::rmk::matrix::KeyState; COL]; ROW],
    idle_scans: u32,
}

impl<'a, const ROW: usize, const COL: usize> DuplexMatrix<'a, ROW, COL> {
    pub fn new(pins: &'a mut [::esp_hal::gpio::Flex<'static>; 12]) -> Self {
        Self {
            pins,
            debouncer: ::rmk::debounce::default_debouncer::DefaultDebouncer::<ROW, COL>::new(),
            key_states: [[::rmk::matrix::KeyState::new(); COL]; ROW],
            idle_scans: 0,
        }
    }

    /// Perform a full scan of the duplex matrix
    async fn full_scan(&mut self) -> bool {
        use ::rmk::debounce::DebouncerTrait;
        let mut any_pressed = false;

        // Disable all pull-ups and input buffers before scanning
        for pin in self.pins.iter_mut() {
            pin.set_output_enable(false);
            pin.set_input_enable(false);
            pin.apply_input_config(&::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::None));
        }

        for row in 0..ROW {
            for col in 0..COL {
                let (out_idx, in_idx) = SCAN_MAP[row][col];
                if out_idx == in_idx { continue; }

                // Configure input pin with pull-up
                self.pins[in_idx].set_input_enable(true);
                self.pins[in_idx].apply_input_config(
                    &::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::Up),
                );

                // Configure output pin
                self.pins[out_idx].set_input_enable(false);
                self.pins[out_idx].set_low();
                self.pins[out_idx].set_output_enable(true);

                // Small delay to allow signal to stabilize
                ::embassy_time::block_for(::embassy_time::Duration::from_micros(10));

                let pressed = self.pins[in_idx].is_low();

                // Reset output pin to high-impedance
                self.pins[out_idx].set_output_enable(false);
                self.pins[out_idx].set_input_enable(false);
                self.pins[out_idx].apply_input_config(&::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::None));

                // Reset input pin to high-impedance
                self.pins[in_idx].set_input_enable(false);
                self.pins[in_idx].apply_input_config(&::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::None));

                if pressed { any_pressed = true; }

                let debounce_state = self.debouncer.detect_change_with_debounce(
                    row, col, pressed, &self.key_states[row][col],
                );

                if let ::rmk::debounce::DebounceState::Debounced = debounce_state {
                    self.key_states[row][col].toggle_pressed();
                    let event = ::rmk::event::KeyboardEvent::key(
                        row as u8, col as u8, self.key_states[row][col].pressed,
                    );
                    ::rmk::channel::KEY_EVENT_CHANNEL.send(event).await;
                }
            }
        }
        any_pressed
    }

    /// Enter deep sleep to save power
    async fn deep_sleep(&mut self) {
        use ::rmk::embassy_futures::select::select;
        let pull_up = ::esp_hal::gpio::InputConfig::default().with_pull(::esp_hal::gpio::Pull::Up);
        let (rows, cols) = self.pins.split_at_mut(6);

        // Configure columns as outputs LOW
        for c in cols.iter_mut() {
            c.set_input_enable(false);
            c.set_low();
            c.set_output_enable(true);
        }
        
        // Configure rows as inputs with pull-ups
        for r in rows.iter_mut() {
            r.apply_input_config(&pull_up);
            r.set_input_enable(true);
        }

        ::embassy_time::Timer::after_millis(5).await;

        // Split rows into pairs to avoid borrow checker issues
        let (r0, rest) = rows.split_at_mut(1);
        let (r1, rest) = rest.split_at_mut(1);
        let (r2, rest) = rest.split_at_mut(1);
        let (r3, rest) = rest.split_at_mut(1);
        let (r4, r5) = rest.split_at_mut(1);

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
}

// ================================================================
// IMPLEMENT INPUTDEVICE FOR DUPLEXMATRIX
// ================================================================

impl<'a, const ROW: usize, const COL: usize> ::rmk::input_device::InputDevice
    for DuplexMatrix<'a, ROW, COL>
{
    type KeyEventFuture<'f> = impl Future<Output = Option<::rmk::event::KeyboardEvent>> + 'f where Self: 'f;

    /// This is the main method called by RMK's keyboard runtime
    /// It should return the next key event, or None if no event
    fn read_key_event<'f>(&'f mut self) -> Self::KeyEventFuture<'f> {
        async move {
            // Perform a full scan
            let any_pressed = self.full_scan().await;
            
            // Track idle time
            if any_pressed {
                self.idle_scans = 0;
            } else {
                self.idle_scans = self.idle_scans.saturating_add(1);
            }

            // If we've been idle for ~5 minutes (20,000 scans * 15ms = 300s)
            // Enter deep sleep to save power
            if self.idle_scans >= 20_000 {
                self.idle_scans = 0;
                
                // Enter deep sleep - this will pause the async function
                // and wake when a key is pressed
                self.deep_sleep().await;
                
                // After waking, do a full scan to catch the key that woke us
                self.full_scan().await;
            }
            
            // Since we're using the KEY_EVENT_CHANNEL, we don't return events directly
            // Instead, we return None and let RMK poll the channel
            None
        }
    }
}

// ================================================================
// MAIN
// ================================================================

#[esp_rtos::main]
async fn main(_s: ::embassy_executor::Spawner) {
    ::esp_println::logger::init_logger_from_env();
    let p = ::esp_hal::init(
        ::esp_hal::Config::default()
            .with_cpu_clock(::esp_hal::clock::CpuClock::_80MHz),
    );

    ::esp_alloc::heap_allocator!(size: 96 * 1024);
    
    let timg0 = ::esp_hal::timer::timg::TimerGroup::new(p.TIMG0);
    let software_interrupt =
        ::esp_hal::interrupt::software::SoftwareInterruptControl::new(p.SW_INTERRUPT);
    ::esp_rtos::start(timg0.timer0, software_interrupt.software_interrupt0);
    
    // Disable ADC/TRNG to save ~1-2mA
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

    // ================================================================
    // CREATE THE DUPLEX MATRIX AND KEYBOARD
    // ================================================================
    
    // Create the pins for the matrix (12 pins for 6x6 duplex matrix)
    let pins: [::esp_hal::gpio::Flex<'static>; 12] = [
        ::esp_hal::gpio::Flex::new(p.GPIO4),  
        ::esp_hal::gpio::Flex::new(p.GPIO5),  
        ::esp_hal::gpio::Flex::new(p.GPIO6),  
        ::esp_hal::gpio::Flex::new(p.GPIO2),  
        ::esp_hal::gpio::Flex::new(p.GPIO8),  
        ::esp_hal::gpio::Flex::new(p.GPIO9),  
        ::esp_hal::gpio::Flex::new(p.GPIO0),  
        ::esp_hal::gpio::Flex::new(p.GPIO1),  
        ::esp_hal::gpio::Flex::new(p.GPIO3),  
        ::esp_hal::gpio::Flex::new(p.GPIO7),  
        ::esp_hal::gpio::Flex::new(p.GPIO10), 
        ::esp_hal::gpio::Flex::new(p.GPIO20), 
    ];

    static PINS: ::static_cell::StaticCell<[::esp_hal::gpio::Flex<'static>; 12]> = 
        ::static_cell::StaticCell::new();
    let pins_ref = PINS.init(pins);

    // Create the duplex matrix
    let matrix = DuplexMatrix::new(pins_ref);
    
    // ================================================================
    // CREATE THE KEYBOARD
    // ================================================================
    
    // We need to wrap the matrix in a Matrix struct
    // The Keyboard::new() expects a Matrix, not a direct InputDevice
    // However, Matrix implements InputDevice if the inner type does
    
    // Since DuplexMatrix implements InputDevice, Matrix will also implement InputDevice
    // But Matrix::new requires row and column pins, which we don't have in a duplex matrix
    
    // Option 1: Use DuplexMatrix directly as the input device
    // We need to spawn a task that drives the matrix
    
    // Spawn the matrix scanning task
    _s.spawn(duplex_matrix_task(matrix)).unwrap();

    // Create the keyboard with the keymap
    let mut keyboard = ::rmk::keyboard::Keyboard::new(&keymap);

    // ================================================================
    // RUN THE KEYBOARD
    // ================================================================
    
    use ::rmk::input_device::Runnable;
    ::rmk::embassy_futures::join::join(
        keyboard.run(),
        ::rmk::run_rmk(&keymap, &stack, &mut storage, rmk_config),
    ).await;
}

// ================================================================
// DUPLEX MATRIX TASK
// ================================================================

#[embassy_executor::task]
async fn duplex_matrix_task(mut matrix: DuplexMatrix<'static, ROW, COL>) {
    loop {
        // Read key events from the matrix
        // The read_key_event method handles scanning, debouncing, and deep sleep
        let _ = matrix.read_key_event().await;
        
        // Small yield to allow other tasks to run
        ::embassy_time::Timer::after_millis(1).await;
    }
}