use crate::error::Result;
use crate::storage::database::Database;
use serde::{de::DeserializeOwned, Serialize};

pub struct ResponseCache {
    db: Database,
}

impl ResponseCache {
    pub fn new(db: Database) -> Self {
        Self { db }
    }

    pub fn get<T: DeserializeOwned>(&self, key: &str) -> Result<Option<T>> {
        match self.db.get_cache(key)? {
            Some(raw) => match serde_json::from_str::<T>(&raw) {
                Ok(parsed) => Ok(Some(parsed)),
                Err(_) => Ok(None),
            },
            None => Ok(None),
        }
    }

    pub fn set<T: Serialize>(&self, key: &str, value: &T, ttl_seconds: i64) -> Result<()> {
        if let Ok(raw) = serde_json::to_string(value) {
            self.db.set_cache(key, &raw, ttl_seconds)?;
        }
        Ok(())
    }

    pub fn invalidate_all(&self) -> Result<()> {
        self.db.clear_cache()
    }
}
