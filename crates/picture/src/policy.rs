/// Window-only display strength; never part of an editable image or its history.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Opacity {
    #[default]
    Full,
    Eighty,
    Sixty,
    Forty,
    Twenty,
}
impl Opacity {
    pub const ALL: [Self; 5] = [
        Self::Full,
        Self::Eighty,
        Self::Sixty,
        Self::Forty,
        Self::Twenty,
    ];
    pub const fn percent(self) -> u8 {
        match self {
            Self::Full => 100,
            Self::Eighty => 80,
            Self::Sixty => 60,
            Self::Forty => 40,
            Self::Twenty => 20,
        }
    }
    pub fn from_percent(value: i32) -> Option<Self> {
        Self::ALL
            .into_iter()
            .find(|v| i32::from(v.percent()) == value)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Policy {
    pub locked: bool,
    pub passthrough: bool,
    pub opacity: Opacity,
}
