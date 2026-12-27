use crate::db::{now_ms, Library, TrackInput};
use obsidian_core::{HistoryRecord, SearchHistoryRecord};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

/// Port of Android `AppDataBackupManager.kt` (JSON schema version 1).
pub const BACKUP_VERSION: i64 = 1;

#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupImportSummary {
    pub history: usize,
    pub search_history: usize,
    pub playlists: usize,
    pub tracks: usize,
    pub home_shelves: usize,
}

#[derive(Debug, thiserror::Error, PartialEq)]
pub enum BackupError {
    #[error("That file is not valid JSON")]
    InvalidJson,
    #[error("That JSON is not an Obsidian backup file")]
    NotBackupObject,
    #[error("That JSON does not look like an Obsidian backup (no history, playlists, searchHistory or homeShelves)")]
    MissingSections,
    #[error("Backup I/O error: {0}")]
    Io(String),
}

pub fn is_local_video_id(video_id: &str) -> bool {
    video_id.starts_with("content:")
        || video_id.starts_with("file:")
        || video_id.starts_with('/')
        || video_id.starts_with("local:")
}

pub fn export_backup_value(library: &Library) -> anyhow::Result<Value> {
    let history: Vec<Value> = library
        .list_history(1_000_000)?
        .into_iter()
        .map(|h| {
            json!({
                "videoId": h.video_id,
                "title": h.title,
                "uploader": h.uploader,
                "thumbnailUrl": h.thumbnail_url,
                "timestampMs": h.timestamp_ms,
                "timestampStr": h.timestamp_str,
                "playCount": h.play_count,
                "lastSource": h.last_source,
            })
        })
        .collect();
    let search_history: Vec<Value> = library
        .list_search_history(1_000_000)?
        .into_iter()
        .map(|s| {
            json!({
                "videoId": s.video_id,
                "title": s.title,
                "uploader": s.uploader,
                "thumbnailUrl": s.thumbnail_url,
                "timestampMs": s.timestamp_ms,
            })
        })
        .collect();
    let shelves = library.load_home_shelves()?;
    let home_shelves: Vec<Value> = shelves
        .iter()
        .enumerate()
        .map(|(i, s)| {
            json!({
                "id": s.id,
                "title": s.title,
                "displayOrder": i,
            })
        })
        .collect();
    let mut home_tracks: Vec<Value> = Vec::new();
    for shelf in &shelves {
        for (i, t) in shelf.tracks.iter().enumerate() {
            home_tracks.push(json!({
                "videoId": t.video_id,
                "shelfId": shelf.id,
                "title": t.title,
                "artist": t.artist,
                "thumbnailUrl": t.thumbnail_url,
                "durationSeconds": t.duration_seconds,
                "isOfficial": t.is_official,
                "type": t.track_type,
                "displayOrder": i,
            }));
        }
    }
    let mut playlists: Vec<Value> = Vec::new();
    for p in library.list_playlists()? {
        let tracks: Vec<Value> = library
            .list_tracks(p.id)?
            .into_iter()
            .filter(|t| !is_local_video_id(&t.video_id))
            .map(|t| {
                json!({
                    "videoId": t.video_id,
                    "title": t.title,
                    "artist": t.artist,
                    "thumbnailUrl": t.thumbnail_url,
                    "timestamp": t.timestamp,
                    "occurrence": t.occurrence,
                    "recordingLanguage": t.recording_language,
                    "sourcePosition": t.source_position,
                })
            })
            .collect();
        playlists.push(json!({
            "name": p.name,
            "isLikedSongs": p.is_liked_songs,
            "spotifyPlaylistId": p.spotify_playlist_id,
            "coverArtUrl": p.cover_art_url,
            "customCoverUri": p.custom_cover_uri,
            "tracks": tracks,
        }));
    }
    Ok(json!({
        "version": BACKUP_VERSION,
        "exportedAt": now_ms(),
        "appName": "Obsidian",
        "history": history,
        "searchHistory": search_history,
        "homeShelves": home_shelves,
        "homeTracks": home_tracks,
        "playlists": playlists,
    }))
}

pub fn export_backup_json(library: &Library) -> anyhow::Result<String> {
    let value = export_backup_value(library)?;
    Ok(serde_json::to_string_pretty(&value)?)
}

fn value_to_string(value: Option<&Value>, default: &str) -> String {
    match value {
        None | Some(Value::Null) => default.to_string(),
        Some(Value::String(s)) => s.clone(),
        Some(Value::Bool(b)) => b.to_string(),
        Some(Value::Number(n)) => n.to_string(),
        Some(other) => other.to_string(),
    }
}

fn value_to_i64(value: Option<&Value>, default: i64) -> i64 {
    match value {
        Some(Value::Number(n)) => n
            .as_i64()
            .unwrap_or_else(|| n.as_f64().unwrap_or(0.0) as i64),
        Some(Value::String(s)) => s.parse().unwrap_or(default),
        Some(Value::Bool(b)) => {
            if *b {
                1
            } else {
                0
            }
        }
        _ => default,
    }
}

fn value_to_f64(value: Option<&Value>) -> Option<f64> {
    match value {
        Some(Value::Number(n)) => n.as_f64(),
        _ => None,
    }
}

fn js_truthy(value: Option<&Value>) -> bool {
    match value {
        None | Some(Value::Null) => false,
        Some(Value::Bool(b)) => *b,
        Some(Value::Number(n)) => n.as_f64().map(|v| v != 0.0).unwrap_or(false),
        Some(Value::String(s)) => !s.is_empty(),
        Some(Value::Array(a)) => !a.is_empty(),
        Some(Value::Object(o)) => !o.is_empty(),
    }
}

pub fn import_backup_value(
    library: &Library,
    root: &Value,
) -> Result<BackupImportSummary, BackupError> {
    let Some(obj) = root.as_object() else {
        return Err(BackupError::NotBackupObject);
    };
    if !obj.contains_key("history")
        && !obj.contains_key("playlists")
        && !obj.contains_key("searchHistory")
        && !obj.contains_key("homeShelves")
    {
        return Err(BackupError::MissingSections);
    }
    let mut summary = BackupImportSummary::default();
    let db_err = |e: anyhow::Error| BackupError::Io(e.to_string());

    if let Some(history) = obj.get("history").and_then(|v| v.as_array()) {
        for item in history {
            let Some(item_obj) = item.as_object() else {
                continue;
            };
            let video_id_val = item_obj.get("videoId");
            if !js_truthy(video_id_val) {
                continue;
            }
            let record = HistoryRecord {
                video_id: value_to_string(video_id_val, ""),
                title: value_to_string(item_obj.get("title"), ""),
                uploader: value_to_string(item_obj.get("uploader"), ""),
                thumbnail_url: value_to_string(item_obj.get("thumbnailUrl"), ""),
                timestamp_ms: value_to_i64(item_obj.get("timestampMs"), now_ms()),
                timestamp_str: value_to_string(item_obj.get("timestampStr"), ""),
                play_count: value_to_i64(item_obj.get("playCount"), 1),
                last_source: value_to_string(item_obj.get("lastSource"), "home"),
            };
            library.upsert_history(&record).map_err(db_err)?;
            summary.history += 1;
        }
    }

    if let Some(search_history) = obj.get("searchHistory").and_then(|v| v.as_array()) {
        for item in search_history {
            let Some(item_obj) = item.as_object() else {
                continue;
            };
            let video_id_val = item_obj.get("videoId");
            if !js_truthy(video_id_val) {
                continue;
            }
            let record = SearchHistoryRecord {
                video_id: value_to_string(video_id_val, ""),
                title: value_to_string(item_obj.get("title"), ""),
                uploader: value_to_string(item_obj.get("uploader"), ""),
                thumbnail_url: value_to_string(item_obj.get("thumbnailUrl"), ""),
                timestamp_ms: value_to_i64(item_obj.get("timestampMs"), now_ms()),
            };
            library.add_search_history(&record).map_err(db_err)?;
            summary.search_history += 1;
        }
    }

    if let (Some(shelf_list), Some(track_list)) = (
        obj.get("homeShelves").and_then(|v| v.as_array()),
        obj.get("homeTracks").and_then(|v| v.as_array()),
    ) {
        if !shelf_list.is_empty() {
            let shelves: Vec<obsidian_core::HomeShelf> = shelf_list
                .iter()
                .enumerate()
                .filter_map(|(i, s)| {
                    let s_obj = s.as_object()?;
                    let id = value_to_string(s_obj.get("id"), "");
                    let title = value_to_string(s_obj.get("title"), "");
                    let subtitle = value_to_string(s_obj.get("subtitle"), "");
                    let tracks: Vec<obsidian_core::HomeTrack> = track_list
                        .iter()
                        .filter_map(|t| {
                            let t_obj = t.as_object()?;
                            if value_to_string(t_obj.get("shelfId"), "") != id {
                                return None;
                            }
                            let video_id = t_obj
                                .get("videoId")
                                .filter(|v| js_truthy(Some(v)))
                                .map(|v| value_to_string(Some(v), ""))
                                .or_else(|| {
                                    t_obj
                                        .get("id")
                                        .filter(|v| js_truthy(Some(v)))
                                        .map(|v| value_to_string(Some(v), ""))
                                })
                                .unwrap_or_default();
                            Some(obsidian_core::HomeTrack {
                                video_id,
                                shelf_id: id.clone(),
                                title: value_to_string(t_obj.get("title"), ""),
                                artist: t_obj
                                    .get("artist")
                                    .filter(|v| js_truthy(Some(v)))
                                    .map(|v| value_to_string(Some(v), ""))
                                    .unwrap_or_else(|| value_to_string(t_obj.get("uploader"), "")),
                                thumbnail_url: value_to_string(t_obj.get("thumbnailUrl"), ""),
                                duration_seconds: value_to_i64(t_obj.get("durationSeconds"), 0),
                                is_official: t_obj
                                    .get("isOfficial")
                                    .and_then(|v| v.as_bool())
                                    .unwrap_or(false),
                                track_type: value_to_string(t_obj.get("type"), "SONG"),
                                browse_id: None,
                                display_order: 0,
                            })
                        })
                        .collect();
                    Some(obsidian_core::HomeShelf {
                        id,
                        title,
                        subtitle,
                        display_order: i as i64,
                        tracks,
                    })
                })
                .collect();
            library.replace_home_shelves(&shelves).map_err(db_err)?;
            summary.home_shelves = shelves.len();
        }
    }

    if let Some(playlists) = obj.get("playlists").and_then(|v| v.as_array()) {
        for p in playlists {
            let Some(p_obj) = p.as_object() else { continue };
            let name = value_to_string(p_obj.get("name"), "").trim().to_string();
            if name.is_empty() {
                continue;
            }
            let is_liked_songs = p_obj
                .get("isLikedSongs")
                .and_then(|v| v.as_bool())
                .unwrap_or(false);
            let spotify_id = value_to_string(p_obj.get("spotifyPlaylistId"), "")
                .trim()
                .to_string();
            let spotify_id = if spotify_id.is_empty() {
                None
            } else {
                Some(spotify_id)
            };
            let cover_art_url = value_to_string(p_obj.get("coverArtUrl"), "")
                .trim()
                .to_string();
            let cover_art_url = if cover_art_url.is_empty() {
                None
            } else {
                Some(cover_art_url)
            };
            let custom_cover_uri = value_to_string(p_obj.get("customCoverUri"), "")
                .trim()
                .to_string();
            let custom_cover_uri = if custom_cover_uri.is_empty() {
                None
            } else {
                Some(custom_cover_uri)
            };

            let target_id = if is_liked_songs {
                library.ensure_liked_songs().map_err(db_err)?
            } else {
                let existing =
                    library.list_playlists().map_err(db_err)?.into_iter().find(
                        |x| match &spotify_id {
                            Some(sid) => x.spotify_playlist_id.as_deref() == Some(sid.as_str()),
                            None => x.name.trim().to_lowercase() == name.to_lowercase(),
                        },
                    );
                match existing {
                    Some(existing) => existing.id,
                    None => library
                        .create_playlist_full(
                            &name,
                            false,
                            false,
                            spotify_id.as_deref(),
                            cover_art_url.as_deref(),
                        )
                        .map_err(db_err)?,
                }
            };
            if let Some(uri) = &custom_cover_uri {
                library
                    .update_playlist_custom_cover(target_id, Some(uri))
                    .map_err(db_err)?;
            }
            if let Some(tracks) = p_obj.get("tracks").and_then(|v| v.as_array()) {
                let incoming: Vec<TrackInput> = tracks
                    .iter()
                    .filter_map(|t| {
                        let t_obj = t.as_object()?;
                        let video_id = value_to_string(t_obj.get("videoId"), "");
                        if video_id.trim().is_empty() || is_local_video_id(&video_id) {
                            return None;
                        }
                        Some(TrackInput {
                            video_id,
                            title: value_to_string(t_obj.get("title"), ""),
                            artist: value_to_string(t_obj.get("artist"), ""),
                            thumbnail_url: value_to_string(t_obj.get("thumbnailUrl"), ""),
                            duration_sec: value_to_f64(t_obj.get("durationSec")),
                            occurrence: 0,
                            source_position: None,
                            recording_language: None,
                        })
                    })
                    .collect();
                if !incoming.is_empty() {
                    let added = library.add_tracks(target_id, &incoming).map_err(db_err)?;
                    summary.tracks += incoming.len();
                    if added == 0 {
                        library.update_track_count(target_id).map_err(db_err)?;
                    }
                }
            }
            summary.playlists += 1;
        }
    }

    Ok(summary)
}

pub fn import_backup_json(
    library: &Library,
    json_str: &str,
) -> Result<BackupImportSummary, BackupError> {
    let root: Value = serde_json::from_str(json_str).map_err(|_| BackupError::InvalidJson)?;
    import_backup_value(library, &root)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::db::Library;
    use obsidian_core::{HistoryRecord, HomeShelf, HomeTrack, SearchHistoryRecord};
    use serde_json::json;

    fn seed(library: &Library) -> i64 {
        let liked = library.ensure_liked_songs().unwrap();
        library
            .add_tracks(
                liked,
                &[
                    TrackInput {
                        video_id: "vid1".into(),
                        title: "Song One".into(),
                        artist: "Artist One".into(),
                        thumbnail_url: "https://img/1.jpg".into(),
                        duration_sec: Some(180.0),
                        ..Default::default()
                    },
                    TrackInput {
                        video_id: "/music/local.mp3".into(),
                        title: "Local".into(),
                        artist: "Local Artist".into(),
                        ..Default::default()
                    },
                ],
            )
            .unwrap();
        let playlist_id = library.create_playlist("Road Trip").unwrap();
        library
            .add_tracks(
                playlist_id,
                &[TrackInput {
                    video_id: "vid2".into(),
                    title: "Song Two".into(),
                    artist: "Artist Two".into(),
                    thumbnail_url: "https://img/2.jpg".into(),
                    duration_sec: Some(200.0),
                    ..Default::default()
                }],
            )
            .unwrap();
        library
            .upsert_history(&HistoryRecord {
                video_id: "vid1".into(),
                title: "Song One".into(),
                uploader: "Artist One".into(),
                thumbnail_url: "https://img/1.jpg".into(),
                timestamp_ms: 1_700_000_000_000,
                timestamp_str: "2023-11-14".into(),
                play_count: 3,
                last_source: "playlist".into(),
            })
            .unwrap();
        library
            .add_search_history(&SearchHistoryRecord {
                video_id: "vid2".into(),
                title: "Song Two".into(),
                uploader: "Artist Two".into(),
                thumbnail_url: "https://img/2.jpg".into(),
                timestamp_ms: 1_700_000_001_000,
            })
            .unwrap();
        library
            .replace_home_shelves(&[HomeShelf {
                id: "shelf-1".into(),
                title: "Quick Picks".into(),
                subtitle: "Sub".into(),
                display_order: 0,
                tracks: vec![HomeTrack {
                    video_id: "vid1".into(),
                    shelf_id: "shelf-1".into(),
                    title: "Song One".into(),
                    artist: "Artist One".into(),
                    thumbnail_url: "https://img/1.jpg".into(),
                    duration_seconds: 180,
                    is_official: true,
                    track_type: "song".into(),
                    browse_id: None,
                    display_order: 0,
                }],
            }])
            .unwrap();
        playlist_id
    }

    #[test]
    fn export_matches_android_v1_shape_and_filters_local_tracks() {
        let library = Library::open_in_memory().unwrap();
        seed(&library);
        let value = export_backup_value(&library).unwrap();
        assert_eq!(value["version"], 1);
        assert_eq!(value["appName"], "Obsidian");
        assert!(value["exportedAt"].as_i64().unwrap() > 0);
        let playlists = value["playlists"].as_array().unwrap();
        assert_eq!(playlists.len(), 2);
        let liked = playlists
            .iter()
            .find(|p| p["isLikedSongs"] == true)
            .unwrap();
        let liked_tracks = liked["tracks"].as_array().unwrap();
        assert_eq!(liked_tracks.len(), 1);
        assert_eq!(liked_tracks[0]["videoId"], "vid1");
        let home_shelves = value["homeShelves"].as_array().unwrap();
        assert_eq!(home_shelves.len(), 1);
        assert_eq!(home_shelves[0]["id"], "shelf-1");
        assert_eq!(value["homeTracks"][0]["shelfId"], "shelf-1");
        assert_eq!(value["history"][0]["playCount"], 3);
        assert_eq!(value["searchHistory"][0]["videoId"], "vid2");
    }

    #[test]
    fn import_round_trips_into_a_fresh_library() {
        let source = Library::open_in_memory().unwrap();
        seed(&source);
        let exported = export_backup_json(&source).unwrap();
        let target = Library::open_in_memory().unwrap();
        let summary = import_backup_json(&target, &exported).unwrap();
        assert_eq!(summary.history, 1);
        assert_eq!(summary.search_history, 1);
        assert_eq!(summary.playlists, 2);
        assert_eq!(summary.tracks, 2);
        assert_eq!(summary.home_shelves, 1);

        let replays = target.list_history(10).unwrap();
        assert_eq!(replays.len(), 1);
        assert_eq!(replays[0].play_count, 3);
        assert_eq!(target.list_search_history(10).unwrap().len(), 1);
        let shelves = target.load_home_shelves().unwrap();
        assert_eq!(shelves.len(), 1);
        assert_eq!(shelves[0].tracks[0].video_id, "vid1");
        let playlists = target.list_playlists().unwrap();
        assert_eq!(playlists.len(), 2);
        let liked = target.get_liked_songs_playlist().unwrap().unwrap();
        assert_eq!(target.list_tracks(liked.id).unwrap().len(), 1);
        let road = playlists.iter().find(|p| p.name == "Road Trip").unwrap();
        assert_eq!(target.list_tracks(road.id).unwrap()[0].video_id, "vid2");
    }

    #[test]
    fn import_does_not_duplicate_existing_playlist_by_name() {
        let library = Library::open_in_memory().unwrap();
        let backup = json!({
            "history": [],
            "searchHistory": [],
            "homeShelves": [],
            "homeTracks": [],
            "playlists": [
                {
                    "name": "Chill",
                    "isLikedSongs": false,
                    "tracks": [
                        {"videoId": "abc", "title": "A", "artist": "B"},
                        {"videoId": "local:xyz", "title": "Local", "artist": "B"},
                        {"videoId": "/music/local.mp3", "title": "Local Path", "artist": "B"}
                    ]
                },
                {"name": "  "}
            ]
        });
        let summary = import_backup_value(&library, &backup).unwrap();
        assert_eq!(summary.playlists, 1);
        assert_eq!(summary.tracks, 1);
        assert_eq!(library.list_playlists().unwrap().len(), 1);
        let p = &library.list_playlists().unwrap()[0];
        assert_eq!(library.list_tracks(p.id).unwrap().len(), 1);

        // Re-importing finds the existing playlist and does not duplicate it
        let summary2 = import_backup_value(&library, &backup).unwrap();
        assert_eq!(summary2.playlists, 1);
        assert_eq!(summary2.tracks, 1);
        assert_eq!(library.list_playlists().unwrap().len(), 1);
    }

    #[test]
    fn import_validates_json_and_shape_with_android_error_messages() {
        let library = Library::open_in_memory().unwrap();
        assert_eq!(
            import_backup_json(&library, "{bad").unwrap_err(),
            BackupError::InvalidJson
        );
        assert_eq!(
            import_backup_json(&library, "[1,2]").unwrap_err(),
            BackupError::NotBackupObject
        );
        assert_eq!(
            import_backup_json(&library, r#"{"version":1}"#).unwrap_err(),
            BackupError::MissingSections
        );
        assert_eq!(
            BackupError::InvalidJson.to_string(),
            "That file is not valid JSON"
        );
        assert_eq!(
            BackupError::MissingSections.to_string(),
            "That JSON does not look like an Obsidian backup (no history, playlists, searchHistory or homeShelves)"
        );
    }
}
