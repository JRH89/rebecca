//! The built-in database: tables of records kept in memory and written to an append-only log.
//!
//! Every change is one JSON line in `db/<app>.log`, flushed before the request finishes. At
//! startup the log is replayed, and rewritten compactly once it holds mostly stale lines.

use std::collections::BTreeMap;
use std::fs::{self, File, OpenOptions};
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Condvar, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

use super::value::{from_json, json_string, Value};

/// Plain data that can cross threads (runtime values use `Rc`).
#[derive(Debug, Clone, PartialEq)]
pub enum Data {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    List(Vec<Data>),
    Map(Vec<(String, Data)>),
}

pub type Row = Vec<(String, Data)>;

impl Data {
    pub fn from_value(v: &Value) -> Data {
        match v {
            Value::Bool(b) => Data::Bool(*b),
            Value::Num(n) => Data::Num(*n),
            Value::Str(s) => Data::Str(s.to_string()),
            Value::List(l) => Data::List(l.borrow().iter().map(Data::from_value).collect()),
            Value::Record(r) => Data::Map(
                r.borrow()
                    .fields
                    .iter()
                    .map(|(k, v)| (k.clone(), Data::from_value(v)))
                    .collect(),
            ),
            _ => Data::Null,
        }
    }
    pub fn to_value(&self) -> Value {
        match self {
            Data::Null => Value::Null,
            Data::Bool(b) => Value::Bool(*b),
            Data::Num(n) => Value::Num(*n),
            Data::Str(s) => Value::str(s),
            Data::List(l) => Value::list(l.iter().map(Data::to_value).collect()),
            Data::Map(m) => {
                Value::record(m.iter().map(|(k, v)| (k.clone(), v.to_value())).collect())
            }
        }
    }
    fn write_json(&self, out: &mut String) {
        match self {
            Data::Null => out.push_str("null"),
            Data::Bool(b) => out.push_str(if *b { "true" } else { "false" }),
            Data::Num(n) => out.push_str(&super::value::format_num(*n)),
            Data::Str(s) => json_string(s, out),
            Data::List(l) => {
                out.push('[');
                for (i, x) in l.iter().enumerate() {
                    if i > 0 {
                        out.push(',');
                    }
                    x.write_json(out);
                }
                out.push(']');
            }
            Data::Map(m) => write_map(m, out),
        }
    }
}

fn write_map(m: &[(String, Data)], out: &mut String) {
    out.push('{');
    for (i, (k, v)) in m.iter().enumerate() {
        if i > 0 {
            out.push(',');
        }
        json_string(k, out);
        out.push(':');
        v.write_json(out);
    }
    out.push('}');
}

pub fn row_get<'a>(row: &'a Row, key: &str) -> Option<&'a Data> {
    row.iter().find(|(k, _)| k == key).map(|(_, v)| v)
}

fn row_set(row: &mut Row, key: &str, value: Data) {
    match row.iter_mut().find(|(k, _)| k == key) {
        Some(slot) => slot.1 = value,
        None => row.push((key.to_string(), value)),
    }
}

#[derive(Default, Clone)]
struct Table {
    next_id: u64,
    rows: BTreeMap<u64, Row>,
}

#[derive(Default)]
struct Inner {
    /// Shared with copies of the database until one side changes a table.
    tables: BTreeMap<String, Arc<Table>>,
    log: Option<File>,
    log_lines: usize,
    /// Goes up with every change.
    version: u64,
}

pub struct Db {
    path: Option<PathBuf>,
    inner: Mutex<Inner>,
    changed: Condvar,
}

pub fn now_secs() -> f64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs_f64().floor())
        .unwrap_or(0.0)
}

/// Why a write was refused.
#[derive(Debug, PartialEq)]
pub enum WriteError {
    Taken(String),
    Missing,
}

impl Db {
    /// A database that lives only in memory (tests, scripts).
    pub fn memory() -> Db {
        Db {
            path: None,
            inner: Mutex::new(Inner::default()),
            changed: Condvar::new(),
        }
    }

    pub fn open(path: &Path) -> std::io::Result<Db> {
        if let Some(dir) = path.parent() {
            fs::create_dir_all(dir)?;
        }
        let mut inner = Inner::default();
        if path.exists() {
            for line in BufReader::new(File::open(path)?).lines() {
                let line = line?;
                if line.trim().is_empty() {
                    continue;
                }
                inner.log_lines += 1;
                if let Some(entry) = from_json(&line) {
                    apply(&mut inner, &entry);
                }
            }
        }
        let live: usize = inner.tables.values().map(|t| t.rows.len()).sum();
        if inner.log_lines > 200 && inner.log_lines > live * 2 {
            compact(&inner, path)?;
            inner.log_lines = live;
        }
        inner.log = Some(OpenOptions::new().create(true).append(true).open(path)?);
        Ok(Db {
            path: Some(path.to_path_buf()),
            inner: Mutex::new(inner),
            changed: Condvar::new(),
        })
    }

    /// A copy to look at. Whatever is changed in it is forgotten with it.
    pub fn copy(&self) -> Db {
        let inner = self.lock();
        Db {
            path: None,
            inner: Mutex::new(Inner {
                tables: inner.tables.clone(),
                version: inner.version,
                ..Inner::default()
            }),
            changed: Condvar::new(),
        }
    }

    /// A number that goes up with every change.
    pub fn version(&self) -> u64 {
        self.lock().version
    }

    /// Wait for a change since `version`, but not for longer than this. Gives the version now.
    pub fn wait(&self, version: u64, longest: Duration) -> u64 {
        self.changed
            .wait_timeout_while(self.lock(), longest, |inner| inner.version == version)
            .unwrap_or_else(|e| e.into_inner())
            .0
            .version
    }

    pub fn path(&self) -> Option<&Path> {
        self.path.as_deref()
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    pub fn get(&self, table: &str, id: u64) -> Option<Row> {
        self.lock().tables.get(table)?.rows.get(&id).cloned()
    }

    pub fn all(&self, table: &str) -> Vec<Row> {
        self.lock()
            .tables
            .get(table)
            .map(|t| t.rows.values().cloned().collect())
            .unwrap_or_default()
    }

    pub fn count(&self, table: &str) -> usize {
        self.lock().tables.get(table).map_or(0, |t| t.rows.len())
    }

    pub fn find_by(&self, table: &str, field: &str, value: &Data) -> Vec<Row> {
        let inner = self.lock();
        let Some(t) = inner.tables.get(table) else {
            return vec![];
        };
        t.rows
            .values()
            .filter(|r| row_get(r, field) == Some(value))
            .cloned()
            .collect()
    }

    /// Insert a row, refusing if any `unique` field's value is already used. Returns the stored row.
    pub fn insert(
        &self,
        table: &str,
        mut fields: Row,
        unique: &[String],
    ) -> Result<Row, WriteError> {
        let mut inner = self.lock();
        let t = Arc::make_mut(inner.tables.entry(table.to_string()).or_default());
        check_unique(t, &fields, unique, None)?;
        t.next_id += 1;
        let id = t.next_id;
        let now = Data::Num(now_secs());
        fields.retain(|(k, _)| k != "id" && k != "created_at" && k != "updated_at");
        let mut row: Row = vec![("id".into(), Data::Num(id as f64))];
        row.extend(fields);
        row.push(("created_at".into(), now.clone()));
        row.push(("updated_at".into(), now));
        t.rows.insert(id, row.clone());
        self.save(&mut inner, "put", table, id, Some(&row));
        Ok(row)
    }

    pub fn update(
        &self,
        table: &str,
        id: u64,
        fields: Row,
        unique: &[String],
    ) -> Result<Row, WriteError> {
        let mut inner = self.lock();
        let t = Arc::make_mut(inner.tables.get_mut(table).ok_or(WriteError::Missing)?);
        check_unique(t, &fields, unique, Some(id))?;
        let row = t.rows.get_mut(&id).ok_or(WriteError::Missing)?;
        for (k, v) in fields {
            if k != "id" && k != "created_at" && k != "updated_at" {
                row_set(row, &k, v);
            }
        }
        row_set(row, "updated_at", Data::Num(now_secs()));
        let row = row.clone();
        self.save(&mut inner, "put", table, id, Some(&row));
        Ok(row)
    }

    pub fn delete(&self, table: &str, id: u64) -> bool {
        let mut inner = self.lock();
        let removed = inner
            .tables
            .get_mut(table)
            .and_then(|t| Arc::make_mut(t).rows.remove(&id))
            .is_some();
        if removed {
            self.save(&mut inner, "del", table, id, None);
        }
        removed
    }

    /// Write a change down, and tell whoever is waiting for one.
    fn save(&self, inner: &mut Inner, op: &str, table: &str, id: u64, row: Option<&Row>) {
        write_log(inner, op, table, id, row);
        inner.version += 1;
        self.changed.notify_all();
    }

    pub fn tables(&self) -> Vec<(String, usize)> {
        self.lock()
            .tables
            .iter()
            .map(|(k, t)| (k.clone(), t.rows.len()))
            .collect()
    }
}

fn check_unique(
    t: &Table,
    fields: &Row,
    unique: &[String],
    except: Option<u64>,
) -> Result<(), WriteError> {
    for name in unique {
        let Some(value) = row_get(fields, name) else {
            continue;
        };
        if matches!(value, Data::Null) {
            continue;
        }
        let norm = |d: &Data| match d {
            Data::Str(s) => Data::Str(s.to_lowercase()),
            other => other.clone(),
        };
        let want = norm(value);
        if t.rows
            .iter()
            .any(|(id, r)| Some(*id) != except && row_get(r, name).map(norm) == Some(want.clone()))
        {
            return Err(WriteError::Taken(name.clone()));
        }
    }
    Ok(())
}

fn entry_json(op: &str, table: &str, id: u64, row: Option<&Row>) -> String {
    let mut line = String::from("{\"op\":");
    json_string(op, &mut line);
    line.push_str(",\"t\":");
    json_string(table, &mut line);
    line.push_str(&format!(",\"id\":{id}"));
    if let Some(row) = row {
        line.push_str(",\"row\":");
        write_map(row, &mut line);
    }
    line.push('}');
    line
}

fn write_log(inner: &mut Inner, op: &str, table: &str, id: u64, row: Option<&Row>) {
    let line = entry_json(op, table, id, row);
    if let Some(f) = inner.log.as_mut() {
        // A failed write would silently lose data, so it's fatal for the request (the server logs it).
        writeln!(f, "{line}")
            .and_then(|_| f.flush())
            .expect("Rebecca couldn't write to its database log");
        inner.log_lines += 1;
    }
}

fn apply(inner: &mut Inner, entry: &Value) {
    let (Value::Str(op), Value::Str(table), Some(id)) =
        (entry.get("op"), entry.get("t"), entry.get("id").as_num())
    else {
        return;
    };
    let id = id as u64;
    let t = Arc::make_mut(inner.tables.entry(table.to_string()).or_default());
    t.next_id = t.next_id.max(id);
    match &*op {
        "put" => {
            if let Data::Map(row) = Data::from_value(&entry.get("row")) {
                t.rows.insert(id, row);
            }
        }
        "del" => {
            t.rows.remove(&id);
        }
        _ => {}
    }
}

fn compact(inner: &Inner, path: &Path) -> std::io::Result<()> {
    let tmp = path.with_extension("log.tmp");
    {
        let mut f = File::create(&tmp)?;
        for (name, t) in &inner.tables {
            for (id, row) in &t.rows {
                writeln!(f, "{}", entry_json("put", name, *id, Some(row)))?;
            }
            // Keep the id counter even when the newest rows were deleted, so ids are never reused.
            if t.rows.keys().next_back() != Some(&t.next_id) && t.next_id > 0 {
                writeln!(f, "{}", entry_json("del", name, t.next_id, None))?;
            }
        }
        f.sync_all()?;
    }
    fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn s(v: &str) -> Data {
        Data::Str(v.into())
    }

    #[test]
    fn a_copy_is_only_for_looking() {
        let db = Db::memory();
        let row = |n: f64| vec![("n".to_string(), Data::Num(n))];
        db.insert("T", row(1.0), &[]).unwrap();
        let copy = db.copy();
        copy.insert("T", row(2.0), &[]).unwrap();
        copy.update("T", 1, row(9.0), &[]).unwrap();
        db.insert("T", row(3.0), &[]).unwrap();
        assert_eq!((db.count("T"), copy.count("T")), (2, 2));
        assert_eq!(
            row_get(&db.get("T", 1).unwrap(), "n"),
            Some(&Data::Num(1.0))
        );
        assert_eq!(
            row_get(&db.get("T", 2).unwrap(), "n"),
            Some(&Data::Num(3.0))
        );
        assert_eq!(
            row_get(&copy.get("T", 1).unwrap(), "n"),
            Some(&Data::Num(9.0))
        );
    }

    #[test]
    fn waiting_ends_with_a_change() {
        let db = Arc::new(Db::memory());
        let now = db.version();
        assert_eq!(db.wait(now, Duration::from_millis(5)), now);
        let other = db.clone();
        let change = std::thread::spawn(move || other.insert("T", vec![], &[]).unwrap());
        assert_ne!(db.wait(now, Duration::from_secs(10)), now);
        change.join().unwrap();
        assert!(!db.delete("T", 5));
        assert_eq!(db.version(), now + 1);
    }

    #[test]
    fn insert_update_delete_survive_reopen() {
        let dir =
            std::env::temp_dir().join(format!("rebecca-db-{}", crate::chill::crypto::token()));
        let path = dir.join("app.log");
        {
            let db = Db::open(&path).unwrap();
            let a = db
                .insert("Post", vec![("title".into(), s("One"))], &[])
                .unwrap();
            db.insert("Post", vec![("title".into(), s("Two"))], &[])
                .unwrap();
            db.update("Post", 1, vec![("title".into(), s("Uno"))], &[])
                .unwrap();
            assert!(db.delete("Post", 2));
            assert_eq!(row_get(&a, "id"), Some(&Data::Num(1.0)));
        }
        let db = Db::open(&path).unwrap();
        let rows = db.all("Post");
        assert_eq!(rows.len(), 1);
        assert_eq!(row_get(&rows[0], "title"), Some(&s("Uno")));
        let next = db.insert("Post", vec![], &[]).unwrap();
        assert_eq!(
            row_get(&next, "id"),
            Some(&Data::Num(3.0)),
            "ids are never reused"
        );
        fs::remove_dir_all(dir).ok();
    }

    #[test]
    fn unique_fields_ignore_case() {
        let db = Db::memory();
        let u = vec!["email".to_string()];
        db.insert("User", vec![("email".into(), s("a@x.com"))], &u)
            .unwrap();
        assert_eq!(
            db.insert("User", vec![("email".into(), s("A@X.com"))], &u),
            Err(WriteError::Taken("email".into()))
        );
        db.update("User", 1, vec![("email".into(), s("A@x.com"))], &u)
            .expect("a row can keep its own value");
    }
}
