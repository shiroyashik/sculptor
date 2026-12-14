use serde::{Deserialize, Serialize};

pub const SPECIAL_COUNT: usize = 7;
pub const PRIDE_COUNT: usize = 25;

macro_rules! define_badges {
    (
        $(#[$meta:meta])*
        $name:ident {
            $( $variant:ident = $idx:literal => $desc:literal
            ),* $(,)?
        }
    ) => {
        $(#[$meta])*
        #[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
        #[repr(u8)]
        pub enum $name {
            $( $variant = $idx, )*
        }

        impl $name {
            /// Badges count
            pub const COUNT: usize = [ $( $idx, )* ].len();

            /// All badges
            pub const ALL: [Self; Self::COUNT] = [ $( Self::$variant, )* ];

            /// Get index
            pub const fn index(self) -> usize { self as usize }

            /// Find By Index (None - Out of Bounds)
            pub fn from_index(index: usize) -> Option<Self> {
                Self::ALL.get(index).copied()
            }

            /// Badge name (hover text)
            pub const fn desc(self) -> &'static str {
                match self { $( Self::$variant => $desc, )* }
            }
        }

        impl std::fmt::Display for $name {
            fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
                f.write_str(self.desc())
            }
        }
    };
}

define_badges! {
    /// Special one's ~*
    SpecialBadge {
        Dev           = 0 => "Figura Developer!",
        DiscordStaff  = 1 => "Official Figura Discord Staff!",
        Contest       = 2 => "Figura contest winner! GG!",
        Donator       = 3 => "Thank you for supporting the Figura mod!",
        Translator    = 4 => "Figura mod Translator!",
        TextureArtist = 5 => "Figura mod Texture Artist!",
        Immortalized  = 6 => "Immortalized!",
    }
}

define_badges! {
    PrideBadge {
        Agender      =  0 => "Agender",
        Aroace       =  1 => "Aroace",
        Aromantic    =  2 => "Aromantic",
        Asexual      =  3 => "Asexual",
        Bigender     =  4 => "Bigender",
        Bisexual     =  5 => "Bisexual",
        Demiboy      =  6 => "Demiboy",
        Demigender   =  7 => "Demigender",
        Demigirl     =  8 => "Demigirl",
        Demiromantic =  9 => "Demiromantic",
        Demisexual   = 10 => "Demisexual",
        Disability   = 11 => "Disability",
        Finsexual    = 12 => "Finsexual",
        GayMen       = 13 => "Gay Man",
        Genderfae    = 14 => "Genderfae",
        Genderfluid  = 15 => "Genderfluid",
        Genderqueer  = 16 => "Genderqueer",
        Intersex     = 17 => "Intersex",
        Lesbian      = 18 => "Lesbian",
        NonBinary    = 19 => "Non-Binary",
        Pansexual    = 20 => "Pansexual",
        Plural       = 21 => "Plural",
        Polysexual   = 22 => "Polysexual",
        Pride        = 23 => "Pride",
        Transgender  = 24 => "Transgender",
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct EquippedBadges {
    #[serde(default)]
    pub special: [u8; SPECIAL_COUNT],

    #[serde(default)]
    pub pride: [u8; PRIDE_COUNT],
}

impl Default for EquippedBadges {
    /// just empty
    fn default() -> Self {
        Self { special: [0; SPECIAL_COUNT], pride: [0; PRIDE_COUNT] }
    }
}

impl EquippedBadges {
    pub fn is_equipped_special(&self, badge: SpecialBadge) -> bool {
        self.special[badge.index()] != 0
    }

    pub fn is_equipped_pride(&self, badge: PrideBadge) -> bool {
        self.pride[badge.index()] != 0
    }

    pub fn equip_special(&mut self, badge: SpecialBadge) {
        self.special[badge.index()] = 1;
    }

    pub fn unequip_special(&mut self, badge: SpecialBadge) {
        self.special[badge.index()] = 0;
    }

    pub fn equip_pride(&mut self, badge: PrideBadge) -> Option<PrideBadge> {
        let previous = self.pride();
        self.pride = [0; PRIDE_COUNT];
        self.pride[badge.index()] = 1;
        previous
    }

    pub fn unequip_pride(&mut self) -> Option<PrideBadge> {
        let previous = self.pride();
        self.pride = [0; PRIDE_COUNT];
        previous
    }

    /// Display all equipped Special badges
    pub fn equipped_special(&self) -> impl Iterator<Item = SpecialBadge> + '_ {
        SpecialBadge::ALL.iter().copied().filter(|b| self.is_equipped_special(*b))
    }

    /// Display all equipped Pride badges
    pub fn equipped_pride(&self) -> impl Iterator<Item = PrideBadge> + '_ {
        PrideBadge::ALL.iter().copied().filter(|b| self.is_equipped_pride(*b))
    }

    /// Display the Pride badge shown in Figura
    /// Figura draws only one Pride badge with biggest index
    pub fn pride(&self) -> Option<PrideBadge> {
        self.pride
            .iter()
            .rposition(|&v| v != 0)
            .and_then(PrideBadge::from_index)
    }

    /// Build Special array
    pub fn special_bits(on: &[SpecialBadge]) -> [u8; SPECIAL_COUNT] {
        let mut arr = [0u8; SPECIAL_COUNT];
        for b in on { arr[b.index()] = 1; }
        arr
    }

    /// Build Pride array
    pub fn pride_bits(on: &[PrideBadge]) -> [u8; PRIDE_COUNT] {
        let mut arr = [0u8; PRIDE_COUNT];
        for b in on { arr[b.index()] = 1; }
        arr
    }

    /// No badges equiped?
    pub fn is_empty(&self) -> bool {
        self.special.iter().all(|&v| v == 0) && self.pride.iter().all(|&v| v == 0)
    }
}