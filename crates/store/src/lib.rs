//! The desktop never shares a SQLite connection. One worker serializes all writes.
use rusqlite::{Connection, params};
use std::{
    collections::{HashMap, HashSet},
    path::Path,
    sync::mpsc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use thiserror::Error;
use yingke_core::{Progress, Settings, Show};
#[derive(Debug, Error)]
pub enum Error {
    #[error("无法访问片库数据库")]
    Database(#[from] rusqlite::Error),
    #[error("片库文件损坏")]
    Format(#[from] serde_json::Error),
    #[error("无法创建数据目录")]
    File(#[from] std::io::Error),
    #[error("当前片库来自更新的映刻版本，请先升级客户端")]
    Newer,
    #[error("本地保存进程已退出")]
    Stopped,
}
type Result<T> = std::result::Result<T, Error>;
#[derive(Default)]
pub struct Library {
    pub shows: HashMap<String, Show>,
    pub history: HashMap<String, Progress>,
    episodes: HashMap<String, HashMap<String, Progress>>,
    pub favorites: Vec<String>,
    pub recent: Vec<String>,
    pub settings: Settings,
}
impl Library {
    pub fn episode(&self, id: &str, episode: &str) -> Option<&Progress> {
        self.episodes.get(id)?.get(episode)
    }
    pub fn progress_for(&self, show: &Show, index: usize) -> Option<&Progress> {
        self.episode(&show.id, &show.progress_id(index)?)
    }
    pub fn update(&mut self, id: &str, p: Progress) {
        let saved = self.episodes.entry(id.to_owned()).or_default();
        if saved
            .get(&p.episode_id)
            .is_some_and(|last| last.updated > p.updated)
        {
            return;
        }
        saved.insert(p.episode_id.clone(), p.clone());
        if self
            .history
            .get(id)
            .is_none_or(|last| last.updated <= p.updated)
        {
            self.history.insert(id.into(), p);
        }
    }
    pub fn forget(&mut self, id: Option<&str>) {
        if let Some(id) = id {
            self.history.remove(id);
            self.episodes.remove(id);
        } else {
            self.history.clear();
            self.episodes.clear();
        }
    }
    pub fn watched(&self) -> Vec<String> {
        let mut ids = self.history.keys().cloned().collect::<Vec<_>>();
        ids.sort_by_key(|key| std::cmp::Reverse(self.history[key].updated));
        ids
    }
    pub fn remember_search(&mut self, text: &str) {
        let keyword = text.trim().to_string();
        if keyword.is_empty() {
            return;
        }
        self.recent.retain(|s| s != &keyword);
        self.recent.insert(0, keyword);
        self.recent.truncate(10);
    }
    pub fn toggle(&mut self, key: &str) {
        if self.favorites.iter().any(|s| s == key) {
            self.favorites.retain(|s| s != key)
        } else {
            self.favorites.insert(0, key.to_string())
        }
    }
}
pub fn now() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_millis() as i64
}
pub enum Write {
    Summary(Box<Show>),
    Progress(String, Progress),
    Forget(Option<String>),
    Favorites(Vec<String>),
    Settings(Settings),
    Recent(Vec<String>),
    Barrier(mpsc::Sender<bool>),
}
struct Db(Connection);
impl Db {
    fn open(path: &Path) -> Result<Self> {
        if let Some(dir) = path.parent() {
            std::fs::create_dir_all(dir)?;
        }
        let mut c = Connection::open(path)?;
        c.busy_timeout(Duration::from_secs(2))?;
        c.execute_batch("PRAGMA foreign_keys=ON;")?;
        let version: i64 = c.pragma_query_value(None, "user_version", |row| row.get(0))?;
        if version > 2 {
            return Err(Error::Newer);
        }
        if version < 2 {
            let tx = c.transaction()?;
            if version == 0 {
                tx.execute_batch("CREATE TABLE IF NOT EXISTS shows(id TEXT PRIMARY KEY,summary TEXT NOT NULL);
                CREATE TABLE IF NOT EXISTS progress(show_id TEXT NOT NULL REFERENCES shows(id) ON DELETE CASCADE,
                   episode_id TEXT NOT NULL,idx INTEGER NOT NULL,position REAL NOT NULL,duration REAL NOT NULL,
                   done INTEGER NOT NULL,updated INTEGER NOT NULL, PRIMARY KEY(show_id,episode_id));
                CREATE INDEX IF NOT EXISTS recent_play ON progress(show_id,updated DESC);
                CREATE TABLE IF NOT EXISTS fav(id TEXT PRIMARY KEY REFERENCES shows(id) ON DELETE CASCADE,ord INTEGER NOT NULL);
                CREATE TABLE IF NOT EXISTS prefs(key TEXT PRIMARY KEY,json TEXT NOT NULL);")?;
            } else {
                tx.execute_batch(
                    "DELETE FROM shows WHERE id GLOB 'local:*';
                     UPDATE shows SET summary=json_remove(summary,'$.origin')
                     WHERE json_valid(summary) AND json_type(summary,'$.origin') IS NOT NULL;",
                )?;
            }
            tx.pragma_update(None, "user_version", 2)?;
            tx.commit()?;
        }
        Ok(Self(c))
    }
    fn read(&self) -> Result<Library> {
        let mut lib = Library::default();
        let mut stmt = self.0.prepare("SELECT summary FROM shows")?;
        for data in stmt.query_map([], |row| row.get::<_, String>(0))? {
            if let Ok(show) = serde_json::from_str::<Show>(&data?) {
                lib.shows.insert(show.id.clone(), show);
            }
        }
        let mut stmt = self.0.prepare(
            "SELECT show_id,episode_id,idx,position,duration,done,updated FROM progress
             WHERE episode_id GLOB 'episode:*'
             ORDER BY updated,rowid",
        )?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            lib.update(
                &r.get::<_, String>(0)?,
                Progress {
                    episode_id: r.get(1)?,
                    index: r.get::<_, u32>(2)? as usize,
                    position: r.get(3)?,
                    duration: r.get(4)?,
                    completed: r.get(5)?,
                    updated: r.get(6)?,
                },
            );
        }
        lib.favorites = self
            .0
            .prepare("SELECT id FROM fav ORDER BY ord")?
            .query_map([], |r| r.get(0))?
            .collect::<rusqlite::Result<Vec<String>>>()?;
        let mut stmt = self.0.prepare("SELECT key,json FROM prefs")?;
        let mut rows = stmt.query([])?;
        while let Some(r) = rows.next()? {
            let data: String = r.get(1)?;
            match r.get::<_, String>(0)?.as_str() {
                "settings" => {
                    lib.settings = serde_json::from_str::<Settings>(&data)
                        .unwrap_or_default()
                        .normalized()
                }
                "recent" => lib.recent = serde_json::from_str(&data).unwrap_or_default(),
                _ => {}
            }
        }
        Ok(lib)
    }
    fn write(&mut self, w: Write) -> Result<()> {
        match w {
            Write::Summary(mut s) => {
                // Never persist a short-lived playback address or HTTP credentials.
                s.episodes.clear();
                for u in std::iter::once(&mut s.cover)
                    .chain(std::iter::once(&mut s.wide))
                    .chain(s.people.iter_mut().map(|p| &mut p.avatar))
                {
                    if let Some(i) = u.find('?') {
                        u.truncate(i)
                    }
                }
                self.0.execute("INSERT INTO shows(id,summary) VALUES(?1,?2) ON CONFLICT(id) DO UPDATE SET summary=excluded.summary",params![s.id,serde_json::to_string(&s)?])?;
            }
            Write::Progress(id, p) => {
                self.0.execute("INSERT INTO progress VALUES(?1,?2,?3,?4,?5,?6,?7)
                   ON CONFLICT(show_id,episode_id) DO UPDATE SET idx=excluded.idx,position=excluded.position,
                   duration=excluded.duration,done=excluded.done,updated=excluded.updated WHERE excluded.updated>=progress.updated",
                   params![id,p.episode_id,p.index as i64,p.position.max(0.),p.duration.max(0.),p.completed,p.updated])?;
            }
            Write::Forget(Some(id)) => {
                self.0
                    .execute("DELETE FROM progress WHERE show_id=?1", [id])?;
            }
            Write::Forget(None) => {
                self.0.execute("DELETE FROM progress", [])?;
            }
            Write::Favorites(keys) => {
                let tx = self.0.transaction()?;
                tx.execute("DELETE FROM fav", [])?;
                for (i, id) in keys.iter().enumerate() {
                    tx.execute("INSERT INTO fav VALUES (?1,?2)", params![id, i as i64])?;
                }
                tx.commit()?;
            }
            Write::Settings(s) => {
                self.0.execute(
                    "INSERT OR REPLACE INTO prefs VALUES('settings',?1)",
                    [serde_json::to_string(&s.normalized())?],
                )?;
            }
            Write::Recent(mut items) => {
                let mut unique = HashSet::new();
                items.retain(|s| !s.is_empty() && unique.insert(s.clone()));
                items.truncate(10);
                self.0.execute(
                    "INSERT OR REPLACE INTO prefs VALUES('recent',?1)",
                    [serde_json::to_string(&items)?],
                )?;
            }
            Write::Barrier(_) => unreachable!(),
        }
        Ok(())
    }
}
pub struct Store {
    sender: Option<mpsc::Sender<Write>>,
    handle: Option<thread::JoinHandle<()>>,
    errors: mpsc::Receiver<Error>,
}
impl Store {
    pub fn start(path: &Path) -> Result<(Self, Library)> {
        let mut db = Db::open(path)?;
        let lib = db.read()?;
        let (tx, rx) = mpsc::channel();
        let (err, errors) = mpsc::channel();
        let handle = thread::Builder::new()
            .name("yingke-sqlite".into())
            .spawn(move || {
                let mut success = true;
                for event in rx {
                    if let Write::Barrier(ack) = event {
                        let _ = ack.send(success);
                        success = true;
                    } else if let Err(e) = db.write(event) {
                        success = false;
                        let _ = err.send(e);
                    }
                }
            })?;
        Ok((
            Self {
                sender: Some(tx),
                handle: Some(handle),
                errors,
            },
            lib,
        ))
    }
    pub fn submit(&self, w: Write) -> Result<()> {
        self.sender
            .as_ref()
            .ok_or(Error::Stopped)?
            .send(w)
            .map_err(|_| Error::Stopped)
    }
    pub fn error(&self) -> Option<Error> {
        self.errors.try_recv().ok()
    }
    pub fn flush(&self) -> Result<bool> {
        let (tx, rx) = mpsc::channel();
        self.submit(Write::Barrier(tx))?;
        rx.recv_timeout(Duration::from_secs(4))
            .map_err(|_| Error::Stopped)
    }
}
impl Drop for Store {
    fn drop(&mut self) {
        self.sender.take();
        if let Some(h) = self.handle.take() {
            let _ = h.join();
        }
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn history_roundtrip_and_delete() {
        let path = std::env::temp_dir()
            .join(format!("yingke-test-{}-{}", std::process::id(), now()))
            .join("lib.db");
        let (s, _) = Store::start(&path).unwrap();
        let id = "7733333333333333333".to_string();
        let show = Show {
            id: id.clone(),
            title: "风起长安".into(),
            cover: "https://example.org/a?secret".into(),
            ..Default::default()
        };
        s.submit(Write::Summary(Box::new(show))).unwrap();
        s.submit(Write::Favorites(vec![id.clone()])).unwrap();
        for n in [1, 3, 2] {
            s.submit(Write::Progress(
                id.clone(),
                Progress {
                    episode_id: format!("episode:{id}:6"),
                    index: 5,
                    position: n as f64,
                    updated: n,
                    ..Default::default()
                },
            ))
            .unwrap();
        }
        assert!(s.flush().unwrap());
        drop(s);
        let (s, lib) = Store::start(&path).unwrap();
        assert_eq!(lib.history[&id].position, 3.);
        assert!(!lib.shows[&id].cover.contains("secret"));
        s.submit(Write::Forget(None)).unwrap();
        s.submit(Write::Favorites(vec!["missing".to_string()]))
            .unwrap();
        assert!(!s.flush().unwrap());
        drop(s);
        let (s, lib) = Store::start(&path).unwrap();
        assert!(lib.history.is_empty());
        assert_eq!(lib.favorites, vec![id]);
        drop(s);
        std::fs::remove_file(&path).unwrap();
        std::fs::remove_dir(path.parent().unwrap()).unwrap();
    }
    #[test]
    fn upgrade_removes_file_entries_and_their_history_but_keeps_online_records() {
        let path = std::env::temp_dir().join(format!(
            "yingke-upgrade-{}-{}.db",
            std::process::id(),
            now()
        ));
        let db = Db::open(&path).unwrap();
        db.0.execute_batch(r#"
            PRAGMA user_version=1;
            INSERT INTO shows VALUES ('local:/old.m3u', '{"id":"local:/old.m3u","origin":"9000001"}'),
                                     ('9000001', '{"id":"9000001","origin":null}');
            INSERT INTO fav VALUES ('local:/old.m3u', 0), ('9000001', 1);
            INSERT INTO progress VALUES ('local:/old.m3u', '/old.mp4', 0, 7, 20, 0, 1),
                                        ('9000001', 'episode:9000001:1', 0, 12, 20, 0, 2);
        "#).unwrap();
        drop(db);
        let db = Db::open(&path).unwrap();
        let lib = db.read().unwrap();
        assert_eq!(lib.shows.len(), 1);
        assert!(lib.shows.contains_key("9000001"));
        assert_eq!(lib.favorites, ["9000001"]);
        assert_eq!(lib.history["9000001"].position, 12.);
        let (summary, progress): (String, i64) =
            db.0.query_row(
                "SELECT summary, (SELECT count(*) FROM progress) FROM shows",
                [],
                |row| Ok((row.get(0)?, row.get(1)?)),
            )
            .unwrap();
        assert_eq!(summary, r#"{"id":"9000001"}"#);
        assert_eq!(progress, 1);
        drop(db);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn search_limit() {
        let mut lib = Library::default();
        for i in 0..15 {
            lib.remember_search(&i.to_string());
        }
        lib.remember_search("8");
        assert_eq!(lib.recent.len(), 10);
        assert_eq!(lib.recent[0], "8");
    }
    #[test]
    fn schema_is_atomic_and_rejects_newer() {
        let path = std::env::temp_dir().join(format!(
            "yingke-migrate-{}-{}.db",
            std::process::id(),
            now()
        ));
        Connection::open(&path)
            .unwrap()
            .execute("CREATE TABLE progress(old_row TEXT);", [])
            .unwrap();
        assert!(Db::open(&path).is_err());
        let c = Connection::open(&path).unwrap();
        assert_eq!(
            c.query_row(
                "SELECT count(*) FROM sqlite_master WHERE name='shows'",
                [],
                |r| r.get::<_, i32>(0)
            )
            .unwrap(),
            0
        );
        c.pragma_update(None, "user_version", 9).unwrap();
        drop(c);
        assert!(matches!(Db::open(&path), Err(Error::Newer)));
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn one_position_per_series_and_number_survives_a_restart() {
        use yingke_core::{Episode, Media};
        let path = std::env::temp_dir().join(format!(
            "yingke-progress-{}-{}.db",
            std::process::id(),
            now()
        ));
        let mut show = Show {
            id: "9000001".into(),
            episodes: vec![Episode {
                id: "public:9000001:4".into(),
                title: String::new(),
                source: Media::Official(String::new()),
            }],
            ..Default::default()
        };
        let (store, _) = Store::start(&path).unwrap();
        store
            .submit(Write::Summary(Box::new(show.clone())))
            .unwrap();
        for (updated, position) in [(1, 5.), (3, 37.), (2, 19.)] {
            if updated == 3 {
                show.episodes[0].id = "908804".into();
                show.episodes[0].source = Media::Catalogue { number: 4 };
            }
            let saved = Progress {
                episode_id: show.progress_id(0).unwrap(),
                index: 3,
                updated,
                position,
                ..Default::default()
            };
            store
                .submit(Write::Progress(show.id.clone(), saved))
                .unwrap();
        }
        assert!(store.flush().unwrap());
        drop(store);
        let db = Connection::open(&path).unwrap();
        assert_eq!(
            db.query_row("SELECT count(*) FROM progress", [], |r| r.get::<_, i64>(0))
                .unwrap(),
            1
        );
        // A legacy record with a later timestamp must not take over "continue".
        db.execute(
            "INSERT INTO progress(show_id,episode_id,idx,position,duration,done,updated)
             VALUES (?1,?2,3,51,60,0,4)",
            params![show.id, show.episodes[0].id],
        )
        .unwrap();
        drop(db);
        let (store, lib) = Store::start(&path).unwrap();
        assert!(lib.episode(&show.id, &show.episodes[0].id).is_none());
        show.episodes[0].id = "999904".into();
        assert_eq!(lib.progress_for(&show, 0).unwrap().position, 37.);
        assert_eq!(lib.history[&show.id].resume_target(&show), Some((0, 37.)));
        show.id = "9000002".into();
        assert!(lib.progress_for(&show, 0).is_none());
        drop(store);
        std::fs::remove_file(path).unwrap();
    }
    #[test]
    fn separate_progress_for_episodes() {
        let mut lib = Library::default();
        for (ep, updated) in [("第一集", 2), ("第四集", 7), ("第一集", 1)] {
            lib.update(
                "剧",
                Progress {
                    episode_id: ep.into(),
                    updated,
                    ..Default::default()
                },
            );
        }
        assert!(lib.episode("剧", "第二集").is_none());
        assert_eq!(lib.episode("剧", "第一集").unwrap().updated, 2);
        assert_eq!(lib.history["剧"].episode_id, "第四集");
        lib.forget(Some("剧"));
        assert!(lib.episode("剧", "第四集").is_none());
    }
}
