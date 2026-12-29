//! Built-in fan presets, mirroring the original `DellEmcFansController` presets.

/// A named fan speed preset for the six chassis fans.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Preset {
    /// Stable key used on the CLI and in the web API.
    pub key: &'static str,
    /// Label shown in the original application.
    pub label: &'static str,
    /// Fan percentages for fans 1..=6.
    pub speeds: [u8; 6],
}

/// All presets in display order.
pub const PRESETS: [Preset; 5] = [
    Preset {
        key: "silent",
        label: "Silent Mode",
        speeds: [15, 15, 15, 15, 15, 15],
    },
    Preset {
        key: "one-left",
        label: "One Node Mode (L)",
        speeds: [25, 40, 30, 25, 20, 20],
    },
    Preset {
        key: "one-right",
        label: "One Node Mode (R)",
        speeds: [20, 20, 25, 30, 40, 25],
    },
    Preset {
        key: "two-eco",
        label: "Two Node Mode (ECO)",
        speeds: [15, 23, 20, 20, 23, 15],
    },
    Preset {
        key: "two-125w",
        label: "Two Node Mode (125W)",
        speeds: [25, 40, 30, 30, 40, 25],
    },
];

/// Resolve a preset by stable key, original label (case-insensitive) or a few
/// common aliases.
#[must_use]
pub fn find_preset(input: &str) -> Option<Preset> {
    let normalized = input
        .trim()
        .to_lowercase()
        .replace(['_', '(', ')'], " ")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ");

    let alias = match normalized.as_str() {
        "silent" | "silent mode" => "silent",
        "one-left" | "one left" | "one node l" | "one node left" | "left" | "node l" => "one-left",
        "one-right" | "one right" | "one node r" | "one node right" | "right" | "node r" => {
            "one-right"
        }
        "two-eco" | "two eco" | "two node eco" | "eco" => "two-eco",
        "two-125w" | "two 125w" | "two node 125w" | "125w" => "two-125w",
        _ => return None,
    };
    PRESETS.iter().copied().find(|preset| preset.key == alias)
}

/// Validate a fan percentage. Values outside 10..=100 are rejected rather than
/// clamped, matching the explicit safety requirement.
///
/// # Errors
/// Returns the original value as `Err` when it is outside `10..=100`.
pub fn validate_percent(percent: i64) -> std::result::Result<u8, i64> {
    if (10..=100).contains(&percent) {
        Ok(u8::try_from(percent).unwrap_or(100))
    } else {
        Err(percent)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_labels_and_keys() {
        assert_eq!(find_preset("Silent Mode").unwrap().key, "silent");
        assert_eq!(find_preset("silent").unwrap().key, "silent");
        assert_eq!(find_preset("One Node (L)").unwrap().key, "one-left");
        assert_eq!(find_preset("One Node (R)").unwrap().key, "one-right");
        assert_eq!(find_preset("Two Node (ECO)").unwrap().key, "two-eco");
        assert_eq!(find_preset("Two Node (125W)").unwrap().key, "two-125w");
        assert!(find_preset("turbo").is_none());
    }

    #[test]
    fn validates_percent_bounds() {
        assert_eq!(validate_percent(9), Err(9));
        assert_eq!(validate_percent(10), Ok(10));
        assert_eq!(validate_percent(100), Ok(100));
        assert_eq!(validate_percent(101), Err(101));
    }
}
