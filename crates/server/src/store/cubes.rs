//! The smart cubes that this machine has met, as one small record.

use rusqlite::OptionalExtension;
use serde::{Deserialize, Serialize};
use twist_machine::store::Result;
use twist_smartcube::Address;
use twist_smartcube::belief::Difference;

use super::{SqliteStore, failed, to_json};

const KEY: &str = "smart_cubes";

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SavedCube {
    pub address: Address,
    pub name: String,
    /// It's only taken again if somebody picks it.
    pub forgotten: bool,
    /// What its own idea of itself is off by, the latest first.
    pub differences: Vec<Difference>,
}

impl SqliteStore {
    /// A record that can't be read counts as empty, since the cubes only need to be met again.
    pub fn smart_cubes(&self) -> Result<Vec<SavedCube>> {
        let text: Option<String> = self
            .db()
            .query_row("SELECT value FROM meta WHERE key = ?1", [KEY], |r| r.get(0))
            .optional()
            .map_err(failed)?;
        Ok(text.and_then(|t| serde_json::from_str(&t).ok()).unwrap_or_default())
    }

    pub fn save_smart_cubes(&self, cubes: &[SavedCube]) -> Result<()> {
        let change =
            "INSERT INTO meta VALUES (?1, ?2) ON CONFLICT (key) DO UPDATE SET value = excluded.value";
        self.db().execute(change, [KEY, &to_json(&cubes)?]).map_err(failed)?;
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use twist_cube::Cube;
    use twist_types::{Amount, Face, Turn};

    use super::*;

    #[test]
    fn cubes_survive_a_restart() {
        let folder = tempfile::tempdir().unwrap();
        let open = || SqliteStore::open(folder.path(), "mock").unwrap();
        assert_eq!(open().smart_cubes().unwrap(), []);
        let turned = Cube::solved().turned([Turn::new(Face::R, Amount::Cw)]);
        let cube = SavedCube {
            address: Address([1, 2, 3, 4, 5, 6]),
            name: "GANi3".into(),
            forgotten: false,
            differences: vec![Difference::between(&Cube::solved(), &turned).unwrap()],
        };
        open().save_smart_cubes(std::slice::from_ref(&cube)).unwrap();
        assert_eq!(open().smart_cubes().unwrap(), [cube]);
        open().db().execute("UPDATE meta SET value = '{' WHERE key = ?1", [KEY]).unwrap();
        assert_eq!(open().smart_cubes().unwrap(), []);
    }
}
