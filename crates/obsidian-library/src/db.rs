use anyhow::{anyhow, Result};
use obsidian_core::{
    DbStats, DownloadRecord, DownloadStatus, HistoryRecord, HomeShelf, HomeTrack, LocalFolder,
    LocalTrack, Playlist, PlaylistTrack, SearchHistoryRecord, Track,
};
use rusqlite::{params, Connection, OptionalExtension, Row};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, MutexGuard};
use std::time::{SystemTime, UNIX_EPOCH};

pub const SCHEMA_VERSION: i64 = 1;

/// Table/column names mirror the Android Room database (AppDatabase v15) used by the Windows app.
pub const SCHEMA_SQL: &str = r#"
CREATE TABLE IF NOT EXISTS playlists (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  name TEXT NOT NULL,
  isLikedSongs INTEGER NOT NULL DEFAULT 0,
  isDownloadFolder INTEGER NOT NULL DEFAULT 0,
  coverArtUrl TEXT,
  trackCount INTEGER NOT NULL DEFAULT 0,
  spotifyPlaylistId TEXT,
  syncState TEXT NOT NULL DEFAULT 'IDLE',
  syncProgress INTEGER NOT NULL DEFAULT 0,
  syncTotal INTEGER NOT NULL DEFAULT 0,
  lastPlayedTimestamp INTEGER NOT NULL DEFAULT 0,
  customCoverUri TEXT
);

CREATE TABLE IF NOT EXISTS playlist_tracks (
  id INTEGER PRIMARY KEY AUTOINCREMENT,
  playlistId INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
  videoId TEXT NOT NULL,
  title TEXT NOT NULL,
  artist TEXT NOT NULL,
  thumbnailUrl TEXT NOT NULL DEFAULT '',
  timestamp INTEGER NOT NULL,
  occurrence INTEGER NOT NULL DEFAULT 0,
  sourcePosition INTEGER NOT NULL DEFAULT 2147483647,
  recordingLanguage TEXT,
  durationSec INTEGER,
  UNIQUE (playlistId, videoId, occurrence)
);
CREATE INDEX IF NOT EXISTS idx_playlist_tracks_playlist ON playlist_tracks(playlistId);

CREATE TABLE IF NOT EXISTS tracks (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  artist TEXT NOT NULL,
  thumbnailUrl TEXT NOT NULL DEFAULT '',
  spotifyTrackId TEXT UNIQUE,
  videoId TEXT
);

CREATE TABLE IF NOT EXISTS playlist_track_cross_ref (
  playlistId INTEGER NOT NULL REFERENCES playlists(id) ON DELETE CASCADE,
  trackId TEXT NOT NULL REFERENCES tracks(id) ON DELETE CASCADE,
  orderIndex INTEGER NOT NULL,
  PRIMARY KEY (playlistId, trackId)
);

CREATE TABLE IF NOT EXISTS downloads (
  videoId TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  artist TEXT NOT NULL,
  thumbnailUrl TEXT NOT NULL DEFAULT '',
  localArtworkPath TEXT,
  localFilePath TEXT,
  progress REAL NOT NULL DEFAULT 0,
  status TEXT NOT NULL DEFAULT 'PENDING',
  addedAt INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS history (
  videoId TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  uploader TEXT NOT NULL DEFAULT '',
  thumbnailUrl TEXT NOT NULL DEFAULT '',
  timestampMs INTEGER NOT NULL,
  timestampStr TEXT NOT NULL DEFAULT '',
  playCount INTEGER NOT NULL DEFAULT 1,
  lastSource TEXT NOT NULL DEFAULT 'home'
);

CREATE TABLE IF NOT EXISTS search_history (
  videoId TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  uploader TEXT NOT NULL DEFAULT '',
  thumbnailUrl TEXT NOT NULL DEFAULT '',
  timestampMs INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS home_shelves (
  id TEXT PRIMARY KEY,
  title TEXT NOT NULL,
  subtitle TEXT NOT NULL DEFAULT '',
  displayOrder INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS home_tracks (
  videoId TEXT NOT NULL,
  shelfId TEXT NOT NULL,
  title TEXT NOT NULL,
  artist TEXT NOT NULL,
  thumbnailUrl TEXT NOT NULL DEFAULT '',
  durationSeconds INTEGER NOT NULL DEFAULT 0,
  isOfficial INTEGER NOT NULL DEFAULT 0,
  type TEXT NOT NULL DEFAULT 'song',
  browseId TEXT,
  displayOrder INTEGER NOT NULL DEFAULT 0,
  PRIMARY KEY (videoId, shelfId)
);

CREATE TABLE IF NOT EXISTS local_tracks (
  id TEXT PRIMARY KEY,
  path TEXT NOT NULL UNIQUE,
  title TEXT NOT NULL,
  artist TEXT NOT NULL,
  album TEXT,
  albumArtist TEXT,
  durationSec REAL,
  trackNo INTEGER,
  discNo INTEGER,
  year TEXT,
  genre TEXT,
  artworkPath TEXT,
  fileSize INTEGER NOT NULL DEFAULT 0,
  mtimeMs INTEGER NOT NULL DEFAULT 0,
  addedAt INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS local_folders (
  path TEXT PRIMARY KEY,
  addedAt INTEGER NOT NULL,
  lastScanAt INTEGER
);

CREATE TABLE IF NOT EXISTS lyrics_cache (
  key TEXT PRIMARY KEY,
  source TEXT NOT NULL,
  payload TEXT NOT NULL,
  updatedAt INTEGER NOT NULL
);

CREATE TABLE IF NOT EXISTS stream_cache (
  key TEXT PRIMARY KEY,
  payload TEXT NOT NULL,
  updatedAt INTEGER NOT NULL
);
"#;

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Debug, Clone, Default)]
pub struct TrackInput {
    pub video_id: String,
    pub title: String,
    pub artist: String,
    pub thumbnail_url: String,
    pub duration_sec: Option<f64>,
    pub occurrence: i64,
    pub source_position: Option<i64>,
    pub recording_language: Option<String>,
}

impl TrackInput {
    pub fn from_track(track: &Track) -> Self {
        Self {
            video_id: track.source_id.clone(),
            title: track.title.clone(),
            artist: track.artist.clone(),
            thumbnail_url: track.thumbnail_url.clone().unwrap_or_default(),
            duration_sec: track.duration.map(|d| d.as_secs_f64()),
            occurrence: 0,
            source_position: None,
            recording_language: None,
        }
    }
}

#[derive(Clone)]
pub struct Library {
    conn: Arc<Mutex<Connection>>,
}

const PLAYLIST_SELECT: &str = "
  SELECT p.id, p.name, p.isLikedSongs, p.isDownloadFolder, p.coverArtUrl,
         COALESCE((SELECT COUNT(*) FROM playlist_tracks pt WHERE pt.playlistId = p.id), 0) AS trackCount,
         p.spotifyPlaylistId, p.syncState, p.syncProgress, p.syncTotal, p.lastPlayedTimestamp, p.customCoverUri
  FROM playlists p
";

fn map_playlist(row: &Row<'_>) -> rusqlite::Result<Playlist> {
    Ok(Playlist {
        id: row.get("id")?,
        name: row.get("name")?,
        is_liked_songs: row.get::<_, i64>("isLikedSongs")? == 1,
        is_download_folder: row.get::<_, i64>("isDownloadFolder")? == 1,
        cover_art_url: row.get("coverArtUrl")?,
        track_count: row.get("trackCount")?,
        spotify_playlist_id: row.get("spotifyPlaylistId")?,
        sync_state: row.get("syncState")?,
        sync_progress: row.get("syncProgress")?,
        sync_total: row.get("syncTotal")?,
        last_played_timestamp: row.get("lastPlayedTimestamp")?,
        custom_cover_uri: row.get("customCoverUri")?,
    })
}

fn map_playlist_track(row: &Row<'_>) -> rusqlite::Result<PlaylistTrack> {
    Ok(PlaylistTrack {
        id: row.get("id")?,
        playlist_id: row.get("playlistId")?,
        video_id: row.get("videoId")?,
        title: row.get("title")?,
        artist: row.get("artist")?,
        thumbnail_url: row.get("thumbnailUrl")?,
        timestamp: row.get("timestamp")?,
        occurrence: row.get("occurrence")?,
        source_position: row.get("sourcePosition")?,
        recording_language: row.get("recordingLanguage")?,
        duration_sec: row.get::<_, Option<f64>>("durationSec")?,
    })
}

fn map_local_track(row: &Row<'_>) -> rusqlite::Result<LocalTrack> {
    Ok(LocalTrack {
        id: row.get("id")?,
        path: row.get("path")?,
        title: row.get("title")?,
        artist: row.get("artist")?,
        album: row.get("album")?,
        album_artist: row.get("albumArtist")?,
        duration_sec: row.get("durationSec")?,
        track_no: row.get("trackNo")?,
        disc_no: row.get("discNo")?,
        year: row.get("year")?,
        genre: row.get("genre")?,
        artwork_path: row.get("artworkPath")?,
        file_size: row.get("fileSize")?,
        mtime_ms: row.get("mtimeMs")?,
        added_at: row.get("addedAt")?,
    })
}

fn map_download(row: &Row<'_>) -> rusqlite::Result<DownloadRecord> {
    Ok(DownloadRecord {
        video_id: row.get("videoId")?,
        title: row.get("title")?,
        artist: row.get("artist")?,
        thumbnail_url: row.get("thumbnailUrl")?,
        local_artwork_path: row.get("localArtworkPath")?,
        local_file_path: row.get("localFilePath")?,
        progress: row.get("progress")?,
        status: DownloadStatus::parse(&row.get::<_, String>("status")?),
        added_at: row.get("addedAt")?,
    })
}

fn map_history(row: &Row<'_>) -> rusqlite::Result<HistoryRecord> {
    Ok(HistoryRecord {
        video_id: row.get("videoId")?,
        title: row.get("title")?,
        uploader: row.get("uploader")?,
        thumbnail_url: row.get("thumbnailUrl")?,
        timestamp_ms: row.get("timestampMs")?,
        timestamp_str: row.get("timestampStr")?,
        play_count: row.get("playCount")?,
        last_source: row.get("lastSource")?,
    })
}

fn map_search_history(row: &Row<'_>) -> rusqlite::Result<SearchHistoryRecord> {
    Ok(SearchHistoryRecord {
        video_id: row.get("videoId")?,
        title: row.get("title")?,
        uploader: row.get("uploader")?,
        thumbnail_url: row.get("thumbnailUrl")?,
        timestamp_ms: row.get("timestampMs")?,
    })
}

fn update_track_count_conn(conn: &Connection, playlist_id: i64) -> rusqlite::Result<()> {
    conn.execute(
        "UPDATE playlists SET trackCount = (SELECT COUNT(*) FROM playlist_tracks WHERE playlistId = ?) WHERE id = ?",
        params![playlist_id, playlist_id],
    )?;
    Ok(())
}

fn is_track_in_playlist_conn(
    conn: &Connection,
    playlist_id: i64,
    video_id: &str,
) -> rusqlite::Result<bool> {
    let row: Option<i64> = conn
        .query_row(
            "SELECT 1 FROM playlist_tracks WHERE playlistId = ? AND videoId = ? LIMIT 1",
            params![playlist_id, video_id],
            |r| r.get(0),
        )
        .optional()?;
    Ok(row.is_some())
}

fn add_track_conn(
    conn: &Connection,
    playlist_id: i64,
    track: &TrackInput,
    silent: bool,
) -> rusqlite::Result<i64> {
    if !silent && is_track_in_playlist_conn(conn, playlist_id, &track.video_id)? {
        return Ok(-1);
    }
    let position = match track.source_position {
        Some(p) => p,
        None => {
            let max: i64 = conn.query_row(
                "SELECT COALESCE(MAX(sourcePosition), 0) FROM playlist_tracks WHERE playlistId = ? AND sourcePosition < 2147483647",
                params![playlist_id],
                |r| r.get(0),
            )?;
            max + 1
        }
    };
    conn.execute(
        "INSERT OR IGNORE INTO playlist_tracks
          (playlistId, videoId, title, artist, thumbnailUrl, timestamp, occurrence, sourcePosition, recordingLanguage, durationSec)
         VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        params![
            playlist_id,
            track.video_id,
            track.title,
            track.artist,
            track.thumbnail_url,
            now_ms(),
            track.occurrence,
            position,
            track.recording_language,
            track.duration_sec,
        ],
    )?;
    update_track_count_conn(conn, playlist_id)?;
    Ok(conn.last_insert_rowid())
}

fn get_playlist_conn(conn: &Connection, id: i64) -> rusqlite::Result<Option<Playlist>> {
    conn.query_row(
        &format!("{PLAYLIST_SELECT} WHERE p.id = ? LIMIT 1"),
        params![id],
        map_playlist,
    )
    .optional()
}

fn get_liked_songs_conn(conn: &Connection) -> rusqlite::Result<Option<Playlist>> {
    conn.query_row(
        &format!("{PLAYLIST_SELECT} WHERE p.isLikedSongs = 1 LIMIT 1"),
        [],
        map_playlist,
    )
    .optional()
}

fn ensure_liked_songs_conn(conn: &Connection) -> rusqlite::Result<i64> {
    if let Some(p) = get_liked_songs_conn(conn)? {
        return Ok(p.id);
    }
    conn.execute(
        "INSERT INTO playlists (name, isLikedSongs) VALUES ('Liked Songs', 1)",
        [],
    )?;
    Ok(conn.last_insert_rowid())
}

impl Library {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            std::fs::create_dir_all(parent)?;
        }
        let conn = Connection::open(path)?;
        Self::from_conn(conn)
    }

    pub fn open_in_memory() -> Result<Self> {
        let conn = Connection::open_in_memory()?;
        Self::from_conn(conn)
    }

    fn from_conn(conn: Connection) -> Result<Self> {
        conn.execute_batch("PRAGMA foreign_keys = ON;")?;
        let _ = conn.pragma_update(None, "journal_mode", "WAL");
        conn.execute_batch(SCHEMA_SQL)?;
        let version: i64 = conn.query_row("PRAGMA user_version", [], |r| r.get(0))?;
        if version < SCHEMA_VERSION {
            conn.pragma_update(None, "user_version", SCHEMA_VERSION)?;
        }
        Ok(Self {
            conn: Arc::new(Mutex::new(conn)),
        })
    }

    fn db(&self) -> MutexGuard<'_, Connection> {
        self.conn.lock().unwrap_or_else(|e| e.into_inner())
    }

    // ── Playlists ──────────────────────────────────────────────────────────

    pub fn list_playlists(&self) -> Result<Vec<Playlist>> {
        let conn = self.db();
        let mut stmt = conn.prepare(&format!(
            "{PLAYLIST_SELECT} WHERE p.isDownloadFolder = 0
             ORDER BY p.isLikedSongs DESC, p.lastPlayedTimestamp DESC, p.id DESC"
        ))?;
        let rows = stmt
            .query_map([], map_playlist)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn list_download_folders(&self) -> Result<Vec<Playlist>> {
        let conn = self.db();
        let mut stmt = conn.prepare(&format!(
            "{PLAYLIST_SELECT} WHERE p.isDownloadFolder = 1 ORDER BY p.lastPlayedTimestamp DESC, p.id DESC"
        ))?;
        let rows = stmt
            .query_map([], map_playlist)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn get_playlist(&self, id: i64) -> Result<Option<Playlist>> {
        Ok(get_playlist_conn(&self.db(), id)?)
    }

    pub fn get_liked_songs_playlist(&self) -> Result<Option<Playlist>> {
        Ok(get_liked_songs_conn(&self.db())?)
    }

    pub fn ensure_liked_songs(&self) -> Result<i64> {
        Ok(ensure_liked_songs_conn(&self.db())?)
    }

    pub fn get_playlist_by_name(&self, name: &str) -> Result<Option<Playlist>> {
        let conn = self.db();
        Ok(conn
            .query_row(
                &format!("{PLAYLIST_SELECT} WHERE p.isDownloadFolder = 0 AND LOWER(TRIM(p.name)) = LOWER(TRIM(?)) LIMIT 1"),
                params![name],
                map_playlist,
            )
            .optional()?)
    }

    pub fn get_download_folder_by_name(&self, name: &str) -> Result<Option<Playlist>> {
        let conn = self.db();
        Ok(conn
            .query_row(
                &format!("{PLAYLIST_SELECT} WHERE p.isDownloadFolder = 1 AND LOWER(TRIM(p.name)) = LOWER(TRIM(?)) LIMIT 1"),
                params![name],
                map_playlist,
            )
            .optional()?)
    }

    pub fn create_playlist(&self, name: &str) -> Result<i64> {
        self.create_playlist_full(name, false, false, None, None)
    }

    pub fn create_playlist_full(
        &self,
        name: &str,
        is_liked_songs: bool,
        is_download_folder: bool,
        spotify_playlist_id: Option<&str>,
        cover_art_url: Option<&str>,
    ) -> Result<i64> {
        let conn = self.db();
        conn.execute(
            "INSERT INTO playlists (name, isLikedSongs, isDownloadFolder, spotifyPlaylistId, coverArtUrl, lastPlayedTimestamp)
             VALUES (?, ?, ?, ?, ?, ?)",
            params![
                name,
                if is_liked_songs { 1 } else { 0 },
                if is_download_folder { 1 } else { 0 },
                spotify_playlist_id,
                cover_art_url,
                now_ms()
            ],
        )?;
        Ok(conn.last_insert_rowid())
    }

    pub fn ensure_download_folder(&self, name: &str) -> Result<i64> {
        if let Some(existing) = self.get_download_folder_by_name(name)? {
            return Ok(existing.id);
        }
        self.create_playlist_full(name, false, true, None, None)
    }

    pub fn rename_playlist(&self, id: i64, name: &str) -> Result<()> {
        self.db().execute(
            "UPDATE playlists SET name = ? WHERE id = ?",
            params![name, id],
        )?;
        Ok(())
    }

    pub fn update_playlist_details(
        &self,
        id: i64,
        name: &str,
        custom_cover_uri: Option<&str>,
    ) -> Result<()> {
        self.db().execute(
            "UPDATE playlists SET name = ?, customCoverUri = ? WHERE id = ?",
            params![name, custom_cover_uri, id],
        )?;
        Ok(())
    }

    pub fn update_playlist_custom_cover(
        &self,
        id: i64,
        custom_cover_uri: Option<&str>,
    ) -> Result<()> {
        self.db().execute(
            "UPDATE playlists SET customCoverUri = ? WHERE id = ?",
            params![custom_cover_uri, id],
        )?;
        Ok(())
    }

    pub fn update_playlist_cover(&self, id: i64, cover_art_url: Option<&str>) -> Result<()> {
        self.db().execute(
            "UPDATE playlists SET coverArtUrl = ? WHERE id = ?",
            params![cover_art_url, id],
        )?;
        Ok(())
    }

    pub fn update_playlist_sync(
        &self,
        id: i64,
        state: &str,
        progress: i64,
        total: i64,
    ) -> Result<()> {
        self.db().execute(
            "UPDATE playlists SET syncState = ?, syncProgress = ?, syncTotal = ? WHERE id = ?",
            params![state, progress, total, id],
        )?;
        Ok(())
    }

    pub fn delete_playlist(&self, id: i64) -> Result<()> {
        self.db()
            .execute("DELETE FROM playlists WHERE id = ?", params![id])?;
        Ok(())
    }

    pub fn touch_playlist_played(&self, id: i64, timestamp_ms: i64) -> Result<()> {
        self.db().execute(
            "UPDATE playlists SET lastPlayedTimestamp = ? WHERE id = ?",
            params![timestamp_ms, id],
        )?;
        Ok(())
    }

    pub fn update_track_count(&self, playlist_id: i64) -> Result<()> {
        update_track_count_conn(&self.db(), playlist_id)?;
        Ok(())
    }

    pub fn list_tracks(&self, playlist_id: i64) -> Result<Vec<PlaylistTrack>> {
        let conn = self.db();
        let mut stmt = conn.prepare(
            "SELECT * FROM playlist_tracks WHERE playlistId = ? ORDER BY sourcePosition, timestamp, id",
        )?;
        let rows = stmt
            .query_map(params![playlist_id], map_playlist_track)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn count_tracks(&self, playlist_id: i64) -> Result<i64> {
        let count: i64 = self.db().query_row(
            "SELECT COUNT(*) FROM playlist_tracks WHERE playlistId = ?",
            params![playlist_id],
            |r| r.get(0),
        )?;
        Ok(count)
    }

    pub fn is_track_in_playlist(&self, playlist_id: i64, video_id: &str) -> Result<bool> {
        Ok(is_track_in_playlist_conn(
            &self.db(),
            playlist_id,
            video_id,
        )?)
    }

    pub fn add_track(&self, playlist_id: i64, track: &TrackInput) -> Result<i64> {
        self.add_track_with_options(playlist_id, track, false)
    }

    pub fn add_track_with_options(
        &self,
        playlist_id: i64,
        track: &TrackInput,
        silent: bool,
    ) -> Result<i64> {
        Ok(add_track_conn(&self.db(), playlist_id, track, silent)?)
    }

    pub fn add_tracks(&self, playlist_id: i64, tracks: &[TrackInput]) -> Result<usize> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let mut added = 0usize;
        for (index, track) in tracks.iter().enumerate() {
            let changes = tx.execute(
                "INSERT OR IGNORE INTO playlist_tracks
                  (playlistId, videoId, title, artist, thumbnailUrl, timestamp, occurrence, sourcePosition, durationSec)
                 VALUES (?, ?, ?, ?, ?, ?, 0, ?, ?)",
                params![
                    playlist_id,
                    track.video_id,
                    track.title,
                    track.artist,
                    track.thumbnail_url,
                    now_ms(),
                    index as i64,
                    track.duration_sec,
                ],
            )?;
            if changes > 0 {
                added += 1;
            }
        }
        update_track_count_conn(&tx, playlist_id)?;
        tx.commit()?;
        Ok(added)
    }

    pub fn remove_track(
        &self,
        playlist_id: i64,
        video_id: &str,
        occurrence_id: Option<i64>,
    ) -> Result<()> {
        let conn = self.db();
        match occurrence_id {
            Some(id) => {
                conn.execute("DELETE FROM playlist_tracks WHERE id = ?", params![id])?;
            }
            None => {
                conn.execute(
                    "DELETE FROM playlist_tracks WHERE id = (SELECT id FROM playlist_tracks WHERE playlistId = ? AND videoId = ?
                     ORDER BY sourcePosition, timestamp, id LIMIT 1)",
                    params![playlist_id, video_id],
                )?;
            }
        }
        update_track_count_conn(&conn, playlist_id)?;
        Ok(())
    }

    pub fn remove_track_by_id(&self, track_id: i64) -> Result<()> {
        let conn = self.db();
        let playlist_id: Option<i64> = conn
            .query_row(
                "SELECT playlistId FROM playlist_tracks WHERE id = ?",
                params![track_id],
                |r| r.get(0),
            )
            .optional()?;
        conn.execute(
            "DELETE FROM playlist_tracks WHERE id = ?",
            params![track_id],
        )?;
        if let Some(id) = playlist_id {
            update_track_count_conn(&conn, id)?;
        }
        Ok(())
    }

    pub fn clear_tracks(&self, playlist_id: i64) -> Result<()> {
        let conn = self.db();
        conn.execute(
            "DELETE FROM playlist_tracks WHERE playlistId = ?",
            params![playlist_id],
        )?;
        update_track_count_conn(&conn, playlist_id)?;
        Ok(())
    }

    pub fn liked_video_ids(&self) -> Result<Vec<String>> {
        let conn = self.db();
        let mut stmt = conn.prepare(
            "SELECT videoId FROM playlist_tracks WHERE playlistId = (SELECT id FROM playlists WHERE isLikedSongs = 1 LIMIT 1)",
        )?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn is_liked(&self, video_id: &str) -> Result<bool> {
        let conn = self.db();
        let row: Option<i64> = conn
            .query_row(
                "SELECT 1 FROM playlist_tracks WHERE videoId = ? AND playlistId = (SELECT id FROM playlists WHERE isLikedSongs = 1 LIMIT 1) LIMIT 1",
                params![video_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(row.is_some())
    }

    pub fn set_liked(
        &self,
        video_id: &str,
        title: &str,
        artist: &str,
        thumbnail_url: Option<&str>,
        liked: bool,
    ) -> Result<bool> {
        let conn = self.db();
        let liked_id = ensure_liked_songs_conn(&conn)?;
        if liked {
            if !is_track_in_playlist_conn(&conn, liked_id, video_id)? {
                add_track_conn(
                    &conn,
                    liked_id,
                    &TrackInput {
                        video_id: video_id.to_string(),
                        title: title.to_string(),
                        artist: artist.to_string(),
                        thumbnail_url: thumbnail_url.unwrap_or("").to_string(),
                        ..Default::default()
                    },
                    false,
                )?;
            }
            Ok(true)
        } else {
            conn.execute(
                "DELETE FROM playlist_tracks WHERE playlistId = ? AND videoId = ?",
                params![liked_id, video_id],
            )?;
            update_track_count_conn(&conn, liked_id)?;
            Ok(false)
        }
    }

    pub fn move_track(&self, playlist_id: i64, track_id: i64, delta: i32) -> Result<bool> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        let mut stmt = tx.prepare(
            "SELECT id FROM playlist_tracks WHERE playlistId = ? ORDER BY sourcePosition, timestamp, id",
        )?;
        let ids = stmt
            .query_map(params![playlist_id], |r| r.get::<_, i64>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        let Some(pos) = ids.iter().position(|id| *id == track_id) else {
            return Ok(false);
        };
        let target = pos as i32 + delta;
        if target < 0 || target >= ids.len() as i32 {
            return Ok(false);
        }
        let mut order = ids;
        let item = order.remove(pos);
        order.insert(target as usize, item);
        for (index, id) in order.iter().enumerate() {
            tx.execute(
                "UPDATE playlist_tracks SET sourcePosition = ? WHERE id = ?",
                params![index as i64, id],
            )?;
        }
        tx.commit()?;
        Ok(true)
    }

    pub fn reorder_playlist_tracks(
        &self,
        playlist_id: i64,
        ordered_track_ids: &[i64],
    ) -> Result<()> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        for (index, id) in ordered_track_ids.iter().enumerate() {
            tx.execute(
                "UPDATE playlist_tracks SET sourcePosition = ? WHERE id = ? AND playlistId = ?",
                params![index as i64, id, playlist_id],
            )?;
        }
        tx.commit()?;
        Ok(())
    }

    // ── Local tracks / folders ────────────────────────────────────────────

    pub fn list_local_tracks(&self) -> Result<Vec<LocalTrack>> {
        let conn = self.db();
        let mut stmt =
            conn.prepare("SELECT * FROM local_tracks ORDER BY artist, album, trackNo, title")?;
        let rows = stmt
            .query_map([], map_local_track)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn get_local_track(&self, id: &str) -> Result<Option<LocalTrack>> {
        Ok(self
            .db()
            .query_row(
                "SELECT * FROM local_tracks WHERE id = ? LIMIT 1",
                params![id],
                map_local_track,
            )
            .optional()?)
    }

    pub fn get_local_track_by_path(&self, path: &str) -> Result<Option<LocalTrack>> {
        Ok(self
            .db()
            .query_row(
                "SELECT * FROM local_tracks WHERE path = ? LIMIT 1",
                params![path],
                map_local_track,
            )
            .optional()?)
    }

    pub fn upsert_local_track(&self, t: &LocalTrack) -> Result<()> {
        self.db().execute(
            "INSERT INTO local_tracks (id, path, title, artist, album, albumArtist, durationSec, trackNo, discNo, year, genre, artworkPath, fileSize, mtimeMs, addedAt)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(id) DO UPDATE SET
               path = excluded.path, title = excluded.title, artist = excluded.artist, album = excluded.album,
               albumArtist = excluded.albumArtist, durationSec = excluded.durationSec, trackNo = excluded.trackNo,
               discNo = excluded.discNo, year = excluded.year, genre = excluded.genre, artworkPath = excluded.artworkPath,
               fileSize = excluded.fileSize, mtimeMs = excluded.mtimeMs",
            params![
                t.id,
                t.path,
                t.title,
                t.artist,
                t.album,
                t.album_artist,
                t.duration_sec,
                t.track_no,
                t.disc_no,
                t.year,
                t.genre,
                t.artwork_path,
                t.file_size,
                t.mtime_ms,
                if t.added_at == 0 { now_ms() } else { t.added_at },
            ],
        )?;
        Ok(())
    }

    pub fn delete_local_tracks_not_under(&self, folders: &[String]) -> Result<usize> {
        let conn = self.db();
        if folders.is_empty() {
            return Ok(conn.execute("DELETE FROM local_tracks", [])?);
        }
        let mut stmt = conn.prepare("SELECT path FROM local_tracks")?;
        let paths = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(stmt);
        let norm = |p: &str| {
            p.to_lowercase()
                .replace('\\', "/")
                .trim_end_matches('/')
                .to_string()
        };
        let roots: Vec<String> = folders.iter().map(|f| norm(f)).collect();
        let mut removed = 0usize;
        for path in paths {
            let p = norm(&path);
            let keep = roots
                .iter()
                .any(|root| p == *root || p.starts_with(&format!("{root}/")));
            if !keep {
                removed +=
                    conn.execute("DELETE FROM local_tracks WHERE path = ?", params![path])?;
            }
        }
        Ok(removed)
    }

    pub fn list_local_folders(&self) -> Result<Vec<LocalFolder>> {
        let conn = self.db();
        let mut stmt =
            conn.prepare("SELECT path, addedAt, lastScanAt FROM local_folders ORDER BY addedAt")?;
        let rows = stmt
            .query_map([], |row| {
                Ok(LocalFolder {
                    path: row.get(0)?,
                    added_at: row.get(1)?,
                    last_scan_at: row.get(2)?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn add_local_folder(&self, path: &str) -> Result<()> {
        self.db().execute(
            "INSERT OR IGNORE INTO local_folders (path, addedAt, lastScanAt) VALUES (?, ?, NULL)",
            params![path, now_ms()],
        )?;
        Ok(())
    }

    pub fn remove_local_folder(&self, path: &str) -> Result<()> {
        self.db()
            .execute("DELETE FROM local_folders WHERE path = ?", params![path])?;
        Ok(())
    }

    pub fn mark_folder_scanned(&self, path: &str) -> Result<()> {
        self.db().execute(
            "UPDATE local_folders SET lastScanAt = ? WHERE path = ?",
            params![now_ms(), path],
        )?;
        Ok(())
    }

    // ── Downloads ──────────────────────────────────────────────────────────

    pub fn list_downloads(&self) -> Result<Vec<DownloadRecord>> {
        let conn = self.db();
        let mut stmt = conn.prepare("SELECT * FROM downloads ORDER BY addedAt DESC")?;
        let rows = stmt
            .query_map([], map_download)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn get_download(&self, video_id: &str) -> Result<Option<DownloadRecord>> {
        Ok(self
            .db()
            .query_row(
                "SELECT * FROM downloads WHERE videoId = ? LIMIT 1",
                params![video_id],
                map_download,
            )
            .optional()?)
    }

    pub fn upsert_download(&self, d: &DownloadRecord) -> Result<()> {
        self.db().execute(
            "INSERT INTO downloads (videoId, title, artist, thumbnailUrl, localArtworkPath, localFilePath, progress, status, addedAt)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(videoId) DO UPDATE SET
               title = excluded.title, artist = excluded.artist, thumbnailUrl = excluded.thumbnailUrl,
               localArtworkPath = excluded.localArtworkPath, localFilePath = excluded.localFilePath,
               progress = excluded.progress, status = excluded.status",
            params![
                d.video_id,
                d.title,
                d.artist,
                d.thumbnail_url,
                d.local_artwork_path,
                d.local_file_path,
                d.progress,
                d.status.as_str(),
                if d.added_at == 0 { now_ms() } else { d.added_at },
            ],
        )?;
        Ok(())
    }

    pub fn update_download_progress(
        &self,
        video_id: &str,
        progress: f64,
        status: DownloadStatus,
    ) -> Result<()> {
        self.db().execute(
            "UPDATE downloads SET progress = ?, status = ? WHERE videoId = ?",
            params![progress, status.as_str(), video_id],
        )?;
        Ok(())
    }

    pub fn mark_download_completed(
        &self,
        video_id: &str,
        local_file_path: &str,
        local_artwork_path: Option<&str>,
        title: Option<&str>,
        artist: Option<&str>,
        thumbnail_url: Option<&str>,
    ) -> Result<()> {
        self.db().execute(
            "UPDATE downloads SET localFilePath = ?, localArtworkPath = ?, status = 'COMPLETED', progress = 1.0,
               title = COALESCE(?, title), artist = COALESCE(?, artist),
               thumbnailUrl = COALESCE(NULLIF(?, ''), thumbnailUrl)
             WHERE videoId = ?",
            params![
                local_file_path,
                local_artwork_path,
                title,
                artist,
                thumbnail_url.unwrap_or(""),
                video_id
            ],
        )?;
        Ok(())
    }

    pub fn mark_download_failed(&self, video_id: &str) -> Result<()> {
        self.db().execute(
            "UPDATE downloads SET status = 'FAILED', progress = 0 WHERE videoId = ?",
            params![video_id],
        )?;
        Ok(())
    }

    pub fn delete_download(&self, video_id: &str) -> Result<()> {
        self.db()
            .execute("DELETE FROM downloads WHERE videoId = ?", params![video_id])?;
        Ok(())
    }

    pub fn completed_download_file(&self, video_id: &str) -> Result<Option<PathBuf>> {
        let path: Option<String> = self
            .db()
            .query_row(
                "SELECT localFilePath FROM downloads WHERE videoId = ? AND status = 'COMPLETED' AND localFilePath IS NOT NULL LIMIT 1",
                params![video_id],
                |r| r.get(0),
            )
            .optional()?;
        Ok(path.map(PathBuf::from))
    }

    // ── History / search history ──────────────────────────────────────────

    pub fn list_history(&self, limit: u32) -> Result<Vec<HistoryRecord>> {
        let conn = self.db();
        let mut stmt = conn.prepare("SELECT * FROM history ORDER BY timestampMs DESC LIMIT ?")?;
        let rows = stmt
            .query_map(params![limit], map_history)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn record_play(&self, entry: &HistoryRecord) -> Result<()> {
        let conn = self.db();
        let existing: Option<i64> = conn
            .query_row(
                "SELECT playCount FROM history WHERE videoId = ?",
                params![entry.video_id],
                |r| r.get(0),
            )
            .optional()?;
        let play_count = match existing {
            Some(c) => c + 1,
            None => entry.play_count.max(1),
        };
        conn.execute(
            "INSERT INTO history (videoId, title, uploader, thumbnailUrl, timestampMs, timestampStr, playCount, lastSource)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(videoId) DO UPDATE SET title = excluded.title, uploader = excluded.uploader,
               thumbnailUrl = excluded.thumbnailUrl, timestampMs = excluded.timestampMs,
               timestampStr = excluded.timestampStr, playCount = excluded.playCount, lastSource = excluded.lastSource",
            params![
                entry.video_id,
                entry.title,
                entry.uploader,
                entry.thumbnail_url,
                entry.timestamp_ms,
                entry.timestamp_str,
                play_count,
                entry.last_source,
            ],
        )?;
        Ok(())
    }

    /// Inserts or replaces a history entry without incrementing `playCount` (used by backup import).
    pub fn upsert_history(&self, entry: &HistoryRecord) -> Result<()> {
        self.db().execute(
            "INSERT INTO history (videoId, title, uploader, thumbnailUrl, timestampMs, timestampStr, playCount, lastSource)
             VALUES (?, ?, ?, ?, ?, ?, ?, ?)
             ON CONFLICT(videoId) DO UPDATE SET title = excluded.title, uploader = excluded.uploader,
               thumbnailUrl = excluded.thumbnailUrl, timestampMs = excluded.timestampMs,
               timestampStr = excluded.timestampStr, playCount = excluded.playCount, lastSource = excluded.lastSource",
            params![
                entry.video_id,
                entry.title,
                entry.uploader,
                entry.thumbnail_url,
                entry.timestamp_ms,
                entry.timestamp_str,
                entry.play_count,
                entry.last_source,
            ],
        )?;
        Ok(())
    }

    pub fn clear_history(&self) -> Result<()> {
        self.db().execute("DELETE FROM history", [])?;
        Ok(())
    }

    pub fn list_search_history(&self, limit: u32) -> Result<Vec<SearchHistoryRecord>> {
        let conn = self.db();
        let mut stmt =
            conn.prepare("SELECT * FROM search_history ORDER BY timestampMs DESC LIMIT ?")?;
        let rows = stmt
            .query_map(params![limit], map_search_history)?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }

    pub fn add_search_history(&self, entry: &SearchHistoryRecord) -> Result<()> {
        self.db().execute(
            "INSERT INTO search_history (videoId, title, uploader, thumbnailUrl, timestampMs) VALUES (?, ?, ?, ?, ?)
             ON CONFLICT(videoId) DO UPDATE SET title = excluded.title, uploader = excluded.uploader,
               thumbnailUrl = excluded.thumbnailUrl, timestampMs = excluded.timestampMs",
            params![
                entry.video_id,
                entry.title,
                entry.uploader,
                entry.thumbnail_url,
                entry.timestamp_ms,
            ],
        )?;
        Ok(())
    }

    pub fn remove_search_history(&self, video_id: &str) -> Result<()> {
        self.db().execute(
            "DELETE FROM search_history WHERE videoId = ?",
            params![video_id],
        )?;
        Ok(())
    }

    pub fn clear_search_history(&self) -> Result<()> {
        self.db().execute("DELETE FROM search_history", [])?;
        Ok(())
    }

    // ── Cache tables ──────────────────────────────────────────────────────

    pub fn lyrics_cache_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row(
                "SELECT payload FROM lyrics_cache WHERE key = ?",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn lyrics_cache_set(&self, key: &str, source: &str, payload: &str) -> Result<()> {
        self.db().execute(
            "INSERT INTO lyrics_cache (key, source, payload, updatedAt) VALUES (?, ?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET source = excluded.source, payload = excluded.payload, updatedAt = excluded.updatedAt",
            params![key, source, payload, now_ms()],
        )?;
        Ok(())
    }

    pub fn lyrics_cache_delete(&self, key: &str) -> Result<()> {
        self.db()
            .execute("DELETE FROM lyrics_cache WHERE key = ?", params![key])?;
        Ok(())
    }

    pub fn stream_cache_get(&self, key: &str) -> Result<Option<String>> {
        Ok(self
            .db()
            .query_row(
                "SELECT payload FROM stream_cache WHERE key = ?",
                params![key],
                |r| r.get(0),
            )
            .optional()?)
    }

    pub fn stream_cache_set(&self, key: &str, payload: &str) -> Result<()> {
        self.db().execute(
            "INSERT INTO stream_cache (key, payload, updatedAt) VALUES (?, ?, ?)
             ON CONFLICT(key) DO UPDATE SET payload = excluded.payload, updatedAt = excluded.updatedAt",
            params![key, payload, now_ms()],
        )?;
        Ok(())
    }

    pub fn stream_cache_delete(&self, key: &str) -> Result<()> {
        self.db()
            .execute("DELETE FROM stream_cache WHERE key = ?", params![key])?;
        Ok(())
    }

    // ── Home shelves ──────────────────────────────────────────────────────

    pub fn replace_home_shelves(&self, shelves: &[HomeShelf]) -> Result<()> {
        let mut conn = self.db();
        let tx = conn.transaction()?;
        tx.execute("DELETE FROM home_shelves", [])?;
        tx.execute("DELETE FROM home_tracks", [])?;
        for (s_idx, shelf) in shelves.iter().enumerate() {
            tx.execute(
                "INSERT INTO home_shelves (id, title, subtitle, displayOrder) VALUES (?, ?, ?, ?)",
                params![shelf.id, shelf.title, shelf.subtitle, s_idx as i64],
            )?;
            for (t_idx, track) in shelf.tracks.iter().enumerate() {
                tx.execute(
                    "INSERT OR REPLACE INTO home_tracks (videoId, shelfId, title, artist, thumbnailUrl, durationSeconds, isOfficial, type, browseId, displayOrder)
                     VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
                    params![
                        track.video_id,
                        shelf.id,
                        track.title,
                        track.artist,
                        track.thumbnail_url,
                        track.duration_seconds,
                        if track.is_official { 1 } else { 0 },
                        track.track_type,
                        track.browse_id,
                        t_idx as i64,
                    ],
                )?;
            }
        }
        tx.commit()?;
        Ok(())
    }

    pub fn load_home_shelves(&self) -> Result<Vec<HomeShelf>> {
        let conn = self.db();
        let mut shelf_stmt = conn.prepare(
            "SELECT id, title, subtitle, displayOrder FROM home_shelves ORDER BY displayOrder",
        )?;
        let shelves = shelf_stmt
            .query_map([], |row| {
                Ok((
                    row.get::<_, String>(0)?,
                    row.get::<_, String>(1)?,
                    row.get::<_, String>(2)?,
                    row.get::<_, i64>(3)?,
                ))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        drop(shelf_stmt);
        let mut track_stmt = conn.prepare("SELECT * FROM home_tracks ORDER BY displayOrder")?;
        let tracks = track_stmt
            .query_map([], |row| {
                Ok(HomeTrack {
                    video_id: row.get("videoId")?,
                    shelf_id: row.get("shelfId")?,
                    title: row.get("title")?,
                    artist: row.get("artist")?,
                    thumbnail_url: row.get("thumbnailUrl")?,
                    duration_seconds: row.get("durationSeconds")?,
                    is_official: row.get::<_, i64>("isOfficial")? == 1,
                    track_type: row.get("type")?,
                    browse_id: row.get("browseId")?,
                    display_order: row.get("displayOrder")?,
                })
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(shelves
            .into_iter()
            .map(|(id, title, subtitle, display_order)| HomeShelf {
                tracks: tracks
                    .iter()
                    .filter(|t| t.shelf_id == id)
                    .cloned()
                    .collect(),
                id,
                title,
                subtitle,
                display_order,
            })
            .collect())
    }

    // ── Stats ─────────────────────────────────────────────────────────────

    pub fn db_stats(&self) -> Result<DbStats> {
        let conn = self.db();
        let count = |table: &str| -> Result<i64> {
            Ok(conn.query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0))?)
        };
        Ok(DbStats {
            playlists: count("playlists")?,
            playlist_tracks: count("playlist_tracks")?,
            downloads: count("downloads")?,
            history: count("history")?,
            search_history: count("search_history")?,
            local_tracks: count("local_tracks")?,
            home_shelves: count("home_shelves")?,
            lyrics_cache: count("lyrics_cache")?,
        })
    }

    pub fn schema_version(&self) -> Result<i64> {
        let v: i64 = self
            .db()
            .query_row("PRAGMA user_version", [], |r| r.get(0))?;
        Ok(v)
    }

    pub fn table_names(&self) -> Result<Vec<String>> {
        let conn = self.db();
        let mut stmt = conn.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?;
        let rows = stmt
            .query_map([], |r| r.get::<_, String>(0))?
            .collect::<rusqlite::Result<Vec<_>>>()?;
        Ok(rows)
    }
}

pub fn require_playlist(library: &Library, id: i64) -> Result<Playlist> {
    library
        .get_playlist(id)?
        .ok_or_else(|| anyhow!("Playlist {id} not found"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use obsidian_core::{HomeShelf, HomeTrack};

    #[test]
    fn schema_creates_all_android_and_desktop_tables_at_version_1() {
        let library = Library::open_in_memory().unwrap();
        let tables = library.table_names().unwrap();
        for expected in [
            "playlists",
            "playlist_tracks",
            "tracks",
            "playlist_track_cross_ref",
            "downloads",
            "history",
            "search_history",
            "home_shelves",
            "home_tracks",
            "local_tracks",
            "local_folders",
            "lyrics_cache",
            "stream_cache",
        ] {
            assert!(
                tables.contains(&expected.to_string()),
                "missing table {expected}"
            );
        }
        assert_eq!(library.schema_version().unwrap(), 1);
    }

    #[test]
    fn playlist_crud_add_remove_and_liked_songs() {
        let library = Library::open_in_memory().unwrap();
        let liked = library.ensure_liked_songs().unwrap();
        assert_eq!(library.ensure_liked_songs().unwrap(), liked);
        let liked_pl = library.get_liked_songs_playlist().unwrap().unwrap();
        assert_eq!(liked_pl.name, "Liked Songs");
        assert!(liked_pl.is_liked_songs);

        let id = library.create_playlist("Road Trip").unwrap();
        let t1 = TrackInput {
            video_id: "v1".into(),
            title: "One".into(),
            artist: "A".into(),
            thumbnail_url: "thumb".into(),
            duration_sec: Some(123.0),
            ..Default::default()
        };
        let t2 = TrackInput {
            video_id: "v2".into(),
            title: "Two".into(),
            artist: "B".into(),
            ..Default::default()
        };
        assert!(library.add_track(id, &t1).unwrap() > 0);
        // duplicate add without silent returns -1 and does not insert
        assert_eq!(library.add_track(id, &t1).unwrap(), -1);
        assert!(library.add_track(id, &t2).unwrap() > 0);
        assert_eq!(library.count_tracks(id).unwrap(), 2);
        let tracks = library.list_tracks(id).unwrap();
        assert_eq!(tracks[0].video_id, "v1");
        assert_eq!(tracks[0].duration_sec, Some(123.0));
        assert_eq!(library.get_playlist(id).unwrap().unwrap().track_count, 2);

        // add_tracks skips duplicates and reports inserted count
        let added = library
            .add_tracks(
                id,
                &[
                    t2.clone(),
                    TrackInput {
                        video_id: "v3".into(),
                        title: "Three".into(),
                        artist: "C".into(),
                        ..Default::default()
                    },
                ],
            )
            .unwrap();
        assert_eq!(added, 1);
        assert_eq!(library.count_tracks(id).unwrap(), 3);

        let tracks_before = library.list_tracks(id).unwrap();
        let second = tracks_before[1].clone();
        assert!(library.move_track(id, second.id, -1).unwrap());
        assert_eq!(
            library.list_tracks(id).unwrap()[0].video_id,
            second.video_id
        );
        assert!(!library.move_track(id, second.id, -5).unwrap());

        library.rename_playlist(id, "Renamed").unwrap();
        assert_eq!(library.get_playlist(id).unwrap().unwrap().name, "Renamed");

        library.remove_track(id, "v2", None).unwrap();
        assert_eq!(library.count_tracks(id).unwrap(), 2);
        library.clear_tracks(id).unwrap();
        assert_eq!(library.count_tracks(id).unwrap(), 0);
        library.delete_playlist(id).unwrap();
        assert!(library.get_playlist(id).unwrap().is_none());

        assert!(library
            .set_liked("v1", "One", "A", Some("thumb"), true)
            .unwrap());
        assert!(library.is_liked("v1").unwrap());
        assert_eq!(library.liked_video_ids().unwrap(), vec!["v1".to_string()]);
        assert!(!library.set_liked("v1", "One", "A", None, false).unwrap());
        assert!(!library.is_liked("v1").unwrap());
    }

    #[test]
    fn downloads_lifecycle_and_offline_lookup() {
        let library = Library::open_in_memory().unwrap();
        let record = DownloadRecord {
            video_id: "v1".into(),
            title: "Song".into(),
            artist: "Artist".into(),
            thumbnail_url: "t".into(),
            local_artwork_path: None,
            local_file_path: None,
            progress: 0.0,
            status: DownloadStatus::Pending,
            added_at: 1,
        };
        library.upsert_download(&record).unwrap();
        library
            .update_download_progress("v1", 0.5, DownloadStatus::Downloading)
            .unwrap();
        assert_eq!(library.get_download("v1").unwrap().unwrap().progress, 0.5);
        assert!(library.completed_download_file("v1").unwrap().is_none());
        library
            .mark_download_completed(
                "v1",
                "/music/Song - Artist.flac",
                Some("/cache/art.jpg"),
                Some("Song2"),
                Some("Artist2"),
                Some("thumb"),
            )
            .unwrap();
        let done = library.get_download("v1").unwrap().unwrap();
        assert_eq!(done.status, DownloadStatus::Completed);
        assert_eq!(done.progress, 1.0);
        assert_eq!(done.title, "Song2");
        assert_eq!(
            library.completed_download_file("v1").unwrap(),
            Some(PathBuf::from("/music/Song - Artist.flac"))
        );
        library.mark_download_failed("v1").unwrap();
        assert_eq!(
            library.get_download("v1").unwrap().unwrap().status,
            DownloadStatus::Failed
        );
        assert!(library.completed_download_file("v1").unwrap().is_none());
        library.delete_download("v1").unwrap();
        assert!(library.get_download("v1").unwrap().is_none());
    }

    #[test]
    fn history_record_play_increments_existing_count() {
        let library = Library::open_in_memory().unwrap();
        let base = HistoryRecord {
            video_id: "v1".into(),
            title: "One".into(),
            uploader: "U".into(),
            thumbnail_url: "".into(),
            timestamp_ms: 1000,
            timestamp_str: "t".into(),
            play_count: 1,
            last_source: "search".into(),
        };
        library.record_play(&base).unwrap();
        library.record_play(&base).unwrap();
        let history = library.list_history(10).unwrap();
        assert_eq!(history.len(), 1);
        assert_eq!(history[0].play_count, 2);
        library.clear_history().unwrap();
        assert!(library.list_history(10).unwrap().is_empty());
    }

    #[test]
    fn search_history_and_caches_round_trip() {
        let library = Library::open_in_memory().unwrap();
        library
            .add_search_history(&SearchHistoryRecord {
                video_id: "s1".into(),
                title: "Query".into(),
                uploader: "U".into(),
                thumbnail_url: "".into(),
                timestamp_ms: 10,
            })
            .unwrap();
        assert_eq!(library.list_search_history(5).unwrap()[0].video_id, "s1");
        library.remove_search_history("s1").unwrap();
        assert!(library.list_search_history(5).unwrap().is_empty());
        library.clear_search_history().unwrap();

        library.lyrics_cache_set("k", "LRCLIB", "payload").unwrap();
        assert_eq!(
            library.lyrics_cache_get("k").unwrap().as_deref(),
            Some("payload")
        );
        library.lyrics_cache_delete("k").unwrap();
        assert!(library.lyrics_cache_get("k").unwrap().is_none());

        library
            .stream_cache_set("sk", "{\"url\":\"http://x\"}")
            .unwrap();
        assert_eq!(
            library.stream_cache_get("sk").unwrap().as_deref(),
            Some("{\"url\":\"http://x\"}")
        );
        library.stream_cache_delete("sk").unwrap();
        assert!(library.stream_cache_get("sk").unwrap().is_none());
    }

    #[test]
    fn home_shelves_and_stats_round_trip() {
        let library = Library::open_in_memory().unwrap();
        let shelves = vec![HomeShelf {
            id: "s1".into(),
            title: "Shelf".into(),
            subtitle: "Sub".into(),
            display_order: 0,
            tracks: vec![HomeTrack {
                video_id: "v1".into(),
                shelf_id: "s1".into(),
                title: "T".into(),
                artist: "A".into(),
                thumbnail_url: "".into(),
                duration_seconds: 60,
                is_official: false,
                track_type: "song".into(),
                browse_id: None,
                display_order: 0,
            }],
        }];
        library.replace_home_shelves(&shelves).unwrap();
        let loaded = library.load_home_shelves().unwrap();
        assert_eq!(loaded.len(), 1);
        assert_eq!(loaded[0].tracks.len(), 1);
        assert_eq!(loaded[0].tracks[0].video_id, "v1");
        let stats = library.db_stats().unwrap();
        assert_eq!(stats.home_shelves, 1);
        assert_eq!(stats.playlists, 0);
        library.replace_home_shelves(&[]).unwrap();
        assert!(library.load_home_shelves().unwrap().is_empty());
    }

    #[test]
    fn local_tracks_and_folders_cleanup() {
        let library = Library::open_in_memory().unwrap();
        library.add_local_folder("/music/a").unwrap();
        library.add_local_folder("/music/a").unwrap();
        assert_eq!(library.list_local_folders().unwrap().len(), 1);
        let t = LocalTrack {
            id: "local:1".into(),
            path: "/music/a/one.mp3".into(),
            title: "One".into(),
            artist: "A".into(),
            album: None,
            album_artist: None,
            duration_sec: Some(10.0),
            track_no: None,
            disc_no: None,
            year: None,
            genre: None,
            artwork_path: None,
            file_size: 1,
            mtime_ms: 1,
            added_at: 1,
        };
        library.upsert_local_track(&t).unwrap();
        assert_eq!(library.list_local_tracks().unwrap().len(), 1);
        assert_eq!(
            library
                .delete_local_tracks_not_under(&["/music/a".into()])
                .unwrap(),
            0
        );
        assert_eq!(
            library
                .delete_local_tracks_not_under(&["/other".into()])
                .unwrap(),
            1
        );
        library.mark_folder_scanned("/music/a").unwrap();
        assert!(library.list_local_folders().unwrap()[0]
            .last_scan_at
            .is_some());
        library.remove_local_folder("/music/a").unwrap();
        assert!(library.list_local_folders().unwrap().is_empty());
    }
}
