mod palettes;

use rune::Color;
use std::sync::LazyLock;
use yingke_core::{ColorTheme, Settings};

pub struct Palette {
    pub id: ColorTheme,
    pub name: &'static str,
    pub background: Color,
    pub surface: Color,
    pub sidebar: Color,
    pub foreground: Color,
    pub muted_foreground: Color,
    pub muted: Color,
    pub border: Color,
    pub primary: Color,
    pub primary_foreground: Color,
    pub accent: Color,
    pub selected: Color,
    pub ring: Color,
    pub danger: Color,
    pub success: Color,
}

pub struct MediaColors {
    pub background: Color,
    pub text: Color,
    pub control: Color,
    pub track: Color,
    pub ink: Color,
    pub scrim: Color,
    pub chip: Color,
    pub lower: Color,
}

pub static MEDIA: LazyLock<MediaColors> = LazyLock::new(|| MediaColors {
    background: Color::srgb(0x090a0e),
    text: Color::WHITE,
    control: Color::srgba(0xffffff23),
    track: Color::srgba(0xffffff45),
    ink: Color::srgb(0x101720),
    scrim: Color::srgb(0x040b14),
    chip: Color::srgba(0x080e178c),
    lower: Color::srgba(0x09101ab8),
});

pub fn readable(color: Color, background: Color) -> Color {
    if color.contrast(background) >= 4.5 {
        return color;
    }
    let ink = if Color::BLACK.contrast(background) > Color::WHITE.contrast(background) {
        Color::BLACK
    } else {
        Color::WHITE
    };
    for step in 1..10 {
        let adjusted = color.mix(ink, step as f32 / 10.);
        if adjusted.contrast(background) >= 4.5 {
            return adjusted;
        }
    }
    ink
}

pub static PALETTES: LazyLock<[Palette; ColorTheme::ALL.len()]> = LazyLock::new(|| {
    ColorTheme::ALL.map(|id| {
        let mut p = palettes::palette(id);
        p.primary_foreground = readable(p.primary_foreground, p.primary);
        for bg in [p.background, p.surface, p.sidebar, p.muted] {
            p.muted_foreground = readable(p.muted_foreground, bg);
        }
        p.success = readable(p.success, p.background);
        p.danger = readable(p.danger, p.muted);
        p
    })
});

pub fn palette(settings: &Settings, dark: bool) -> &'static Palette {
    let id = if dark {
        settings.dark_theme
    } else {
        settings.light_theme
    };
    &PALETTES[id as usize]
}

#[cfg(test)]
mod tests {
    use super::*;
    use yingke_core::ThemeMode;

    #[test]
    fn theme_mode_selects_independent_palettes() {
        let mut settings = Settings::default();
        assert_eq!(settings.theme_mode, ThemeMode::System);
        assert_eq!(palette(&settings, false).id, ColorTheme::RosePineDawn);
        assert_eq!(palette(&settings, true).id, ColorTheme::RosePineMoon);
        settings.light_theme = ColorTheme::AyuMirage;
        settings.dark_theme = ColorTheme::CatppuccinLatte;
        for system_dark in [false, true] {
            assert_eq!(ThemeMode::System.is_dark(system_dark), system_dark);
            assert_eq!(
                palette(&settings, ThemeMode::Light.is_dark(system_dark)).id,
                settings.light_theme
            );
            assert_eq!(
                palette(&settings, ThemeMode::Dark.is_dark(system_dark)).id,
                settings.dark_theme
            );
        }
    }

    #[test]
    fn all_palettes_round_trip_and_keep_text_legible() {
        for (index, p) in PALETTES.iter().enumerate() {
            assert_eq!(p.id as usize, index);
            let settings = Settings {
                light_theme: p.id,
                dark_theme: p.id,
                ..Default::default()
            };
            let json = serde_json::to_string(&settings).unwrap();
            assert_eq!(serde_json::from_str::<Settings>(&json).unwrap(), settings);
            for (fg, bg) in [
                (p.foreground, p.background),
                (p.primary_foreground, p.primary),
                (p.muted_foreground, p.background),
                (p.muted_foreground, p.surface),
                (p.muted_foreground, p.sidebar),
                (p.muted_foreground, p.muted),
                (p.success, p.background),
                (p.danger, p.muted),
            ] {
                assert!(fg.contrast(bg) >= 4.5, "{}", p.name);
            }
            assert!(p.primary.contrast(MEDIA.background) >= 3., "{}", p.name);
        }
    }
}
