//! Windows vurgu rengi (Ayarlar → Kişiselleştirme → Renkler); arayüz onu izler.

/// `#rrggbb`.
pub fn hex(r: u8, g: u8, b: u8) -> String {
    format!("#{r:02x}{g:02x}{b:02x}")
}

/// Windows'un vurgu rengi; okunamazsa (ya da Windows dışında) `None`.
#[cfg(windows)]
pub fn accent_color() -> Option<String> {
    use windows::UI::ViewManagement::{UIColorType, UISettings};
    let c = UISettings::new().ok()?.GetColorValue(UIColorType::Accent).ok()?;
    Some(hex(c.R, c.G, c.B))
}

#[cfg(not(windows))]
pub fn accent_color() -> Option<String> {
    None
}

/// Windows "Saydamlık efektleri" açık mı? Okunamazsa açık sayılır.
#[cfg(windows)]
pub fn transparency_enabled() -> bool {
    use windows::UI::ViewManagement::UISettings;
    UISettings::new().and_then(|u| u.AdvancedEffectsEnabled()).unwrap_or(true)
}

#[cfg(not(windows))]
pub fn transparency_enabled() -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_formats_lowercase_two_digits() {
        assert_eq!(hex(0, 100, 255), "#0064ff");
    }
}
