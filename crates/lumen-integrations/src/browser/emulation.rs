//! Device emulation presets applied through `Emulation.*` CDP commands.

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct DevicePreset {
    pub id: &'static str,
    pub name: &'static str,
    pub width: u32,
    pub height: u32,
    pub device_scale_factor: f64,
    pub mobile: bool,
    pub user_agent: &'static str,
}

const CHROME_UA: &str = "Mozilla/5.0 (X11; Linux x86_64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Safari/537.36";
const IOS_UA: &str = "Mozilla/5.0 (iPhone; CPU iPhone OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
const IPAD_UA: &str = "Mozilla/5.0 (iPad; CPU OS 18_0 like Mac OS X) AppleWebKit/605.1.15 (KHTML, like Gecko) Version/18.0 Mobile/15E148 Safari/604.1";
const ANDROID_UA: &str = "Mozilla/5.0 (Linux; Android 14; Pixel 7) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/131.0.0.0 Mobile Safari/537.36";

pub const DEVICE_PRESETS: &[DevicePreset] = &[
    DevicePreset {
        id: "iphone-15",
        name: "iPhone 15",
        width: 393,
        height: 852,
        device_scale_factor: 3.0,
        mobile: true,
        user_agent: IOS_UA,
    },
    DevicePreset {
        id: "iphone-se",
        name: "iPhone SE",
        width: 375,
        height: 667,
        device_scale_factor: 2.0,
        mobile: true,
        user_agent: IOS_UA,
    },
    DevicePreset {
        id: "pixel-7",
        name: "Pixel 7",
        width: 412,
        height: 915,
        device_scale_factor: 2.625,
        mobile: true,
        user_agent: ANDROID_UA,
    },
    DevicePreset {
        id: "ipad-mini",
        name: "iPad mini",
        width: 744,
        height: 1133,
        device_scale_factor: 2.0,
        mobile: true,
        user_agent: IPAD_UA,
    },
    DevicePreset {
        id: "desktop-1440",
        name: "Desktop 1440",
        width: 1440,
        height: 900,
        device_scale_factor: 1.0,
        mobile: false,
        user_agent: CHROME_UA,
    },
    DevicePreset {
        id: "desktop-1280",
        name: "Desktop 1280",
        width: 1280,
        height: 800,
        device_scale_factor: 1.0,
        mobile: false,
        user_agent: CHROME_UA,
    },
];

/// Preset by exact id, case-insensitive.
pub fn device_preset(id: &str) -> Option<&'static DevicePreset> {
    let wanted = id.trim();
    DEVICE_PRESETS
        .iter()
        .find(|preset| preset.id.eq_ignore_ascii_case(wanted))
}

/// Preset by id or display name, case-insensitive (for slash commands).
pub fn find_device_preset(text: &str) -> Option<&'static DevicePreset> {
    let wanted = text.trim();
    DEVICE_PRESETS.iter().find(|preset| {
        preset.id.eq_ignore_ascii_case(wanted) || preset.name.eq_ignore_ascii_case(wanted)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn presets_are_unique_and_findable() {
        let mut ids = HashSet::new();
        for preset in DEVICE_PRESETS {
            assert!(ids.insert(preset.id), "duplicate id {}", preset.id);
            assert!(preset.width > 0 && preset.height > 0);
            assert!(preset.device_scale_factor >= 1.0);
            assert!(preset.name.chars().all(|ch| !ch.is_control()));
            assert_eq!(device_preset(preset.id).map(|p| p.id), Some(preset.id));
            assert_eq!(
                find_device_preset(preset.name).map(|p| p.id),
                Some(preset.id)
            );
        }
        assert!(device_preset("  IPHONE-15 ").is_some());
        assert!(device_preset("nope").is_none());
        assert!(find_device_preset("").is_none());
        assert!(DEVICE_PRESETS.iter().any(|preset| preset.mobile));
        assert!(DEVICE_PRESETS.iter().any(|preset| !preset.mobile));
    }
}
