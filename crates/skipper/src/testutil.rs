//! Helpers shared by unit tests.

/// `BatteryLow` -> `battery_low`.
pub(crate) fn snake_case(debug: &str) -> String {
    let mut out = String::new();
    for (i, c) in debug.chars().enumerate() {
        if c.is_uppercase() && i > 0 {
            out.push('_');
        }
        out.extend(c.to_lowercase());
    }
    out
}
