use serde::{Deserialize, Serialize};
use tauri_plugin_global_shortcut::Shortcut;

#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Product {
    #[default]
    Domestic,
    London,
    Converted,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum Shape {
    #[default]
    Card,
    Mini,
}
#[derive(Clone, Copy, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum WidgetSize {
    Small,
    #[default]
    Medium,
    Large,
}

#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Settings {
    pub product: Product,
    pub refresh_seconds: u8,
    pub theme: Theme,
    pub background_opacity: u8,
    pub text_opacity: u8,
    pub shape: Shape,
    pub size: WidgetSize,
    pub always_on_top: bool,
    pub click_through: bool,
    pub autostart: bool,
    pub invert_colors: bool,
    pub hotkey: String,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            product: Product::Domestic,
            refresh_seconds: 5,
            theme: Theme::System,
            background_opacity: 96,
            text_opacity: 100,
            shape: Shape::Card,
            size: WidgetSize::Medium,
            always_on_top: true,
            click_through: false,
            autostart: false,
            invert_colors: false,
            hotkey: "Ctrl+Alt+G".into(),
        }
    }
}

#[derive(Deserialize)]
#[serde(tag = "kind", content = "value", rename_all = "camelCase")]
pub enum Patch {
    Product(Product),
    RefreshSeconds(u8),
    Theme(Theme),
    BackgroundOpacity(u8),
    TextOpacity(u8),
    Shape(Shape),
    Size(WidgetSize),
    AlwaysOnTop(bool),
    ClickThrough(bool),
    Autostart(bool),
    InvertColors(bool),
    Hotkey(String),
}

impl Settings {
    pub fn normalized(mut self) -> Self {
        self.refresh_seconds = self.refresh_seconds.clamp(3, 60);
        self.background_opacity = self.background_opacity.min(100);
        self.text_opacity = self.text_opacity.clamp(30, 100);
        if parse_hotkey(&self.hotkey).is_err() {
            self.hotkey = Self::default().hotkey;
        }
        self
    }

    pub fn apply(&mut self, patch: Patch) -> Result<(), String> {
        match patch {
            Patch::Product(v) => self.product = v,
            Patch::RefreshSeconds(v @ 3..=60) => self.refresh_seconds = v,
            Patch::Theme(v) => self.theme = v,
            Patch::BackgroundOpacity(v @ 0..=100) => self.background_opacity = v,
            Patch::TextOpacity(v @ 30..=100) => self.text_opacity = v,
            Patch::Shape(v) => self.shape = v,
            Patch::Size(v) => self.size = v,
            Patch::AlwaysOnTop(v) => self.always_on_top = v,
            Patch::ClickThrough(v) => self.click_through = v,
            Patch::Autostart(v) => self.autostart = v,
            Patch::InvertColors(v) => self.invert_colors = v,
            Patch::Hotkey(v) => {
                parse_hotkey(&v)?;
                self.hotkey = v.trim().to_owned();
            }
            _ => return Err("数值超出允许范围".into()),
        }
        Ok(())
    }

    pub fn dimensions(&self) -> (f64, f64) {
        let (w, h) = match self.shape {
            Shape::Card => (260.0, 150.0),
            Shape::Mini => (180.0, 36.0),
        };
        let scale = match self.size {
            WidgetSize::Small => 0.9,
            WidgetSize::Medium => 1.0,
            WidgetSize::Large => 1.2,
        };
        (f64::ceil(w * scale), f64::ceil(h * scale))
    }
}

pub fn parse_hotkey(value: &str) -> Result<Shortcut, String> {
    if value.len() > 64 {
        return Err("快捷键输入太长".into());
    }
    let value = value
        .trim()
        .parse::<Shortcut>()
        .map_err(|_| "快捷键无效，例如 Ctrl+Alt+G".to_owned())?;
    if value.mods.is_empty() {
        return Err("快捷键至少需要一个修饰键（Ctrl、Alt、Shift 或 Win）".into());
    }
    Ok(value)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn default_and_patch_wire_format() {
        let mut s = serde_json::from_str::<Settings>(r#"{"shape":"mini"}"#).unwrap();
        assert_eq!(s.refresh_seconds, 5);
        assert_eq!(s.dimensions(), (180.0, 36.0));
        s.apply(serde_json::from_str(r#"{"kind":"size","value":"large"}"#).unwrap())
            .unwrap();
        assert_eq!(s.dimensions(), (216.0, 44.0));
        assert!(s.apply(Patch::RefreshSeconds(2)).is_err());
        assert!(s.apply(Patch::TextOpacity(29)).is_err());
        assert!(s.apply(Patch::BackgroundOpacity(101)).is_err());
        assert_eq!(s.text_opacity, 100);
    }
    #[test]
    fn hotkey_cannot_capture_a_bare_letter() {
        assert!(parse_hotkey("G").is_err());
        let shortcut = parse_hotkey("Ctrl+Alt+G").unwrap();
        assert_eq!(
            parse_hotkey(&shortcut.to_string()).unwrap().id(),
            shortcut.id()
        );
    }
}
