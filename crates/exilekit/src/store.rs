// SPDX-License-Identifier: AGPL-3.0-only
//! What the programs remember between runs: data/exilekit.db, one SQLite file.
//!
//! Everything is named by a path in the data folder, such as data/tabs/public 1, and is one of two things:
//! - a document (load, save): one value that is read and written as a whole;
//! - a collection (entries, entry, put): many values with a key each. Programs that run at the same time add to it without losing
//!   what the others wrote.
//!
//! A change that depends on what is there belongs in a transaction(): no other program writes until it ends.
//! The database is made on first use. JSON files of older versions are taken over then (old_files.rs).
//! config.json is not in it: people edit that file.
use crate::old_files::{self, Kept};
use rusqlite::{Connection, OptionalExtension, params};
use serde_json::{Map, Value};
use std::{
    cell::RefCell,
    collections::HashMap,
    error, fmt, fs,
    path::{Path, PathBuf},
    rc::Rc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

pub const NAME: &str = "exilekit.db";
const VERSION: i64 = 1;
/// How long to wait for another program that is writing.
const PATIENCE: Duration = Duration::from_secs(30);
/// Folders of the data folder whose documents are in the same database.
const INSIDE: [&str; 3] = ["tabs", "expedition", REMOVED];
const REMOVED: &str = "removed_tabs";
/// A collection has a document without a value, whose "saved" says when it last changed.
const TABLES: &str = "
CREATE TABLE documents (name TEXT PRIMARY KEY, value TEXT, saved REAL NOT NULL);
CREATE TABLE entries (number INTEGER PRIMARY KEY, name TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, saved REAL NOT NULL, UNIQUE (name, key));
";

#[derive(Debug)]
pub enum Error {
    /// The database cannot be read or written.
    Store(String),
    /// What the work inside a transaction ended with.
    Other(String),
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        let (Error::Store(text) | Error::Other(text)) = self;
        f.write_str(text)
    }
}

impl error::Error for Error {}

pub type Result<T> = std::result::Result<T, Error>;

thread_local! {
 /// The transactions of this thread, by the folder of their database.
    static HELD: RefCell<HashMap<PathBuf, Rc<Connection>>> = RefCell::default();
}

struct Place {
    folder: PathBuf,
    name: String,
}

impl Place {
    fn of(path: &Path) -> Self {
        let path = std::path::absolute(path).unwrap_or_else(|_| path.into());
        let last = |path: &Path| path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let (mut folder, mut name) = (path.parent().unwrap_or(&path).to_owned(), last(&path));
        while INSIDE.contains(&last(&folder).as_str()) || folder.parent().is_some_and(|above| last(above) == REMOVED) {
            name = format!("{}/{name}", last(&folder));
            folder.pop();
        }
        Place { folder, name }
    }

    fn file(&self) -> PathBuf {
        // Preserve the original SQLite file and its journal for profiles upgraded in place.
        let current = self.folder.join(NAME);
        if current.exists() {
            return current;
        }
        let legacy = self.folder.join("poe2.db");
        if legacy.is_file() { legacy } else { current }
    }

    fn failed(&self, error: impl fmt::Display) -> Error {
        Error::Store(format!("the database {} cannot be used: {error}", self.file().display()))
    }

    fn held(&self) -> Option<Rc<Connection>> {
        HELD.with_borrow(|held| held.get(&self.folder).cloned())
    }

    fn connect(&self) -> Result<Connection> {
        let failed = |error| self.failed(error);
        let db = Connection::open(self.file()).map_err(failed)?;
        db.busy_timeout(PATIENCE).and_then(|()| db.pragma_update(None, "synchronous", "NORMAL")).map_err(failed)?;
        if version(&db).map_err(failed)? != VERSION {
            self.prepare(&db)?;
        }
        Ok(db)
    }

    fn prepare(&self, db: &Connection) -> Result<()> {
        let failed = |error| self.failed(error);
        let change = Change::begin(db).map_err(failed)?;
        let found = version(db).map_err(failed)?;
        if found > VERSION {
            return Err(Error::Store(format!("{} was written by a newer version of this program", self.file().display())));
        }
        if found == VERSION {
            return change.commit().map_err(failed); // another program made it while this one waited
        }
        let taken = db.execute_batch(TABLES).and_then(|()| self.take_over(db)).map_err(failed)?;
        db.pragma_update(None, "user_version", VERSION).and_then(|()| change.commit()).map_err(failed)?;
        old_files::put_away(&self.folder, &taken);
        for _ in 0..100 {
            // readers do not wait for a writer; this itself does not wait for anyone
            if db.query_row("PRAGMA journal_mode = WAL", [], |_| Ok(())).is_ok() {
                break;
            }
            thread::sleep(Duration::from_millis(50)); // others are reading; without it everything works too, only slower
        }
        Ok(())
    }

    /// Reads the files of older versions into the empty database. Returns those that were read; a broken one stays where it is.
    fn take_over(&self, db: &Connection) -> rusqlite::Result<Vec<PathBuf>> {
        let mut taken = vec![];
        for old in old_files::find(&self.folder) {
            match old_files::read(&old) {
                None => continue,
                Some((Kept::Document(value), saved)) => write(db, &old.name, &value, saved)?,
                Some((Kept::Collection(entries), saved)) => {
                    touch(db, &old.name, saved)?;
                    for (key, value, at) in entries {
                        enter(db, &old.name, &key, &value, at)?;
                    }
                }
            }
            taken.push(old.file);
        }
        Ok(taken)
    }

    /// `usual` when nothing was ever saved there: looking makes no file.
    fn reading<T>(&self, usual: T, look: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T> {
        let db = match self.held() {
            Some(db) => db,
            None if !self.file().exists() && old_files::find(&self.folder).is_empty() => return Ok(usual),
            None => Rc::new(self.connect()?),
        };
        look(&db).map_err(|error| self.failed(error))
    }

    fn writing<T>(&self, work: impl FnOnce(&Connection) -> Result<T>) -> Result<T> {
        if let Some(db) = self.held() {
            return work(&db);
        }
        fs::create_dir_all(&self.folder).map_err(|error| self.failed(error))?;
        let db = Rc::new(self.connect()?);
        let change = Change::begin(&db).map_err(|error| self.failed(error))?;
        let made = {
            let _hold = Hold::new(&self.folder, &db);
            work(&db)?
        };
        change.commit().map_err(|error| self.failed(error))?;
        Ok(made)
    }

    fn change<T>(&self, work: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Result<T> {
        self.writing(|db| work(db).map_err(|error| self.failed(error)))
    }
}

/// A transaction of the database, taken back unless it is committed.
struct Change<'a>(Option<&'a Connection>);

impl<'a> Change<'a> {
    fn begin(db: &'a Connection) -> rusqlite::Result<Self> {
        db.execute_batch("BEGIN IMMEDIATE")?;
        Ok(Change(Some(db)))
    }

    fn commit(mut self) -> rusqlite::Result<()> {
        self.0.expect("not committed yet").execute_batch("COMMIT")?;
        self.0 = None;
        Ok(())
    }
}

impl Drop for Change<'_> {
    fn drop(&mut self) {
        if let Some(db) = self.0 {
            let _ = db.execute_batch("ROLLBACK");
        }
    }
}

/// While it lives, everything this thread does in the database of the folder is in one transaction.
struct Hold<'a>(&'a Path);

impl<'a> Hold<'a> {
    fn new(folder: &'a Path, db: &Rc<Connection>) -> Self {
        HELD.with_borrow_mut(|held| held.insert(folder.into(), db.clone()));
        Hold(folder)
    }
}

impl Drop for Hold<'_> {
    fn drop(&mut self) {
        HELD.with_borrow_mut(|held| held.remove(self.0));
    }
}

/// The time by which the store dates what it keeps, in seconds.
pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).unwrap_or_default().as_secs_f64()
}

fn version(db: &Connection) -> rusqlite::Result<i64> {
    db.query_row("PRAGMA user_version", [], |row| row.get(0))
}

/// Two changes in one tick of the clock are two changes.
fn touch(db: &Connection, name: &str, saved: f64) -> rusqlite::Result<()> {
    db.execute(
        "INSERT INTO documents (name, saved) VALUES (?1, ?2) ON CONFLICT (name) DO UPDATE SET saved = max(excluded.saved, documents.saved + 1e-6)",
        params![name, saved],
    )?;
    Ok(())
}

fn write(db: &Connection, name: &str, value: &Value, saved: f64) -> rusqlite::Result<()> {
    touch(db, name, saved)?;
    db.execute("UPDATE documents SET value = ?1 WHERE name = ?2", params![value.to_string(), name])?;
    Ok(())
}

fn enter(db: &Connection, name: &str, key: &str, value: &Value, saved: f64) -> rusqlite::Result<()> {
    db.prepare_cached(
        "INSERT INTO entries (name, key, value, saved) VALUES (?1, ?2, ?3, ?4) ON CONFLICT (name, key) DO UPDATE SET value = excluded.value, saved = excluded.saved",
    )?
    .execute(params![name, key, value.to_string(), saved])?;
    Ok(())
}

fn value_of(text: &str, place: &Place) -> Result<Value> {
    serde_json::from_str(text).map_err(|error| place.failed(format!("{}: {error}", place.name)))
}

/// What is loaded and saved inside, in the database of this path, happens at once or, after an error, not at all.
/// Never wait or send a request inside: every other program that writes waits too.
pub fn transaction<T>(path: impl AsRef<Path>, work: impl FnOnce() -> Result<T>) -> Result<T> {
    Place::of(path.as_ref()).writing(|_| work())
}

// -- documents
/// The document, or {} when there is none.
pub fn load(path: impl AsRef<Path>) -> Result<Value> {
    let place = Place::of(path.as_ref());
    let found = place.reading(None, |db| db.query_row("SELECT value FROM documents WHERE name = ?1", [&place.name], |row| row.get::<_, Option<String>>(0)).optional())?;
    found.flatten().map_or(Ok(Value::Object(Map::new())), |text| value_of(&text, &place))
}

pub fn save(path: impl AsRef<Path>, value: &Value) -> Result<()> {
    let place = Place::of(path.as_ref());
    place.change(|db| write(db, &place.name, value, now()))
}

pub fn exists(path: impl AsRef<Path>) -> Result<bool> {
    let place = Place::of(path.as_ref());
    place.reading(false, |db| has(db, &place.name))
}

fn has(db: &Connection, name: &str) -> rusqlite::Result<bool> {
    db.query_row("SELECT EXISTS (SELECT 1 FROM documents WHERE name = ?1 AND value IS NOT NULL)", [name], |row| row.get(0))
}

/// When a document or collection last changed, 0 when there is none.
pub fn stamp(path: impl AsRef<Path>) -> Result<f64> {
    let place = Place::of(path.as_ref());
    let found = place.reading(None, |db| db.query_row("SELECT saved FROM documents WHERE name = ?1", [&place.name], |row| row.get(0)).optional())?;
    Ok(found.unwrap_or(0.0))
}

/// The paths of the documents that begin with this path, in the order of their names.
pub fn documents(start: impl AsRef<Path>) -> Result<Vec<PathBuf>> {
    let place = Place::of(start.as_ref());
    let names: Vec<String> = place.reading(vec![], |db| {
        db.prepare("SELECT name FROM documents WHERE substr(name, 1, length(?1)) = ?1 AND value IS NOT NULL ORDER BY name")?
            .query_map([&place.name], |row| row.get(0))?
            .collect()
    })?;
    Ok(names.iter().map(|name| name.split('/').fold(place.folder.clone(), |path, part| path.join(part))).collect())
}

/// Gives a document another name. One that has the new name already is an error.
pub fn rename(old: impl AsRef<Path>, new: impl AsRef<Path>) -> Result<()> {
    let (from, to) = (Place::of(old.as_ref()), Place::of(new.as_ref()));
    if from.folder != to.folder {
        return Err(Error::Other("a document stays in its database".into()));
    }
    from.writing(|db| {
        if has(db, &to.name).map_err(|error| from.failed(error))? {
            return Err(Error::Store(format!("there is a document {} already", new.as_ref().display())));
        }
        db.execute("UPDATE documents SET name = ?1 WHERE name = ?2", [&to.name, &from.name]).map_err(|error| from.failed(error))?;
        Ok(())
    })
}

pub fn remove(path: impl AsRef<Path>) -> Result<()> {
    let place = Place::of(path.as_ref());
    place.change(|db| {
        db.execute("DELETE FROM documents WHERE name = ?1", [&place.name])?;
        db.execute("DELETE FROM entries WHERE name = ?1", [&place.name])?;
        Ok(())
    })
}

// -- collections
/// The entries in the order they were first put in. start: only the keys that begin with it.
pub fn entries(path: impl AsRef<Path>, start: &str) -> Result<Map<String, Value>> {
    let place = Place::of(path.as_ref());
    let found: Vec<(String, String)> = place.reading(vec![], |db| {
        db.prepare("SELECT key, value FROM entries WHERE name = ?1 AND substr(key, 1, length(?2)) = ?2 ORDER BY number")?
            .query_map([&place.name, start], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect()
    })?;
    found.into_iter().map(|(key, text)| Ok((key, value_of(&text, &place)?))).collect()
}

pub fn entry(path: impl AsRef<Path>, key: &str) -> Result<Option<Value>> {
    let place = Place::of(path.as_ref());
    let found: Option<String> =
        place.reading(None, |db| db.query_row("SELECT value FROM entries WHERE name = ?1 AND key = ?2", [&place.name, key], |row| row.get(0)).optional())?;
    found.map(|text| value_of(&text, &place)).transpose()
}

/// What else happens when entries are put in.
#[derive(Debug, Default)]
pub struct Put {
    /// Keys to take out.
    pub gone: Vec<String>,
    /// Entries that were not written for longer go too.
    pub days: Option<f64>,
    /// Only this many of the newest stay.
    pub keep: Option<usize>,
    /// Nothing else stays.
    pub replace: bool,
}

/// Adds the values or writes over what has the same key; the other entries stay.
pub fn put(path: impl AsRef<Path>, values: &Map<String, Value>, also: Put) -> Result<()> {
    let (place, now) = (Place::of(path.as_ref()), now());
    let name = &place.name;
    place.change(|db| {
        if also.replace {
            db.execute("DELETE FROM entries WHERE name = ?1", [name])?;
        }
        for key in &also.gone {
            db.execute("DELETE FROM entries WHERE name = ?1 AND key = ?2", [name, key])?;
        }
        for (key, value) in values {
            enter(db, name, key, value, now)?;
        }
        if let Some(days) = also.days {
            db.execute("DELETE FROM entries WHERE name = ?1 AND saved < ?2", params![name, now - days * 86400.0])?;
        }
        if let Some(keep) = also.keep {
            db.execute(
                "DELETE FROM entries WHERE name = ?1 AND number NOT IN (SELECT number FROM entries WHERE name = ?1 ORDER BY saved DESC, number DESC LIMIT ?2)",
                params![name, keep as i64],
            )?;
        }
        touch(db, name, now)
    })
}
