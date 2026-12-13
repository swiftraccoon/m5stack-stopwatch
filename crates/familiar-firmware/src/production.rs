//! Enforce release-only conditions before opening a save or accepting input.
//! The ROM and signed bootloader verify the signatures. This code only reads
//! provisioning state. It cannot enroll a device or authenticate a peer.

use esp_bootloader_esp_idf as idf;
use esp_hal::efuse;
use familiar_drivers::esp32s3::BootSettings;

#[cfg(debug_assertions)]
compile_error!("production requires a release profile with debug assertions disabled");

#[cfg(any(
    not(feature = "lan"),
    feature = "bluetooth",
    feature = "console",
    feature = "diagnostics",
    feature = "rest-test",
    feature = "watchdog-test",
    feature = "clock-sync",
    feature = "motion-test",
    feature = "voice-test",
    feature = "star-test",
    feature = "trail-test",
    feature = "friends-test",
    feature = "panel-capture",
    feature = "palette-test",
))]
compile_error!(
    "production requires a LAN build without Bluetooth, console, test or capture features"
);

// Use the Unix epoch for a reproducible descriptor. The release manifest
// records the source revision independently of the build machine's clock.
idf::esp_app_desc!(
    env!("CARGO_PKG_VERSION"),
    "familiar-prod",
    "00:00:00",
    "1970-01-01",
    idf::ESP_IDF_COMPATIBLE_VERSION,
    idf::MMU_PAGE_SIZE,
    0,
    u16::MAX,
    1
);

/// ESP32-S3 WR_DIS.SPI_BOOT_CRYPT_CNT is bit four. See the Espressif
/// eFuse table linked in docs/production.md. The HAL exposes the whole word.
pub fn provisioned() -> bool {
    use efuse::read_bit;
    const CRYPT_LOCK: u32 = 1 << 4;
    BootSettings {
        secure_boot: read_bit(efuse::SECURE_BOOT_EN),
        direct_boot_disabled: read_bit(efuse::DIS_DIRECT_BOOT),
        flash_encrypted: esp_storage::flash_encryption(),
        encryption_count_locked: efuse::read_field_le::<u32>(efuse::WR_DIS) & CRYPT_LOCK != 0,
        manual_encryption_disabled: read_bit(efuse::DIS_DOWNLOAD_MANUAL_ENCRYPT),
        download_icache_disabled: read_bit(efuse::DIS_DOWNLOAD_ICACHE),
        download_dcache_disabled: read_bit(efuse::DIS_DOWNLOAD_DCACHE),
        pad_jtag_disabled: read_bit(efuse::DIS_PAD_JTAG),
        usb_jtag_disabled: read_bit(efuse::DIS_USB_JTAG),
        usb_serial_jtag_disabled: read_bit(efuse::DIS_USB_SERIAL_JTAG),
        download_disabled: read_bit(efuse::DIS_DOWNLOAD_MODE),
        secure_download: read_bit(efuse::ENABLE_SECURITY_DOWNLOAD),
    }
    .allows_production()
}
