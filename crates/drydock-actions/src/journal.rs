//! SQLite rollback journal and append-only JSONL audit log with secret redaction.

use chrono::Utc;
use drydock_core::{
    AuditEvent, DrydockError, DrydockResult, RiskTier, RollbackEntry, RollbackOperation,
    SessionState,
};
use rusqlite::{params, Connection};
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use uuid::Uuid;

/// Masks common API key prefixes before strings are written to logs or SQLite notes.
pub fn redact_secrets(input: &str) -> String {
    let mut out = input.to_string();
    for prefix in ["sk-ant-", "sk-or-", "sk-", "AIza", "ghp_", "gho_"] {
        while let Some(pos) = out.find(prefix) {
            let end = out[pos..]
                .find(|c: char| c.is_whitespace() || matches!(c, '"' | '\'' | ',' | ';' | ')'))
                .map(|rel| pos + rel)
                .unwrap_or(out.len());
            let token_len = end - pos;
            if token_len <= prefix.len() {
                break;
            }
            out.replace_range(pos..end, "[REDACTED]");
        }
    }
    out
}

/// Persistent rollback journal backed by SQLite plus an append-only JSONL audit file.
pub struct RollbackJournal {
    conn: Connection,
    db_path: PathBuf,
    audit_path: PathBuf,
}

impl RollbackJournal {
    /// Opens (or initializes) a rollback journal at `db_path` and audit log at `audit_path`.
    pub fn open(
        db_path: impl Into<PathBuf>,
        audit_path: impl Into<PathBuf>,
    ) -> DrydockResult<Self> {
        let db_path = db_path.into();
        let audit_path = audit_path.into();
        if let Some(parent) = db_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| DrydockError::Io {
                    path: parent.to_string_lossy().into_owned(),
                    message: e.to_string(),
                })?;
            }
        }
        if let Some(parent) = audit_path.parent() {
            if !parent.as_os_str().is_empty() {
                fs::create_dir_all(parent).map_err(|e| DrydockError::Io {
                    path: parent.to_string_lossy().into_owned(),
                    message: e.to_string(),
                })?;
            }
        }
        let conn = Connection::open(&db_path)
            .map_err(|e| DrydockError::Backend(format!("failed to open journal db: {e}")))?;
        let journal = Self {
            conn,
            db_path,
            audit_path,
        };
        journal.init_schema()?;
        Ok(journal)
    }

    /// Creates an in-memory SQLite journal paired with `audit_path` (useful for tests).
    pub fn open_in_memory(audit_path: impl Into<PathBuf>) -> DrydockResult<Self> {
        let audit_path = audit_path.into();
        let conn = Connection::open_in_memory()
            .map_err(|e| DrydockError::Backend(format!("failed to open in-memory db: {e}")))?;
        let journal = Self {
            conn,
            db_path: PathBuf::from(":memory:"),
            audit_path,
        };
        journal.init_schema()?;
        Ok(journal)
    }

    /// Path to the journal SQLite database file.
    pub fn db_path(&self) -> &Path {
        &self.db_path
    }

    /// Path to the append-only JSONL audit log.
    pub fn audit_path(&self) -> &Path {
        &self.audit_path
    }

    fn init_schema(&self) -> DrydockResult<()> {
        self.conn
            .execute_batch(
                "CREATE TABLE IF NOT EXISTS sessions (
                    session_id TEXT PRIMARY KEY,
                    plan_id TEXT NOT NULL,
                    plan_fingerprint TEXT NOT NULL,
                    goal TEXT NOT NULL,
                    risk_tier TEXT NOT NULL,
                    state TEXT NOT NULL,
                    created_at TEXT NOT NULL,
                    updated_at TEXT NOT NULL,
                    watchdog_pid INTEGER,
                    operations_json TEXT NOT NULL,
                    notes TEXT
                );",
            )
            .map_err(|e| DrydockError::Backend(format!("failed to initialize schema: {e}")))?;
        Ok(())
    }

    /// Persists a new session record and emits an initial audit event.
    pub fn record_session(&self, entry: &RollbackEntry) -> DrydockResult<()> {
        let risk_json = serde_json::to_string(&entry.risk_tier)?;
        let state_json = serde_json::to_string(&entry.state)?;
        let ops_json = serde_json::to_string(&entry.operations)?;
        let safe_goal = redact_secrets(&entry.goal);
        let safe_notes = entry.notes.as_deref().map(redact_secrets);

        self.conn
            .execute(
                "INSERT INTO sessions (
                    session_id, plan_id, plan_fingerprint, goal, risk_tier, state,
                    created_at, updated_at, watchdog_pid, operations_json, notes
                ) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11)",
                params![
                    entry.session_id.to_string(),
                    entry.plan_id.to_string(),
                    entry.plan_fingerprint,
                    safe_goal,
                    risk_json,
                    state_json,
                    entry.created_at.to_rfc3339(),
                    entry.updated_at.to_rfc3339(),
                    entry.watchdog_pid.map(i64::from),
                    ops_json,
                    safe_notes,
                ],
            )
            .map_err(|e| DrydockError::Backend(format!("failed to insert session: {e}")))?;

        self.append_audit(entry.session_id, "session_created", entry.state, &safe_goal)
    }

    /// Fetches a single session entry by ID.
    pub fn get_session(&self, session_id: Uuid) -> DrydockResult<RollbackEntry> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT session_id, plan_id, plan_fingerprint, goal, risk_tier, state,
                        created_at, updated_at, watchdog_pid, operations_json, notes
                 FROM sessions WHERE session_id = ?1",
            )
            .map_err(|e| DrydockError::Backend(format!("prepare failed: {e}")))?;

        stmt.query_row(params![session_id.to_string()], row_to_entry)
            .map_err(|e| match e {
                rusqlite::Error::QueryReturnedNoRows => {
                    DrydockError::NotFound(format!("session not found: {session_id}"))
                }
                other => DrydockError::Backend(format!("query failed: {other}")),
            })
    }

    /// Appends an inverse `RollbackOperation` to a session before executing the mutation.
    pub fn append_operation(&self, session_id: Uuid, op: RollbackOperation) -> DrydockResult<()> {
        let mut entry = self.get_session(session_id)?;
        entry.operations.push(op);
        let ops_json = serde_json::to_string(&entry.operations)?;
        let now = Utc::now().to_rfc3339();
        self.conn
            .execute(
                "UPDATE sessions SET operations_json = ?1, updated_at = ?2 WHERE session_id = ?3",
                params![ops_json, now, session_id.to_string()],
            )
            .map_err(|e| DrydockError::Backend(format!("failed to append operation: {e}")))?;
        self.append_audit(
            session_id,
            "operation_logged",
            entry.state,
            "rollback op recorded",
        )
    }

    /// Validates and persists a `SessionState` transition plus optional note.
    pub fn transition_state(
        &self,
        session_id: Uuid,
        next: SessionState,
        note: Option<&str>,
    ) -> DrydockResult<RollbackEntry> {
        let mut entry = self.get_session(session_id)?;
        let validated = entry.state.transition(next)?;
        let state_json = serde_json::to_string(&validated)?;
        let safe_note = note.map(redact_secrets);
        let now = Utc::now();

        self.conn
            .execute(
                "UPDATE sessions SET state = ?1, updated_at = ?2, notes = COALESCE(?3, notes)
                 WHERE session_id = ?4",
                params![
                    state_json,
                    now.to_rfc3339(),
                    safe_note,
                    session_id.to_string()
                ],
            )
            .map_err(|e| DrydockError::Backend(format!("failed to update session state: {e}")))?;

        entry.state = validated;
        entry.updated_at = now;
        if let Some(n) = safe_note {
            entry.notes = Some(n);
        }
        self.append_audit(
            session_id,
            "state_transition",
            validated,
            note.unwrap_or(""),
        )?;
        Ok(entry)
    }

    /// Lists all sessions ordered newest first.
    pub fn list_sessions(&self) -> DrydockResult<Vec<RollbackEntry>> {
        let mut stmt = self
            .conn
            .prepare(
                "SELECT session_id, plan_id, plan_fingerprint, goal, risk_tier, state,
                        created_at, updated_at, watchdog_pid, operations_json, notes
                 FROM sessions ORDER BY created_at DESC",
            )
            .map_err(|e| DrydockError::Backend(format!("prepare failed: {e}")))?;
        let rows = stmt
            .query_map([], row_to_entry)
            .map_err(|e| DrydockError::Backend(format!("query_map failed: {e}")))?;
        let mut entries = Vec::new();
        for row in rows {
            entries
                .push(row.map_err(|e| DrydockError::Backend(format!("row decode failed: {e}")))?);
        }
        Ok(entries)
    }

    /// Returns sessions left in `Applying` or `Active` state for crash recovery on startup.
    pub fn find_unfinished_sessions(&self) -> DrydockResult<Vec<RollbackEntry>> {
        Ok(self
            .list_sessions()?
            .into_iter()
            .filter(|e| e.state.needs_crash_recovery())
            .collect())
    }

    /// Appends a single redacted JSONL audit event.
    pub fn append_audit(
        &self,
        session_id: Uuid,
        event_type: &str,
        state: SessionState,
        detail: &str,
    ) -> DrydockResult<()> {
        let event = AuditEvent {
            timestamp: Utc::now(),
            session_id,
            event_type: event_type.to_string(),
            state,
            detail: redact_secrets(detail),
        };
        let mut line = serde_json::to_string(&event)?;
        line.push('\n');
        let mut file = OpenOptions::new()
            .create(true)
            .append(true)
            .open(&self.audit_path)
            .map_err(|e| DrydockError::Io {
                path: self.audit_path.to_string_lossy().into_owned(),
                message: e.to_string(),
            })?;
        file.write_all(line.as_bytes())
            .map_err(|e| DrydockError::Io {
                path: self.audit_path.to_string_lossy().into_owned(),
                message: e.to_string(),
            })?;
        Ok(())
    }
}

fn row_to_entry(row: &rusqlite::Row<'_>) -> rusqlite::Result<RollbackEntry> {
    let session_id: String = row.get(0)?;
    let plan_id: String = row.get(1)?;
    let plan_fingerprint: String = row.get(2)?;
    let goal: String = row.get(3)?;
    let risk_json: String = row.get(4)?;
    let state_json: String = row.get(5)?;
    let created_str: String = row.get(6)?;
    let updated_str: String = row.get(7)?;
    let watchdog_pid: Option<i64> = row.get(8)?;
    let ops_json: String = row.get(9)?;
    let notes: Option<String> = row.get(10)?;

    let to_sql_err = |msg: String| {
        rusqlite::Error::FromSqlConversionFailure(
            0,
            rusqlite::types::Type::Text,
            Box::new(std::io::Error::other(msg)),
        )
    };

    let risk_tier: RiskTier =
        serde_json::from_str(&risk_json).map_err(|e| to_sql_err(e.to_string()))?;
    let state: SessionState =
        serde_json::from_str(&state_json).map_err(|e| to_sql_err(e.to_string()))?;
    let operations: Vec<RollbackOperation> =
        serde_json::from_str(&ops_json).map_err(|e| to_sql_err(e.to_string()))?;
    let created_at = chrono::DateTime::parse_from_rfc3339(&created_str)
        .map_err(|e| to_sql_err(e.to_string()))?
        .with_timezone(&Utc);
    let updated_at = chrono::DateTime::parse_from_rfc3339(&updated_str)
        .map_err(|e| to_sql_err(e.to_string()))?
        .with_timezone(&Utc);

    Ok(RollbackEntry {
        session_id: Uuid::parse_str(&session_id).map_err(|e| to_sql_err(e.to_string()))?,
        plan_id: Uuid::parse_str(&plan_id).map_err(|e| to_sql_err(e.to_string()))?,
        plan_fingerprint,
        goal,
        risk_tier,
        state,
        created_at,
        updated_at,
        watchdog_pid: watchdog_pid.and_then(|p| u32::try_from(p).ok()),
        operations,
        notes,
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::tempdir;

    fn sample_entry(state: SessionState) -> RollbackEntry {
        let now = Utc::now();
        RollbackEntry {
            session_id: Uuid::new_v4(),
            plan_id: Uuid::new_v4(),
            plan_fingerprint: "fp-1".to_string(),
            goal: "Gaming mode".to_string(),
            risk_tier: RiskTier::Tier1SafeReversible,
            state,
            created_at: now,
            updated_at: now,
            watchdog_pid: None,
            operations: vec![],
            notes: None,
        }
    }

    #[test]
    fn persists_transitions_and_detects_unfinished_sessions() {
        let dir = tempdir().unwrap();
        let db = dir.path().join("drydock-journal.db");
        let audit = dir.path().join("drydock-audit.jsonl");
        let journal = RollbackJournal::open(&db, &audit).unwrap();

        let entry = sample_entry(SessionState::Planned);
        journal.record_session(&entry).unwrap();
        journal
            .append_operation(
                entry.session_id,
                RollbackOperation::RestorePowerPlan {
                    previous_guid: "381b4222-f694-41f0-9685-ff5bb260df2e".to_string(),
                },
            )
            .unwrap();
        journal
            .transition_state(entry.session_id, SessionState::Approved, Some("user ok"))
            .unwrap();
        journal
            .transition_state(entry.session_id, SessionState::Applying, None)
            .unwrap();

        let unfinished = journal.find_unfinished_sessions().unwrap();
        assert_eq!(unfinished.len(), 1);
        assert_eq!(unfinished[0].operations.len(), 1);

        journal
            .transition_state(entry.session_id, SessionState::Active, None)
            .unwrap();
        assert_eq!(journal.find_unfinished_sessions().unwrap().len(), 1);

        journal
            .transition_state(
                entry.session_id,
                SessionState::Reverted,
                Some("game exited"),
            )
            .unwrap();
        assert!(journal.find_unfinished_sessions().unwrap().is_empty());

        let lines = fs::read_to_string(&audit).unwrap();
        assert!(lines.lines().count() >= 5);
    }

    #[test]
    fn redacts_api_keys_in_journal_and_audit_log() {
        let dir = tempdir().unwrap();
        let audit = dir.path().join("audit.jsonl");
        let journal = RollbackJournal::open_in_memory(&audit).unwrap();
        let mut entry = sample_entry(SessionState::Planned);
        entry.goal = "Test key sk-secret1234567890 and AIzaSyDummyKey".to_string();
        journal.record_session(&entry).unwrap();

        let stored = journal.get_session(entry.session_id).unwrap();
        assert!(!stored.goal.contains("sk-secret"));
        assert!(!stored.goal.contains("AIzaSyDummyKey"));
        assert!(stored.goal.contains("[REDACTED]"));

        let audit_text = fs::read_to_string(&audit).unwrap();
        assert!(!audit_text.contains("sk-secret"));
        assert!(!audit_text.contains("AIzaSyDummyKey"));
    }

    #[test]
    fn rejects_invalid_state_transition() {
        let dir = tempdir().unwrap();
        let journal = RollbackJournal::open_in_memory(dir.path().join("audit.jsonl")).unwrap();
        let entry = sample_entry(SessionState::Planned);
        journal.record_session(&entry).unwrap();
        assert!(journal
            .transition_state(entry.session_id, SessionState::Verified, None)
            .is_err());
    }
}
