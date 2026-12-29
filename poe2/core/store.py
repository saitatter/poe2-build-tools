"""What the programs remember between runs: data/poe2.db, one SQLite file.

Everything is named by a path in the data folder, such as data/tabs/public 1, and is one of two things:
  - a document (load, save): one value that is read and written as a whole;
  - a collection (entries, entry, put): many values with a key each. Programs that run at the same time add to it without losing
    what the others wrote.
A change that depends on what is there belongs in a transaction(): no other program writes until it ends.
The database is made on first use. JSON files of older versions are taken over then (old_files.py).
config.json is not in it: people edit that file.
"""
import contextlib, json, os, sqlite3, threading, time

from poe2.core import old_files

NAME = "poe2.db"
VERSION = 1
PATIENCE = 30  # seconds to wait for another program that is writing
INSIDE = ("tabs", "expedition", "removed_tabs")  # folders of the data folder whose documents are in the same database
TABLES = """
CREATE TABLE documents (name TEXT PRIMARY KEY, value TEXT, saved REAL NOT NULL);
CREATE TABLE entries (number INTEGER PRIMARY KEY, name TEXT NOT NULL, key TEXT NOT NULL, value TEXT NOT NULL, saved REAL NOT NULL, UNIQUE (name, key));
"""  # a collection has a document without a value, whose "saved" says when it last changed
_held = threading.local()  # .open: {folder: connection} of the transactions of this thread


class StoreError(OSError):
    """The database cannot be read or written."""


def place(path):
    """(folder of the database, name in it)"""
    folder, name = os.path.split(os.path.abspath(path))
    while os.path.basename(folder) in INSIDE or os.path.basename(os.path.dirname(folder)) == "removed_tabs":
        folder, last = os.path.split(folder)
        name = last + "/" + name
    return folder, name


def _prepare(db, folder):
    db.execute("BEGIN IMMEDIATE")
    try:
        version, taken = db.execute("PRAGMA user_version").fetchone()[0], []
        if version > VERSION:
            raise StoreError("%s was written by a newer version of this program" % os.path.join(folder, NAME))
        if version == 0:  # else another program made it while this one waited
            for statement in filter(str.strip, TABLES.split(";")):
                db.execute(statement)
            taken = _take_over(db, folder)
            db.execute("PRAGMA user_version = %d" % VERSION)
        db.execute("COMMIT")
    except BaseException:
        db.execute("ROLLBACK")
        raise
    old_files.put_away(folder, taken)
    for _ in range(100 if version == 0 else 0):
        try:
            db.execute("PRAGMA journal_mode = WAL")  # readers do not wait for a writer; this itself does not wait for anyone
            break
        except sqlite3.OperationalError:  # others are reading; without it everything works too, only slower
            time.sleep(0.05)


def _take_over(db, folder):
    """Reads the files of older versions into the empty database. Returns those that were read."""
    taken = []
    for file, name in old_files.find(folder):
        try:
            entries, value, saved = old_files.read(file, name)
        except (OSError, ValueError, KeyError, TypeError, AttributeError):
            continue  # broken: it stays where it is
        if entries is None:
            _write(db, name, value, saved)
        else:
            _touch(db, name, saved)
            for key, one, at in entries:
                _enter(db, name, key, one, at)
        taken.append(file)
    return taken


@contextlib.contextmanager
def _open(folder, write=False):
    opened = _held.__dict__.setdefault("open", {})
    if folder in opened:
        yield opened[folder]
        return
    db = None
    try:
        if write:
            os.makedirs(folder, exist_ok=True)
        db = sqlite3.connect(os.path.join(folder, NAME), timeout=PATIENCE, isolation_level=None)
        db.execute("PRAGMA synchronous = NORMAL")
        if db.execute("PRAGMA user_version").fetchone()[0] != VERSION:
            _prepare(db, folder)
        if not write:
            yield db
            return
        db.execute("BEGIN IMMEDIATE")
        opened[folder] = db
        try:
            yield db
        except BaseException:
            db.execute("ROLLBACK")
            raise
        else:
            db.execute("COMMIT")
        finally:
            del opened[folder]
    except sqlite3.Error as error:
        raise StoreError("the database %s cannot be used: %s" % (os.path.join(folder, NAME), error)) from error
    finally:
        if db:
            db.close()


@contextlib.contextmanager
def _reading(path):
    """(connection or None when nothing was ever saved there, name)"""
    folder, name = place(path)
    if not os.path.exists(os.path.join(folder, NAME)) and not old_files.find(folder):
        yield None, name
        return
    with _open(folder) as db:
        yield db, name


@contextlib.contextmanager
def _writing(path):
    folder, name = place(path)
    with _open(folder, True) as db:
        yield db, name


@contextlib.contextmanager
def transaction(path):
    """What is loaded and saved inside, in the database of this path, happens at once or, after an error, not at all.
    Never wait or send a request inside: every other program that writes waits too."""
    with _writing(path):
        yield


def _touch(db, name, saved=None):
    before = db.execute("SELECT saved FROM documents WHERE name = ?", (name,)).fetchone()
    saved = saved or time.time()
    if before:  # two changes in one tick of the clock are two changes
        db.execute("UPDATE documents SET saved = ? WHERE name = ?", (max(saved, before[0] + 1e-6), name))
    else:
        db.execute("INSERT INTO documents (name, saved) VALUES (?, ?)", (name, saved))


def _write(db, name, value, saved=None):
    _touch(db, name, saved)
    db.execute("UPDATE documents SET value = ? WHERE name = ?", (json.dumps(value, ensure_ascii=False), name))


def _enter(db, name, key, value, saved):
    db.execute("INSERT INTO entries (name, key, value, saved) VALUES (?, ?, ?, ?) ON CONFLICT (name, key) DO UPDATE SET value = excluded.value, saved = excluded.saved",
               (name, key, json.dumps(value, ensure_ascii=False), saved))


# -- documents
def load(path):
    """The document, or {} when there is none."""
    with _reading(path) as (db, name):
        found = db and db.execute("SELECT value FROM documents WHERE name = ?", (name,)).fetchone()
    return json.loads(found[0]) if found and found[0] is not None else {}


def save(path, value):
    with _writing(path) as (db, name):
        _write(db, name, value)


def exists(path):
    with _reading(path) as (db, name):
        return bool(db and db.execute("SELECT 1 FROM documents WHERE name = ? AND value IS NOT NULL", (name,)).fetchone())


def stamp(path):
    """When a document or collection last changed, 0 when there is none."""
    with _reading(path) as (db, name):
        found = db and db.execute("SELECT saved FROM documents WHERE name = ?", (name,)).fetchone()
    return found[0] if found else 0


def documents(start):
    """The paths of the documents that begin with this path, in the order of their names."""
    with _reading(start) as (db, name):
        found = db.execute("SELECT name FROM documents WHERE substr(name, 1, ?) = ? AND value IS NOT NULL ORDER BY name", (len(name), name)).fetchall() if db else []
    return [os.path.join(place(start)[0], *one.split("/")) for one, in found]


def move(old, new):
    """Gives a document another name. One that has the new name already is an error."""
    if place(old)[0] != place(new)[0]:
        raise ValueError("a document stays in its database")
    with _writing(old) as (db, name):
        if exists(new):
            raise StoreError("there is a document %s already" % new)
        db.execute("UPDATE documents SET name = ? WHERE name = ?", (place(new)[1], name))


def remove(path):
    with _writing(path) as (db, name):
        db.execute("DELETE FROM documents WHERE name = ?", (name,))
        db.execute("DELETE FROM entries WHERE name = ?", (name,))


# -- collections
def entries(path, start=""):
    """{key: value} in the order they were first put in. start: only the keys that begin with it."""
    with _reading(path) as (db, name):
        found = db.execute("SELECT key, value FROM entries WHERE name = ? AND substr(key, 1, ?) = ? ORDER BY number", (name, len(start), start)).fetchall() if db else []
    return {key: json.loads(value) for key, value in found}


def entry(path, key):
    """One value, or None."""
    with _reading(path) as (db, name):
        found = db and db.execute("SELECT value FROM entries WHERE name = ? AND key = ?", (name, key)).fetchone()
    return json.loads(found[0]) if found else None


def put(path, values, gone=(), days=None, keep=None, replace=False):
    """Adds {key: value} or writes over what has the same key; the other entries stay.
    gone: keys to take out; days: entries not written for longer go too; keep: only this many of the newest stay; replace: nothing else stays."""
    now = time.time()
    with _writing(path) as (db, name):
        if replace:
            db.execute("DELETE FROM entries WHERE name = ?", (name,))
        for key in gone:
            db.execute("DELETE FROM entries WHERE name = ? AND key = ?", (name, key))
        for key, value in values.items():
            _enter(db, name, key, value, now)
        if days is not None:
            db.execute("DELETE FROM entries WHERE name = ? AND saved < ?", (name, now - days * 86400))
        if keep is not None:
            db.execute("DELETE FROM entries WHERE name = ? AND number NOT IN (SELECT number FROM entries WHERE name = ? ORDER BY saved DESC, number DESC LIMIT ?)",
                       (name, name, keep))
        _touch(db, name)
