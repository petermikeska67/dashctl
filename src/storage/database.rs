use crate::api::models::{DeliveryAddress, OrderSummary};
use crate::config::{restrict_dir_permissions, restrict_file_permissions, AppConfig};
use crate::error::{DashError, Result};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

#[derive(Debug, Clone)]
pub struct IdempotencyRecord {
    pub key: String,
    pub cart_id: String,
    pub request_hash: String,
    pub status: String,
    pub order_uuid: Option<String>,
    pub response_json: Option<String>,
    pub created_at: i64,
}

#[derive(Clone)]
pub struct Database {
    conn: Arc<Mutex<Connection>>,
}

impl Database {
    pub fn open_default() -> Result<Self> {
        let data_dir = AppConfig::default_data_dir()?;
        Self::open_at(&data_dir.join("dashctl.db"))
    }

    pub fn open_at(path: &Path) -> Result<Self> {
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent).map_err(|e| {
                DashError::Storage(format!(
                    "Failed creating data dir {}: {e}",
                    parent.display()
                ))
            })?;
            restrict_dir_permissions(parent)?;
        }
        let conn = Connection::open(path).map_err(|e| {
            DashError::Storage(format!("Failed opening SQLite db {}: {e}", path.display()))
        })?;
        restrict_file_permissions(path)?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()
            .map_err(|e| DashError::Storage(format!("Failed opening in-memory SQLite: {e}")))?;
        let db = Self {
            conn: Arc::new(Mutex::new(conn)),
        };
        db.init_schema()?;
        Ok(db)
    }

    pub fn default_db_path() -> Result<PathBuf> {
        Ok(AppConfig::default_data_dir()?.join("dashctl.db"))
    }

    fn init_schema(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute_batch(
            "
            PRAGMA journal_mode = WAL;
            PRAGMA foreign_keys = ON;

            CREATE TABLE IF NOT EXISTS kv_cache (
                cache_key TEXT PRIMARY KEY,
                value_json TEXT NOT NULL,
                expires_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS saved_addresses (
                id TEXT PRIMARY KEY,
                address_link_id TEXT,
                label TEXT,
                printable TEXT NOT NULL,
                street TEXT NOT NULL,
                city TEXT NOT NULL,
                state TEXT NOT NULL,
                zip_code TEXT NOT NULL,
                lat REAL NOT NULL,
                lng REAL NOT NULL,
                is_default INTEGER NOT NULL DEFAULT 0,
                updated_at INTEGER NOT NULL
            );

            CREATE TABLE IF NOT EXISTS order_history (
                order_uuid TEXT PRIMARY KEY,
                store_id TEXT NOT NULL,
                store_name TEXT NOT NULL,
                status TEXT NOT NULL,
                total_cents INTEGER NOT NULL,
                currency TEXT NOT NULL,
                created_at TEXT NOT NULL,
                raw_json TEXT NOT NULL
            );

            CREATE TABLE IF NOT EXISTS idempotency_records (
                idempotency_key TEXT PRIMARY KEY,
                cart_id TEXT NOT NULL,
                request_hash TEXT NOT NULL,
                status TEXT NOT NULL,
                order_uuid TEXT,
                response_json TEXT,
                created_at INTEGER NOT NULL
            );
            ",
        )
        .map_err(|e| DashError::Storage(format!("SQLite schema migration failed: {e}")))?;
        Ok(())
    }

    pub fn get_cache(&self, key: &str) -> Result<Option<String>> {
        let now = Utc::now().timestamp();
        let conn = self.conn.lock().unwrap();
        let row: Option<(String, i64)> = conn
            .query_row(
                "SELECT value_json, expires_at FROM kv_cache WHERE cache_key = ?1",
                params![key],
                |r| Ok((r.get(0)?, r.get(1)?)),
            )
            .optional()
            .map_err(|e| DashError::Storage(format!("Cache lookup failed: {e}")))?;

        match row {
            Some((val, exp)) if exp > now => Ok(Some(val)),
            Some(_) => {
                let _ = conn.execute("DELETE FROM kv_cache WHERE cache_key = ?1", params![key]);
                Ok(None)
            }
            None => Ok(None),
        }
    }

    pub fn set_cache(&self, key: &str, value_json: &str, ttl_seconds: i64) -> Result<()> {
        let expires_at = Utc::now().timestamp() + ttl_seconds.max(1);
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO kv_cache (cache_key, value_json, expires_at)
             VALUES (?1, ?2, ?3)
             ON CONFLICT(cache_key) DO UPDATE SET value_json = excluded.value_json, expires_at = excluded.expires_at",
            params![key, value_json, expires_at],
        )
        .map_err(|e| DashError::Storage(format!("Cache write failed: {e}")))?;
        Ok(())
    }

    pub fn clear_cache(&self) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute("DELETE FROM kv_cache", [])
            .map_err(|e| DashError::Storage(format!("Cache clear failed: {e}")))?;
        Ok(())
    }

    pub fn upsert_addresses(&self, addresses: &[DeliveryAddress]) -> Result<()> {
        let now = Utc::now().timestamp();
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .transaction()
            .map_err(|e| DashError::Storage(format!("SQLite tx error: {e}")))?;
        for addr in addresses {
            tx.execute(
                "INSERT INTO saved_addresses (id, address_link_id, label, printable, street, city, state, zip_code, lat, lng, is_default, updated_at)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12)
                 ON CONFLICT(id) DO UPDATE SET
                    address_link_id = excluded.address_link_id,
                    label = excluded.label,
                    printable = excluded.printable,
                    street = excluded.street,
                    city = excluded.city,
                    state = excluded.state,
                    zip_code = excluded.zip_code,
                    lat = excluded.lat,
                    lng = excluded.lng,
                    is_default = excluded.is_default,
                    updated_at = excluded.updated_at",
                params![
                    addr.id,
                    addr.address_link_id,
                    addr.label,
                    addr.printable,
                    addr.street,
                    addr.city,
                    addr.state,
                    addr.zip_code,
                    addr.lat,
                    addr.lng,
                    if addr.is_default { 1 } else { 0 },
                    now,
                ],
            )
            .map_err(|e| DashError::Storage(format!("Address upsert failed: {e}")))?;
        }
        tx.commit()
            .map_err(|e| DashError::Storage(format!("SQLite commit error: {e}")))?;
        Ok(())
    }

    pub fn list_cached_addresses(&self) -> Result<Vec<DeliveryAddress>> {
        let conn = self.conn.lock().unwrap();
        let mut stmt = conn
            .prepare(
                "SELECT id, address_link_id, label, printable, street, city, state, zip_code, lat, lng, is_default
                 FROM saved_addresses ORDER BY is_default DESC, updated_at DESC",
            )
            .map_err(|e| DashError::Storage(format!("Address query failed: {e}")))?;

        let rows = stmt
            .query_map([], |r| {
                Ok(DeliveryAddress {
                    id: r.get(0)?,
                    address_link_id: r.get(1)?,
                    label: r.get(2)?,
                    printable: r.get(3)?,
                    street: r.get(4)?,
                    city: r.get(5)?,
                    state: r.get(6)?,
                    zip_code: r.get(7)?,
                    lat: r.get(8)?,
                    lng: r.get(9)?,
                    is_default: r.get::<_, i64>(10)? != 0,
                })
            })
            .map_err(|e| DashError::Storage(format!("Address map failed: {e}")))?;

        let mut out = Vec::new();
        for row in rows {
            out.push(row.map_err(|e| DashError::Storage(format!("Address row error: {e}")))?);
        }
        Ok(out)
    }

    pub fn upsert_orders(&self, orders: &[OrderSummary]) -> Result<()> {
        let mut conn = self.conn.lock().unwrap();
        let tx = conn
            .transaction()
            .map_err(|e| DashError::Storage(format!("SQLite tx error: {e}")))?;
        for order in orders {
            let raw_json = serde_json::to_string(order).unwrap_or_default();
            tx.execute(
                "INSERT INTO order_history (order_uuid, store_id, store_name, status, total_cents, currency, created_at, raw_json)
                 VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8)
                 ON CONFLICT(order_uuid) DO UPDATE SET
                    status = excluded.status,
                    total_cents = excluded.total_cents,
                    raw_json = excluded.raw_json",
                params![
                    order.order_uuid,
                    order.store_id,
                    order.store_name,
                    order.status,
                    order.total_cents,
                    order.currency,
                    order.created_at,
                    raw_json,
                ],
            )
            .map_err(|e| DashError::Storage(format!("Order upsert failed: {e}")))?;
        }
        tx.commit()
            .map_err(|e| DashError::Storage(format!("SQLite commit error: {e}")))?;
        Ok(())
    }

    pub fn get_idempotency(&self, key: &str) -> Result<Option<IdempotencyRecord>> {
        let conn = self.conn.lock().unwrap();
        conn.query_row(
            "SELECT idempotency_key, cart_id, request_hash, status, order_uuid, response_json, created_at
             FROM idempotency_records WHERE idempotency_key = ?1",
            params![key],
            |r| {
                Ok(IdempotencyRecord {
                    key: r.get(0)?,
                    cart_id: r.get(1)?,
                    request_hash: r.get(2)?,
                    status: r.get(3)?,
                    order_uuid: r.get(4)?,
                    response_json: r.get(5)?,
                    created_at: r.get(6)?,
                })
            },
        )
        .optional()
        .map_err(|e| DashError::Storage(format!("Idempotency lookup failed: {e}")))
    }

    pub fn reserve_idempotency(&self, key: &str, cart_id: &str, request_hash: &str) -> Result<()> {
        let now = Utc::now().timestamp();
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "INSERT INTO idempotency_records (idempotency_key, cart_id, request_hash, status, created_at)
             VALUES (?1, ?2, ?3, 'in_flight', ?4)",
            params![key, cart_id, request_hash, now],
        )
        .map_err(|e| DashError::Storage(format!("Idempotency reserve failed: {e}")))?;
        Ok(())
    }

    pub fn complete_idempotency(
        &self,
        key: &str,
        status: &str,
        order_uuid: Option<&str>,
        response_json: Option<&str>,
    ) -> Result<()> {
        let conn = self.conn.lock().unwrap();
        conn.execute(
            "UPDATE idempotency_records SET status = ?2, order_uuid = ?3, response_json = ?4 WHERE idempotency_key = ?1",
            params![key, status, order_uuid, response_json],
        )
        .map_err(|e| DashError::Storage(format!("Idempotency update failed: {e}")))?;
        Ok(())
    }
}
