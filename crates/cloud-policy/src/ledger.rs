use std::fs;
use std::path::Path;
use std::time::Duration;

use rusqlite::{Connection, OptionalExtension};

pub const PAUSE_MICRO_USD: i64 = 8_000_000;
pub const BUDGET_MICRO_USD: i64 = 10_000_000;
pub const WARN_5_MICRO_USD: i64 = 5_000_000;
pub const WARN_7_MICRO_USD: i64 = 7_000_000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct MonthAccount {
    pub settled_micro: i64,
    pub pending_micro: i64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Reservation {
    pub id: String,
    pub month: String,
    pub amount_micro: i64,
    pub price_version: i64,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LedgerError {
    Budget,
    Duplicate,
    Missing,
    Unavailable,
}

pub struct Ledger {
    conn: Connection,
}

impl Ledger {
    pub fn open(path: &Path) -> Result<Self, LedgerError> {
        if path.exists() && !sqlite_header(path)? {
            return Err(LedgerError::Unavailable);
        }
        let conn = Connection::open(path).map_err(|_| LedgerError::Unavailable)?;
        conn.busy_timeout(Duration::from_secs(5))
            .map_err(|_| LedgerError::Unavailable)?;
        conn.execute_batch(
            "
            PRAGMA journal_mode=WAL;
            CREATE TABLE IF NOT EXISTS entries (
                id TEXT PRIMARY KEY,
                month TEXT NOT NULL,
                price_version INTEGER NOT NULL,
                reserved INTEGER NOT NULL,
                settled INTEGER NOT NULL,
                status TEXT NOT NULL
            );
            ",
        )
        .map_err(|_| LedgerError::Unavailable)?;
        Ok(Self { conn })
    }

    pub fn reserve(&self, reservation: &Reservation) -> Result<(), LedgerError> {
        self.conn
            .execute_batch("BEGIN IMMEDIATE")
            .map_err(|_| LedgerError::Unavailable)?;
        let outcome = self.insert_reservation(reservation);
        match outcome {
            Ok(()) => self
                .conn
                .execute_batch("COMMIT")
                .map_err(|_| LedgerError::Unavailable),
            Err(error) => {
                let _ = self.conn.execute_batch("ROLLBACK");
                Err(error)
            }
        }
    }

    /// Keeps a reserved amount after a timeout or a late revocation.
    pub fn retain(&self, id: &str) -> Result<(), LedgerError> {
        let changed = self
            .conn
            .execute(
                "UPDATE entries SET status = 'uncertain'
                 WHERE id = ?1 AND status = 'reserved'",
                [id],
            )
            .map_err(|_| LedgerError::Unavailable)?;
        if changed == 1 {
            Ok(())
        } else {
            Err(LedgerError::Missing)
        }
    }

    pub fn release(&self, id: &str) -> Result<(), LedgerError> {
        let changed = self
            .conn
            .execute(
                "UPDATE entries SET status = 'released', reserved = 0
                 WHERE id = ?1 AND status = 'reserved'",
                [id],
            )
            .map_err(|_| LedgerError::Unavailable)?;
        if changed == 1 {
            Ok(())
        } else {
            Err(LedgerError::Missing)
        }
    }

    /// Settles a reserved row once. A second call leaves the first amount in place.
    pub fn settle(&self, id: &str, amount_micro: i64) -> Result<(), LedgerError> {
        let changed = self
            .conn
            .execute(
                "UPDATE entries SET status = 'settled', settled = ?2, reserved = 0
                 WHERE id = ?1 AND status = 'reserved'",
                rusqlite::params![id, amount_micro],
            )
            .map_err(|_| LedgerError::Unavailable)?;
        if changed == 1 {
            return Ok(());
        }
        let status: Option<String> = self
            .conn
            .query_row("SELECT status FROM entries WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .optional()
            .map_err(|_| LedgerError::Unavailable)?;
        match status.as_deref() {
            Some("settled") => Ok(()),
            Some(_) => Err(LedgerError::Missing),
            None => Err(LedgerError::Missing),
        }
    }

    pub fn account(&self, month: &str) -> Result<MonthAccount, LedgerError> {
        let settled_micro = self.scalar(
            "SELECT COALESCE(SUM(settled), 0) FROM entries
             WHERE month = ?1 AND status = 'settled'",
            month,
        )?;
        let pending_micro = self.scalar(
            "SELECT COALESCE(SUM(reserved), 0) FROM entries
             WHERE month = ?1 AND status IN ('reserved', 'uncertain')",
            month,
        )?;
        Ok(MonthAccount {
            settled_micro,
            pending_micro,
        })
    }

    pub fn committed_micro(&self, month: &str) -> Result<i64, LedgerError> {
        self.conn
            .query_row(
                "SELECT COALESCE(SUM(
                    CASE status
                        WHEN 'settled' THEN settled
                        WHEN 'reserved' THEN reserved
                        WHEN 'uncertain' THEN reserved
                        ELSE 0
                    END
                ), 0) FROM entries WHERE month = ?1",
                [month],
                |row| row.get(0),
            )
            .map_err(|_| LedgerError::Unavailable)
    }

    pub fn month_of(&self, id: &str) -> Result<String, LedgerError> {
        self.conn
            .query_row("SELECT month FROM entries WHERE id = ?1", [id], |row| {
                row.get(0)
            })
            .map_err(|_| LedgerError::Missing)
    }

    pub fn warning_usd(total_micro: i64) -> Option<u8> {
        if total_micro >= WARN_7_MICRO_USD {
            Some(7)
        } else if total_micro >= WARN_5_MICRO_USD {
            Some(5)
        } else {
            None
        }
    }

    fn scalar(&self, sql: &str, month: &str) -> Result<i64, LedgerError> {
        self.conn
            .query_row(sql, [month], |row| row.get(0))
            .map_err(|_| LedgerError::Unavailable)
    }

    fn insert_reservation(&self, reservation: &Reservation) -> Result<(), LedgerError> {
        let total = self.committed_micro(&reservation.month)?;
        if total.saturating_add(reservation.amount_micro) > PAUSE_MICRO_USD {
            return Err(LedgerError::Budget);
        }
        let inserted = self.conn.execute(
            "INSERT INTO entries (id, month, price_version, reserved, settled, status)
             VALUES (?1, ?2, ?3, ?4, 0, 'reserved')",
            rusqlite::params![
                reservation.id,
                reservation.month,
                reservation.price_version,
                reservation.amount_micro
            ],
        );
        match inserted {
            Ok(1) => Ok(()),
            Ok(_) => Err(LedgerError::Unavailable),
            Err(rusqlite::Error::SqliteFailure(error, _))
                if error.code == rusqlite::ErrorCode::ConstraintViolation =>
            {
                Err(LedgerError::Duplicate)
            }
            Err(_) => Err(LedgerError::Unavailable),
        }
    }
}

/// UTC `YYYY-MM` for a Unix timestamp in milliseconds.
pub fn billing_month(unix_ms: u64) -> String {
    let days = (unix_ms / 1_000) / 86_400;
    let (year, month, _) = civil_from_days(days as i64);
    format!("{year:04}-{month:02}")
}

fn sqlite_header(path: &Path) -> Result<bool, LedgerError> {
    let header = fs::read(path).map_err(|_| LedgerError::Unavailable)?;
    Ok(header.len() >= 16 && header.starts_with(b"SQLite format 3"))
}

/// Howard Hinnant's civil-from-days conversion. The day count is Unix days.
fn civil_from_days(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
    let doe = (z - era * 146_097) as u64;
    let yoe = (doe - doe / 1_460 + doe / 36_524 - doe / 146_096) / 365;
    let year_of_era = yoe as i64 + era * 400;
    let day_of_year = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let month_part = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_part + 2) / 5 + 1;
    let month = if month_part < 10 {
        month_part + 3
    } else {
        month_part - 9
    };
    let year = if month <= 2 {
        year_of_era + 1
    } else {
        year_of_era
    };
    (year, month as u32, day as u32)
}
