#![no_std]
#![no_main]

use esp_alloc as _;
use esp_backtrace as _;

// RMK's macro reads your keyboard.toml and generates the entire
// BidirectionalMatrix, BLE stack, and deep-sleep executor automatically!
#[rmk::main]
async fn main(_spawner: embassy_executor::Spawner) {
    // The framework handles the rest.
}