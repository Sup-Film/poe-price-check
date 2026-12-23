//! ปุ่มที่ตั้งเป็นปุ่มลัดได้.

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Key {
    pub name: &'static str,
    /// virtual-key code ของ Windows.
    pub code: u32,
}

const fn key(name: &'static str, code: u32) -> Key {
    Key { name, code }
}

impl Key {
    pub const F6: Key = key("F6", 0x75);
    pub const F7: Key = key("F7", 0x76);
    pub const F8: Key = key("F8", 0x77);
    pub const F9: Key = key("F9", 0x78);
    pub const F10: Key = key("F10", 0x79);
    pub const F11: Key = key("F11", 0x7A);
    pub const F12: Key = key("F12", 0x7B);

    /// ทุกปุ่ม ตามลำดับที่โชว์ในหน้าตั้งค่า.
    pub const ALL: [Key; 18] = [
        key("F1", 0x70),
        key("F2", 0x71),
        key("F3", 0x72),
        key("F4", 0x73),
        key("F5", 0x74),
        Self::F6,
        Self::F7,
        Self::F8,
        Self::F9,
        Self::F10,
        Self::F11,
        Self::F12,
        key("Insert", 0x2D),
        key("Delete", 0x2E),
        key("Home", 0x24),
        key("End", 0x23),
        key("PgUp", 0x21),
        key("PgDn", 0x22),
    ];

    pub fn parse(name: &str) -> Option<Key> {
        Self::ALL.into_iter().find(|key| key.name == name)
    }
}
