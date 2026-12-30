use serde::{Deserialize, Serialize};

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ThemeMode {
    System,
    Light,
    Dark,
}

impl ThemeMode {
    pub fn is_dark(self, system_dark: bool) -> bool {
        match self {
            Self::System => system_dark,
            Self::Light => false,
            Self::Dark => true,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "kebab-case")]
pub enum ColorTheme {
    EverforestLight,
    EverforestDark,
    CatppuccinLatte,
    CatppuccinFrappe,
    CatppuccinMacchiato,
    CatppuccinMocha,
    AyuLight,
    AyuDark,
    AyuMirage,
    RosePineDawn,
    RosePineMoon,
    KanagawaLotus,
    KanagawaWave,
    OneLight,
    OneDark,
    GruvboxLight,
    GruvboxDark,
    DraculaLight,
    DraculaDark,
}

impl ColorTheme {
    pub const ALL: [Self; 19] = [
        Self::EverforestLight,
        Self::EverforestDark,
        Self::CatppuccinLatte,
        Self::CatppuccinFrappe,
        Self::CatppuccinMacchiato,
        Self::CatppuccinMocha,
        Self::AyuLight,
        Self::AyuDark,
        Self::AyuMirage,
        Self::RosePineDawn,
        Self::RosePineMoon,
        Self::KanagawaLotus,
        Self::KanagawaWave,
        Self::OneLight,
        Self::OneDark,
        Self::GruvboxLight,
        Self::GruvboxDark,
        Self::DraculaLight,
        Self::DraculaDark,
    ];
}
