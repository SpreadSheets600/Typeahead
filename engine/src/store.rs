use std::{
    env, fs,
    path::{Path, PathBuf},
};

use rusqlite::{Connection, params};

use crate::model::Model;

/// Persists the whole model in SQLite.
// shortcut: save() rewrites every row, fine for a personal model; switch to incremental upserts once saves feel slow.
pub struct Store {
    conn: Connection,
}

impl Store {
    /// `$AC_DB`, else `ac/ac.db` under the platform's per-user data folder.
    pub fn default_path() -> Result<PathBuf, String> {
        if let Some(p) = env::var_os("AC_DB") {
            return Ok(p.into());
        }
        let data = env::var_os("LOCALAPPDATA")
            .map(PathBuf::from)
            .or_else(|| env::var_os("XDG_DATA_HOME").map(PathBuf::from))
            .or_else(|| env::var_os("HOME").map(|h| PathBuf::from(h).join(".local/share")))
            .ok_or("no data folder found; set AC_DB")?;
        let dir = data.join("ac");
        fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
        Ok(dir.join("ac.db"))
    }

    pub fn open(path: &Path) -> rusqlite::Result<Self> {
        let conn = Connection::open(path)?;
        conn.execute_batch(
            "CREATE TABLE IF NOT EXISTS ngrams (ctx TEXT NOT NULL, next TEXT NOT NULL, count REAL NOT NULL, PRIMARY KEY (ctx, next));
             CREATE TABLE IF NOT EXISTS base_ngrams (ctx TEXT NOT NULL, next TEXT NOT NULL, count REAL NOT NULL, PRIMARY KEY (ctx, next));
             CREATE TABLE IF NOT EXISTS meta (inc REAL NOT NULL);
             CREATE TABLE IF NOT EXISTS feedback (word TEXT PRIMARY KEY, hits REAL NOT NULL, misses REAL NOT NULL);",
        )?;
        Ok(Self { conn })
    }

    pub fn load(&self) -> rusqlite::Result<Model> {
        let inc = self
            .conn
            .query_row("SELECT inc FROM meta", [], |r| r.get(0))
            .unwrap_or(1.0);
        let mut model = Model::with_inc(inc);
        // Rows go straight into the model: collecting them first doubles peak memory.
        self.for_each_row("ngrams", |ctx, next, n| model.add(ctx, next, n))?;
        self.for_each_row("base_ngrams", |ctx, next, n| model.add_base(ctx, next, n))?;
        let mut stmt = self
            .conn
            .prepare("SELECT word, hits, misses FROM feedback")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            model.add_feedback(r.get_ref(0)?.as_str()?, r.get(1)?, r.get(2)?);
        }
        Ok(model)
    }

    /// How many different words (and punctuation marks) you have taught it.
    pub fn personal_word_count(&self) -> rusqlite::Result<usize> {
        self.conn
            .query_row("SELECT COUNT(*) FROM ngrams WHERE ctx = ''", [], |r| {
                r.get(0)
            })
    }

    fn for_each_row(
        &self,
        table: &str,
        mut f: impl FnMut(&str, &str, f64),
    ) -> rusqlite::Result<()> {
        let mut stmt = self
            .conn
            .prepare(&format!("SELECT ctx, next, count FROM {table}"))?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            f(r.get_ref(0)?.as_str()?, r.get_ref(1)?.as_str()?, r.get(2)?);
        }
        Ok(())
    }

    /// Replaces the stored generic base; kept apart from save() because it is big and rarely changes.
    pub fn save_base(&mut self, model: &Model) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute("DELETE FROM base_ngrams", [])?;
        {
            let mut ins =
                tx.prepare("INSERT INTO base_ngrams (ctx, next, count) VALUES (?1, ?2, ?3)")?;
            for (ctx, next, count) in model.base_entries() {
                ins.execute(params![ctx, next, count])?;
            }
        }
        tx.commit()
    }

    pub fn save(&mut self, model: &Model) -> rusqlite::Result<()> {
        let tx = self.conn.transaction()?;
        tx.execute_batch("DELETE FROM ngrams; DELETE FROM meta; DELETE FROM feedback;")?;
        {
            let mut ins =
                tx.prepare("INSERT INTO feedback (word, hits, misses) VALUES (?1, ?2, ?3)")?;
            for (word, hits, misses) in model.feedback_entries() {
                ins.execute(params![word, hits, misses])?;
            }
        }
        {
            let mut ins =
                tx.prepare("INSERT INTO ngrams (ctx, next, count) VALUES (?1, ?2, ?3)")?;
            for (ctx, next, count) in model.entries() {
                ins.execute(params![ctx, next, count])?;
            }
        }
        tx.execute("INSERT INTO meta (inc) VALUES (?1)", params![model.inc()])?;
        tx.commit()
    }
}
