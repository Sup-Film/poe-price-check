//! รายชื่อลีกจาก poe.ninja + ตัดสินใจย้ายลีกเมื่อลีกที่ตั้งไว้จบแล้ว.
//!
//! index-state แบ่งเป็นสองกอง: `economyLeagues` (ยังเล่นอยู่ ลีกใหม่สุดมาก่อน) และ
//! `oldEconomyLeagues` (จบแล้ว ราคาค้าง). ลีกที่จบแล้วย้ายไปลีกปัจจุบันตัวแรกที่เป็นประเภทเดียวกัน.
//! ลีกที่ยังเล่นอยู่ ลีกถาวร และชื่อที่ผู้ใช้พิมพ์เอง (ไม่อยู่ในกองไหน) จะไม่ถูกแตะ.

use serde_json::Value;

/// ใช้เฉพาะตอนยังไม่มี config หรือต่อ poe.ninja ไม่ได้ ลีกจบเมื่อไหร่โปรแกรมย้ายให้เอง.
pub const DEFAULT_LEAGUE: &str = "Conquerors of Wraeclast";

#[derive(Clone, Debug, PartialEq)]
pub struct League {
    pub name: String,
    pub hardcore: bool,
}

#[derive(Clone, Debug, PartialEq)]
pub struct LeagueIndex {
    pub current: Vec<League>,
    pub ended: Vec<League>,
}

impl LeagueIndex {
    /// ชื่อลีกที่ยังเล่นอยู่ ตามลำดับของ poe.ninja.
    pub fn names(&self) -> Vec<String> {
        self.current.iter().map(|l| l.name.clone()).collect()
    }

    /// ลีกปัจจุบันประเภทเดียวกัน ถ้า `league` จบแล้ว; `None` = ไม่ต้องย้าย.
    pub fn successor(&self, league: &str) -> Option<&str> {
        let key = league.trim().to_lowercase();
        let find = |group: &[League]| group.iter().position(|l| l.name.to_lowercase() == key);
        if find(&self.current).is_some() {
            return None;
        }
        let ended = &self.ended[find(&self.ended)?];
        self.current.iter().find(|l| l.hardcore == ended.hardcore).map(|l| l.name.as_str())
    }
}

fn parse_group(entries: Option<&Value>) -> Vec<League> {
    let mut leagues: Vec<League> = Vec::new();
    for entry in entries.and_then(Value::as_array).into_iter().flatten() {
        let Some(name) = entry.get("name").and_then(Value::as_str).filter(|n| !n.is_empty()) else {
            continue;
        };
        let lowered = name.to_lowercase();
        if leagues.iter().any(|l| l.name.to_lowercase() == lowered) {
            continue;
        }
        let hardcore = entry
            .get("hardcore")
            .and_then(Value::as_bool)
            .unwrap_or_else(|| lowered.starts_with("hc ") || lowered.contains("hardcore"));
        leagues.push(League { name: name.to_owned(), hardcore });
    }
    leagues
}

pub fn parse_index_state(raw: &str) -> Result<LeagueIndex, String> {
    let obj: Value = serde_json::from_str(raw).map_err(|e| e.to_string())?;
    if !obj.is_object() {
        return Err("index-state: expected a JSON object".into());
    }
    Ok(LeagueIndex {
        current: parse_group(obj.get("economyLeagues")),
        ended: parse_group(obj.get("oldEconomyLeagues")),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn index() -> LeagueIndex {
        parse_index_state(
            r#"{"economyLeagues": [{"name": "New", "hardcore": false}, {"name": "HC New"}, {"name": "Standard"},
                                   {"name": "standard"}, {"name": ""}, null, "bad", {"name": "Hardcore"}],
                "oldEconomyLeagues": [{"name": "Old"}, {"name": "HC Old", "hardcore": true}]}"#,
        )
        .unwrap()
    }

    #[test]
    fn names_should_skip_bad_and_repeated_entries() {
        assert_eq!(index().names(), ["New", "HC New", "Standard", "Hardcore"]);
    }

    #[test]
    fn ended_league_should_move_to_the_same_kind() {
        assert_eq!(index().successor("  old "), Some("New"));
        assert_eq!(index().successor("HC Old"), Some("HC New"));
    }

    #[test]
    fn running_permanent_and_private_leagues_should_stay() {
        assert!(
            ["New", "Standard", "Hardcore", "My League (PL1)"].iter().all(|l| index().successor(l).is_none())
        );
    }

    #[test]
    fn league_should_stay_when_no_running_league_is_the_same_kind() {
        let index = parse_index_state(
            r#"{"economyLeagues": [{"name": "Standard"}], "oldEconomyLeagues": [{"name": "HC Old"}]}"#,
        );
        assert_eq!(index.unwrap().successor("HC Old"), None);
    }
}
