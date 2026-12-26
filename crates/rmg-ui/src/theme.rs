// SPDX-License-Identifier: MIT
//! Light or dark windows (Options ▸ Theme), kept in `~/.rmagic/theme`. The layout keeps the
//! colours of its technology.

use eframe::egui::{self, Color32, ThemePreference};

/// The menu options, and the word each is saved as.
pub const THEMES: [(&str, &str, ThemePreference); 3] = [
    ("Theme > System", "system", ThemePreference::System),
    ("Theme > Light", "light", ThemePreference::Light),
    ("Theme > Dark", "dark", ThemePreference::Dark),
];

/// The user's choice; the system's theme if there is none.
pub fn load() -> ThemePreference {
    let saved = crate::help::user_path("theme").and_then(|p| std::fs::read_to_string(p).ok());
    parse(&saved.unwrap_or_default())
}

fn parse(text: &str) -> ThemePreference {
    THEMES
        .iter()
        .find(|t| t.1 == text.trim())
        .map_or(ThemePreference::System, |t| t.2)
}

/// Keep the choice for the next start.
pub fn save(theme: ThemePreference) -> std::io::Result<()> {
    let word = THEMES.iter().find(|t| t.2 == theme).map_or("", |t| t.1);
    let Some(path) = crate::help::user_path("theme") else {
        return Ok(());
    };
    if let Some(d) = path.parent() {
        std::fs::create_dir_all(d)?;
    }
    std::fs::write(path, format!("{word}\n"))
}

/// A text colour chosen for a light background, made lighter on a dark one.
pub fn ink(ui: &egui::Ui, r: u8, g: u8, b: u8) -> Color32 {
    let light = |v: u8| {
        if ui.visuals().dark_mode {
            v / 2 + 127
        } else {
            v
        }
    };
    Color32::from_rgb(light(r), light(g), light(b))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn saved_words() {
        for (_, word, theme) in THEMES {
            assert_eq!(parse(&format!("{word}\r\n")), theme);
        }
        assert_eq!(parse("purple"), ThemePreference::System);
        assert_eq!(parse(""), ThemePreference::System);
    }

    #[test]
    fn menu_has_every_theme() {
        let menus = crate::menus::load();
        for (label, ..) in THEMES {
            let path = crate::menus::path("Options", label);
            assert!(crate::menus::find(&menus, &Default::default(), &path).is_some());
        }
    }
}
