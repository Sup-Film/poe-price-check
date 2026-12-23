//! ชื่อไอเทมกว้าง ๆ ที่โชว์ไอคอนเฉพาะแทนราคา เช่น "5x Random Currency" -> กระจก.

use crate::normalizer::normalize;
use crate::scan::{Quantity, split_quantity};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SpecialIcon {
    Mirror,
    Mageblood,
}

#[derive(Clone, Debug, PartialEq)]
pub struct Special {
    pub icon: SpecialIcon,
    pub text: String,
}

/// คำสำคัญที่ normalize แล้ว เรียงจากเจาะจงไปกว้าง ตัวแรกที่เจอในบรรทัดชนะ.
const SPECIALS: [(&str, SpecialIcon); 5] = [
    ("random currency", SpecialIcon::Mirror),
    ("rare unique item", SpecialIcon::Mageblood),
    ("unique belt", SpecialIcon::Mageblood),
    ("unique jewellery", SpecialIcon::Mageblood),
    ("unique jewelry", SpecialIcon::Mageblood),
];

pub fn match_special(raw_text: &str) -> Option<Special> {
    let name = normalize(raw_text);
    let (_, icon) = SPECIALS.into_iter().find(|(needle, _)| name.contains(needle))?;
    let text = match icon {
        SpecialIcon::Mageblood => "Mageblood".to_owned(),
        SpecialIcon::Mirror => match split_quantity(raw_text).0 {
            Quantity::Unstated => "5x".to_owned(),
            Quantity::Count(count) => format!("{count}x"),
            Quantity::Unreadable => "?x".to_owned(),
        },
    };
    Some(Special { icon, text })
}
