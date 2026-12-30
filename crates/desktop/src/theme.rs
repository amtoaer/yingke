use rune::Color;
use serde::Deserialize;
use std::{collections::HashMap, ops::Index, sync::LazyLock};
use yingke_core::Settings;

#[derive(Deserialize)]
struct File {
    id: String,
    name: String,
    pair: String,
    scheme: String,
    tokens: HashMap<String, String>,
}
pub struct Theme {
    pub id: String,
    pub name: String,
    pair: String,
    pub dark: bool,
    tokens: HashMap<String, Color>,
}
impl Index<&str> for Theme {
    type Output = Color;
    fn index(&self, k: &str) -> &Color {
        &self.tokens[k]
    }
}
fn color(s: &str) -> Color {
    assert!(s.starts_with('#') && (s.len() == 7 || s.len() == 9));
    let c = Color::srgb(u32::from_str_radix(&s[1..7], 16).unwrap());
    if s.len() == 9 {
        c.alpha(u8::from_str_radix(&s[7..], 16).unwrap() as f32 / 255.)
    } else {
        c
    }
}
pub static THEMES: LazyLock<Vec<Theme>> = LazyLock::new(|| {
    let files: Vec<File> =
        serde_json::from_str(include_str!("../../../assets/themes.json")).unwrap();
    files
        .into_iter()
        .map(|f| Theme {
            id: f.id,
            name: f.name,
            pair: f.pair,
            dark: f.scheme == "dark",
            tokens: f.tokens.into_iter().map(|(k, v)| (k, color(&v))).collect(),
        })
        .collect()
});
pub fn choose(settings: &Settings, system: bool) -> &'static Theme {
    let t = THEMES
        .iter()
        .find(|t| t.id == settings.theme)
        .unwrap_or(&THEMES[0]);
    if settings.follow_system {
        pair(t, system)
    } else {
        t
    }
}
pub fn pair(t: &Theme, dark: bool) -> &'static Theme {
    THEMES
        .iter()
        .find(|alt| alt.pair == t.pair && alt.dark == dark)
        .unwrap_or(&THEMES[0])
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn every_theme_and_system_pair() {
        assert_eq!(THEMES.len(), 8);
        for t in THEMES.iter() {
            assert_eq!(t.tokens.len(), 45);
            for k in THEMES[0].tokens.keys() {
                let _ = t[k];
            }
            let mut p = Settings {
                theme: t.id.clone(),
                ..Settings::default()
            };
            assert_eq!(choose(&p, false).pair, t.pair);
            assert!(choose(&p, true).dark);
            assert!(!choose(&p, false).dark);
            p.follow_system = false;
            assert_eq!(choose(&p, !t.dark).id, t.id);
        }
    }
}
