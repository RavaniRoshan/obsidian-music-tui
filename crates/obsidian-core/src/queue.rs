use crate::track::Track;
use serde::{Deserialize, Serialize};

/// Port of Android `QueueContext.kt` (`QueueSourceType` + `QueueSession`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum QueueSourceType {
    Playlist,
    LikedSongs,
    Album,
    Artist,
    Folder,
    Search,
    RemotePlaylist,
    SingleTrack,
    HomeFeed,
    Local,
    Discover,
}

impl QueueSourceType {
    pub const ALL: [QueueSourceType; 11] = [
        QueueSourceType::Playlist,
        QueueSourceType::LikedSongs,
        QueueSourceType::Album,
        QueueSourceType::Artist,
        QueueSourceType::Folder,
        QueueSourceType::Search,
        QueueSourceType::RemotePlaylist,
        QueueSourceType::SingleTrack,
        QueueSourceType::HomeFeed,
        QueueSourceType::Local,
        QueueSourceType::Discover,
    ];

    pub fn as_str(&self) -> &'static str {
        match self {
            QueueSourceType::Playlist => "PLAYLIST",
            QueueSourceType::LikedSongs => "LIKED_SONGS",
            QueueSourceType::Album => "ALBUM",
            QueueSourceType::Artist => "ARTIST",
            QueueSourceType::Folder => "FOLDER",
            QueueSourceType::Search => "SEARCH",
            QueueSourceType::RemotePlaylist => "REMOTE_PLAYLIST",
            QueueSourceType::SingleTrack => "SINGLE_TRACK",
            QueueSourceType::HomeFeed => "HOME_FEED",
            QueueSourceType::Local => "LOCAL",
            QueueSourceType::Discover => "DISCOVER",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_uppercase().as_str() {
            "PLAYLIST" => QueueSourceType::Playlist,
            "LIKED_SONGS" => QueueSourceType::LikedSongs,
            "ALBUM" => QueueSourceType::Album,
            "ARTIST" => QueueSourceType::Artist,
            "FOLDER" => QueueSourceType::Folder,
            "SEARCH" => QueueSourceType::Search,
            "REMOTE_PLAYLIST" => QueueSourceType::RemotePlaylist,
            "SINGLE_TRACK" => QueueSourceType::SingleTrack,
            "HOME_FEED" => QueueSourceType::HomeFeed,
            "LOCAL" => QueueSourceType::Local,
            "DISCOVER" => QueueSourceType::Discover,
            _ => QueueSourceType::Playlist,
        }
    }

    pub fn index(&self) -> u32 {
        Self::ALL.iter().position(|t| t == self).unwrap_or(0) as u32
    }
}

/// Playlist / Album / Liked / Folder / Artist / RemotePlaylist / Local stay bounded until their
/// last entry ends. SINGLE_TRACK, SEARCH, HOME_FEED and DISCOVER are continuous sessions.
pub fn is_bounded_source_type(source_type: QueueSourceType) -> bool {
    !matches!(
        source_type,
        QueueSourceType::SingleTrack
            | QueueSourceType::Search
            | QueueSourceType::HomeFeed
            | QueueSourceType::Discover
    )
}

/// Whether the radio continuation should append tracks when the queue ends.
pub fn can_continue_with_radio(source_type: QueueSourceType) -> bool {
    if !is_bounded_source_type(source_type) {
        return true;
    }
    matches!(
        source_type,
        QueueSourceType::Playlist | QueueSourceType::RemotePlaylist
    )
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum RepeatMode {
    Off,
    All,
    One,
}

impl RepeatMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            RepeatMode::Off => "off",
            RepeatMode::All => "all",
            RepeatMode::One => "one",
        }
    }

    pub fn parse(value: &str) -> Self {
        match value.trim().to_ascii_lowercase().as_str() {
            "all" => RepeatMode::All,
            "one" => RepeatMode::One,
            _ => RepeatMode::Off,
        }
    }

    pub fn cycle(&self) -> Self {
        match self {
            RepeatMode::Off => RepeatMode::All,
            RepeatMode::All => RepeatMode::One,
            RepeatMode::One => RepeatMode::Off,
        }
    }
}

/// Deterministic PRNG (mulberry32) used for shuffle permutations.
#[derive(Debug, Clone)]
pub struct SeededRandom {
    state: u32,
}

impl SeededRandom {
    pub fn new(seed: u32) -> Self {
        Self { state: seed }
    }

    pub fn next_f64(&mut self) -> f64 {
        self.state = self.state.wrapping_add(0x6d2b_79f5);
        let mut t = self.state;
        t = (t ^ (t >> 15)).wrapping_mul(t | 1);
        t ^= t.wrapping_add((t ^ (t >> 7)).wrapping_mul(t | 61));
        ((t ^ (t >> 14)) as f64) / 4_294_967_296.0
    }
}

/// Deterministic shuffle order of `count` items (identity `[0..count-1]` permuted), seeded by
/// `seed`. Contains every integer exactly once.
pub fn shuffle_order(count: usize, seed: u32) -> Vec<usize> {
    if count <= 1 {
        return (0..count).collect();
    }
    let mut order: Vec<usize> = (0..count).collect();
    let effective_seed = if seed == 0 { 0x6a09_e667 } else { seed };
    let mut rng = SeededRandom::new(effective_seed);
    for i in (1..count).rev() {
        let j = (rng.next_f64() * (i + 1) as f64).floor() as usize;
        order.swap(i, j);
    }
    order
}

/// Rotates a list so that `index` becomes the first element.
pub fn starting_at<T: Clone>(source: &[T], index: usize) -> Vec<T> {
    if index == 0 || index >= source.len() {
        return source.to_vec();
    }
    let mut out = Vec::with_capacity(source.len());
    out.extend_from_slice(&source[index..]);
    out.extend_from_slice(&source[..index]);
    out
}

/// Stable 32-bit FNV-1a-ish hash for strings (iterates UTF-16 code units like JS `charCodeAt`).
pub fn hash_string(value: &str) -> u32 {
    let mut h: u32 = 2_166_136_261;
    for code in value.encode_utf16() {
        h ^= code as u32;
        h = h.wrapping_mul(16_777_619);
    }
    h
}

/// Stable session seed from the queue identity (same source → same shuffle order).
pub fn session_seed(
    source_type: QueueSourceType,
    source_id: Option<&str>,
    ids: &[String],
    nonce: u32,
) -> u32 {
    let mut h: u32 = (1_125_899_906_842_597u64 & 0xffff_ffff) as u32;
    let mut mix = |n: u32| {
        h = h.wrapping_mul(31).wrapping_add(n);
    };
    mix(source_type.index());
    mix(hash_string(source_id.unwrap_or("")));
    mix(hash_string(&ids.join(",")));
    mix(nonce);
    h
}

/// Materializes a shuffled queue for a cycle. Returns the display order and the index of the
/// track that should play first (the originally selected track, wherever the permutation put it).
pub fn build_shuffled_queue<T: Clone>(
    source: &[T],
    start_index: usize,
    seed: u32,
    key_of: Option<&dyn Fn(&T) -> String>,
) -> (Vec<T>, isize) {
    if source.is_empty() {
        return (Vec::new(), -1);
    }
    let clamped = start_index.min(source.len() - 1);
    let order = shuffle_order(source.len(), seed);
    let mut start_pos = order.iter().position(|&i| i == clamped).unwrap_or(0);
    if let Some(key_of) = key_of {
        let wanted = key_of(&source[clamped]);
        if let Some(found) = order.iter().position(|&i| key_of(&source[i]) == wanted) {
            start_pos = found;
        }
    }
    let rotated = starting_at(&order, start_pos);
    let queue = rotated.into_iter().map(|i| source[i].clone()).collect();
    (queue, 0)
}

/// If a shuffle permutation happens to equal the identity order, rotate by one so shuffle
/// visibly changes something.
pub fn ensure_different_order(order: Vec<usize>) -> Vec<usize> {
    if order.len() < 2 || order.iter().enumerate().any(|(i, v)| *v != i) {
        return order;
    }
    let mut out = order;
    out.rotate_left(1);
    out
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum QueueStep {
    Play(usize),
    RepeatCurrent,
    ReplayCurrent,
    End,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct QueueCheckpoint {
    pub queue: Vec<Track>,
    pub original_queue: Vec<Track>,
    pub index: isize,
    pub position_ms: u64,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub source_type: QueueSourceType,
    pub source_id: Option<String>,
    pub cycle: u32,
    pub session_nonce: u32,
}

#[derive(Debug, Clone, PartialEq)]
pub struct QueueState {
    pub queue: Vec<Track>,
    pub original_queue: Vec<Track>,
    pub index: isize,
    pub source_type: QueueSourceType,
    pub source_id: Option<String>,
    pub shuffle: bool,
    pub repeat: RepeatMode,
    pub cycle: u32,
    pub session_nonce: u32,
}

impl Default for QueueState {
    fn default() -> Self {
        Self::new()
    }
}

impl QueueState {
    pub fn new() -> Self {
        Self {
            queue: Vec::new(),
            original_queue: Vec::new(),
            index: -1,
            source_type: QueueSourceType::Playlist,
            source_id: None,
            shuffle: false,
            repeat: RepeatMode::Off,
            cycle: 0,
            session_nonce: 0,
        }
    }

    pub fn is_empty(&self) -> bool {
        self.queue.is_empty()
    }

    pub fn len(&self) -> usize {
        self.queue.len()
    }

    pub fn current(&self) -> Option<&Track> {
        if self.index < 0 {
            return None;
        }
        self.queue.get(self.index as usize)
    }

    pub fn set_queue(
        &mut self,
        tracks: Vec<Track>,
        start_index: usize,
        source_type: QueueSourceType,
        source_id: Option<String>,
        shuffle: bool,
        nonce: u32,
    ) {
        if tracks.is_empty() {
            self.queue.clear();
            self.original_queue.clear();
            self.index = -1;
            return;
        }
        let clamped = start_index.min(tracks.len() - 1);
        let original = tracks.clone();
        let (queue, index) = if shuffle {
            let ids: Vec<String> = tracks.iter().map(|t| t.source_id.clone()).collect();
            let seed = session_seed(source_type, source_id.as_deref(), &ids, nonce);
            build_shuffled_queue(
                &tracks,
                clamped,
                seed,
                Some(&|t: &Track| t.source_id.clone()),
            )
        } else {
            (tracks, clamped as isize)
        };
        self.queue = queue;
        self.original_queue = original;
        self.index = index;
        self.source_type = source_type;
        self.source_id = source_id;
        self.shuffle = shuffle;
        self.cycle = 0;
        self.session_nonce = nonce;
    }

    pub fn regenerate_shuffle_cycle(&mut self, cycle: u32) -> bool {
        if self.original_queue.is_empty() {
            return false;
        }
        let ids: Vec<String> = self
            .original_queue
            .iter()
            .map(|t| t.source_id.clone())
            .collect();
        let base = session_seed(
            self.source_type,
            self.source_id.as_deref(),
            &ids,
            self.session_nonce,
        );
        let seed = base.wrapping_add(cycle.wrapping_mul(2_654_435_761));
        let (queue, _) = build_shuffled_queue(
            &self.original_queue,
            0,
            seed,
            Some(&|t: &Track| t.source_id.clone()),
        );
        self.queue = queue;
        self.cycle = cycle;
        self.index = -1;
        true
    }

    pub fn jump(&mut self, index: usize) -> Option<usize> {
        if index < self.queue.len() {
            self.index = index as isize;
            Some(index)
        } else {
            None
        }
    }

    pub fn next_step(&mut self, auto: bool) -> QueueStep {
        if self.queue.is_empty() {
            return QueueStep::End;
        }
        if auto && self.repeat == RepeatMode::One {
            return QueueStep::RepeatCurrent;
        }
        let last = self.queue.len() as isize - 1;
        if self.index < last {
            let next = (self.index + 1).max(0) as usize;
            self.index = next as isize;
            return QueueStep::Play(next);
        }
        if self.repeat == RepeatMode::All {
            if self.shuffle && self.queue.len() > 1 {
                let cycle = self.cycle.wrapping_add(1);
                self.regenerate_shuffle_cycle(cycle);
                self.index = 0;
                return QueueStep::Play(0);
            }
            self.index = 0;
            return QueueStep::Play(0);
        }
        QueueStep::End
    }

    pub fn previous_step(&mut self, position_ms: u64) -> QueueStep {
        if self.queue.is_empty() {
            return QueueStep::End;
        }
        if position_ms > 3_000 {
            return QueueStep::ReplayCurrent;
        }
        if self.index > 0 {
            self.index -= 1;
            QueueStep::Play(self.index as usize)
        } else {
            QueueStep::ReplayCurrent
        }
    }

    pub fn append_tracks(&mut self, tracks: Vec<Track>) -> Option<usize> {
        if tracks.is_empty() {
            return None;
        }
        let start = self.queue.len();
        self.queue.extend(tracks.iter().cloned());
        self.original_queue.extend(tracks);
        if self.index < 0 {
            self.index = start as isize;
        }
        Some(start)
    }

    pub fn add_to_queue(&mut self, track: Track) {
        self.queue.push(track.clone());
        self.original_queue.push(track);
        if self.index < 0 {
            self.index = 0;
        }
    }

    pub fn play_next(&mut self, track: Track) {
        let insert_at = if self.index >= 0 {
            (self.index as usize + 1).min(self.queue.len())
        } else {
            0
        };
        self.queue.insert(insert_at, track.clone());
        self.original_queue.push(track);
    }

    pub fn remove_at(&mut self, index: usize) -> bool {
        if index >= self.queue.len() {
            return false;
        }
        let removed = self.queue.remove(index);
        if let Some(pos) = self
            .original_queue
            .iter()
            .position(|t| t.source_id == removed.source_id)
        {
            self.original_queue.remove(pos);
        }
        if self.queue.is_empty() {
            self.index = -1;
            return true;
        }
        let was_current = index == self.index as usize;
        if index < self.index as usize {
            self.index -= 1;
        } else if was_current {
            self.index = index.min(self.queue.len() - 1) as isize;
        }
        true
    }

    pub fn move_item(&mut self, from: usize, to: usize) -> bool {
        if from == to || from >= self.queue.len() || to >= self.queue.len() {
            return false;
        }
        let current_id = self.current().map(|t| t.source_id.clone());
        let item = self.queue.remove(from);
        self.queue.insert(to, item);
        if let Some(current_id) = current_id {
            if let Some(pos) = self.queue.iter().position(|t| t.source_id == current_id) {
                self.index = pos as isize;
            }
        }
        true
    }

    pub fn toggle_shuffle(&mut self) -> bool {
        let shuffle = !self.shuffle;
        if self.queue.is_empty() {
            self.shuffle = shuffle;
            return shuffle;
        }
        let current_id = self.current().map(|t| t.source_id.clone());
        if shuffle {
            let ids: Vec<String> = self
                .original_queue
                .iter()
                .map(|t| t.source_id.clone())
                .collect();
            let nonce = if self.session_nonce == 0 {
                1
            } else {
                self.session_nonce
            };
            let seed = session_seed(self.source_type, self.source_id.as_deref(), &ids, nonce);
            let start_idx = current_id
                .as_ref()
                .and_then(|id| self.original_queue.iter().position(|t| &t.source_id == id))
                .unwrap_or(0);
            let (queue, index) = build_shuffled_queue(
                &self.original_queue,
                start_idx,
                seed,
                Some(&|t: &Track| t.source_id.clone()),
            );
            self.queue = queue;
            self.index = index;
        } else {
            let source = if self.original_queue.is_empty() {
                self.queue.clone()
            } else {
                self.original_queue.clone()
            };
            let found = current_id
                .as_ref()
                .and_then(|id| source.iter().position(|t| &t.source_id == id));
            self.index = match found {
                Some(pos) => pos as isize,
                None => self.index.min(source.len() as isize - 1).max(0),
            };
            self.queue = source;
        }
        self.shuffle = shuffle;
        shuffle
    }

    pub fn to_checkpoint(&self, position_ms: u64) -> QueueCheckpoint {
        QueueCheckpoint {
            queue: self.queue.clone(),
            original_queue: self.original_queue.clone(),
            index: self.index,
            position_ms,
            shuffle: self.shuffle,
            repeat: self.repeat,
            source_type: self.source_type,
            source_id: self.source_id.clone(),
            cycle: self.cycle,
            session_nonce: self.session_nonce,
        }
    }

    pub fn from_checkpoint(checkpoint: QueueCheckpoint) -> Self {
        let index = if checkpoint.queue.is_empty() {
            -1
        } else {
            checkpoint
                .index
                .clamp(0, checkpoint.queue.len() as isize - 1)
        };
        Self {
            queue: checkpoint.queue,
            original_queue: checkpoint.original_queue,
            index,
            source_type: checkpoint.source_type,
            source_id: checkpoint.source_id,
            shuffle: checkpoint.shuffle,
            repeat: checkpoint.repeat,
            cycle: checkpoint.cycle,
            session_nonce: checkpoint.session_nonce,
        }
    }
}

pub fn parse_checkpoint(json: &str) -> Option<QueueCheckpoint> {
    serde_json::from_str(json).ok()
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::track::{SourceKind, Track};

    fn tracks(n: usize) -> Vec<Track> {
        (0..n)
            .map(|i| {
                Track::new(
                    SourceKind::YouTube,
                    format!("id{i}"),
                    format!("Song {i}"),
                    "Artist",
                )
            })
            .collect()
    }

    fn ids(queue: &QueueState) -> Vec<String> {
        queue.queue.iter().map(|t| t.source_id.clone()).collect()
    }

    #[test]
    fn shuffle_order_matches_windows_mulberry32_reference() {
        assert_eq!(shuffle_order(10, 12345), vec![6, 4, 8, 0, 1, 7, 5, 3, 2, 9]);
        assert_eq!(shuffle_order(5, 0), vec![0, 1, 4, 3, 2]);
        assert_eq!(shuffle_order(0, 1), Vec::<usize>::new());
        assert_eq!(shuffle_order(1, 42), vec![0]);
    }

    #[test]
    fn hash_and_session_seed_match_windows_reference() {
        assert_eq!(hash_string("a1b2c3"), 2_332_815_293);
        assert_eq!(hash_string("a1b2c3,a1b2c4"), 1_952_122_482);
        assert_eq!(
            session_seed(
                QueueSourceType::Playlist,
                Some("42"),
                &["a1b2c3".to_string(), "a1b2c4".to_string()],
                99
            ),
            849_444_441
        );
    }

    #[test]
    fn build_shuffled_queue_starts_at_selected_track_and_covers_all_once() {
        let source = tracks(10);
        let (queue, index) =
            build_shuffled_queue(&source, 3, 12345, Some(&|t: &Track| t.source_id.clone()));
        assert_eq!(index, 0);
        assert_eq!(queue[0].source_id, "id3");
        assert_eq!(queue.len(), 10);
        let mut seen: Vec<String> = queue.iter().map(|t| t.source_id.clone()).collect();
        seen.sort();
        let mut expected: Vec<String> = source.iter().map(|t| t.source_id.clone()).collect();
        expected.sort();
        assert_eq!(seen, expected);
    }

    #[test]
    fn source_type_bounded_and_radio_rules_match_android() {
        assert!(is_bounded_source_type(QueueSourceType::Playlist));
        assert!(is_bounded_source_type(QueueSourceType::LikedSongs));
        assert!(!is_bounded_source_type(QueueSourceType::Search));
        assert!(!is_bounded_source_type(QueueSourceType::SingleTrack));
        assert!(!is_bounded_source_type(QueueSourceType::HomeFeed));
        assert!(!is_bounded_source_type(QueueSourceType::Discover));
        assert!(can_continue_with_radio(QueueSourceType::Search));
        assert!(can_continue_with_radio(QueueSourceType::Playlist));
        assert!(can_continue_with_radio(QueueSourceType::RemotePlaylist));
        assert!(!can_continue_with_radio(QueueSourceType::Album));
        assert!(!can_continue_with_radio(QueueSourceType::LikedSongs));
    }

    #[test]
    fn repeat_modes_cycle_off_all_one() {
        let mut q = QueueState::new();
        q.set_queue(tracks(2), 0, QueueSourceType::Playlist, None, false, 1);
        q.repeat = RepeatMode::Off;
        assert_eq!(q.next_step(false), QueueStep::Play(1));
        assert_eq!(q.next_step(false), QueueStep::End);
        assert_eq!(q.next_step(true), QueueStep::End);
        q.repeat = RepeatMode::All;
        assert_eq!(q.index, 1);
        assert_eq!(q.next_step(false), QueueStep::Play(0));
        q.repeat = RepeatMode::One;
        assert_eq!(q.next_step(true), QueueStep::RepeatCurrent);
        // auto=false still advances even with repeat one
        assert_eq!(q.next_step(false), QueueStep::Play(1));
    }

    #[test]
    fn shuffle_repeat_all_regenerates_a_new_cycle() {
        let mut q = QueueState::new();
        let source = tracks(6);
        let all_ids: Vec<String> = source.iter().map(|t| t.source_id.clone()).collect();
        q.set_queue(source, 0, QueueSourceType::Playlist, None, true, 77);
        q.repeat = RepeatMode::All;
        while q.index < q.queue.len() as isize - 1 {
            let step = q.next_step(false);
            assert!(matches!(step, QueueStep::Play(_)));
        }
        let first_cycle = ids(&q);
        let step = q.next_step(false);
        assert_eq!(step, QueueStep::Play(0));
        assert_eq!(q.cycle, 1);
        let mut sorted = ids(&q);
        sorted.sort();
        let mut expected = all_ids;
        expected.sort();
        assert_eq!(sorted, expected);
        assert!(first_cycle.len() == 6);
    }

    #[test]
    fn radio_continuation_appends_and_advances() {
        let mut q = QueueState::new();
        q.set_queue(tracks(1), 0, QueueSourceType::SingleTrack, None, false, 1);
        assert_eq!(q.next_step(true), QueueStep::End);
        let start = q.append_tracks(tracks(3)[1..].to_vec()).unwrap();
        assert_eq!(start, 1);
        assert_eq!(q.queue.len(), 3);
        assert_eq!(q.index, 0);
        assert_eq!(q.next_step(true), QueueStep::Play(1));
    }

    #[test]
    fn toggle_shuffle_preserves_current_and_unshuffle_restores_order() {
        let mut q = QueueState::new();
        let source = tracks(8);
        q.set_queue(source, 2, QueueSourceType::Playlist, None, false, 5);
        let current = q.current().unwrap().source_id.clone();
        assert!(q.toggle_shuffle());
        assert_eq!(q.current().unwrap().source_id, current);
        assert_ne!(
            ids(&q),
            (0..8).map(|i| format!("id{i}")).collect::<Vec<_>>()
        );
        assert!(!q.toggle_shuffle());
        assert_eq!(
            ids(&q),
            (0..8).map(|i| format!("id{i}")).collect::<Vec<_>>()
        );
        assert_eq!(q.current().unwrap().source_id, current);
    }

    #[test]
    fn remove_and_move_update_current_index() {
        let mut q = QueueState::new();
        q.set_queue(tracks(4), 2, QueueSourceType::Playlist, None, false, 1);
        // remove a track before current: current follows the same track
        assert!(q.remove_at(0));
        assert_eq!(q.current().unwrap().source_id, "id2");
        assert_eq!(q.index, 1);
        // remove current: next track becomes current
        assert!(q.remove_at(1));
        assert_eq!(q.current().unwrap().source_id, "id3");
        assert!(q.move_item(1, 0));
        assert_eq!(q.current().unwrap().source_id, "id3");
        assert_eq!(q.index, 0);
        assert!(!q.remove_at(99));
    }

    #[test]
    fn checkpoint_round_trips() {
        let mut q = QueueState::new();
        q.set_queue(
            tracks(4),
            1,
            QueueSourceType::Search,
            Some("query".into()),
            true,
            123,
        );
        q.repeat = RepeatMode::All;
        let checkpoint = q.to_checkpoint(12_500);
        let json = serde_json::to_string(&checkpoint).unwrap();
        let parsed = parse_checkpoint(&json).unwrap();
        assert_eq!(parsed.position_ms, 12_500);
        let restored = QueueState::from_checkpoint(parsed);
        assert_eq!(restored.queue.len(), 4);
        assert_eq!(restored.source_type, QueueSourceType::Search);
        assert_eq!(restored.source_id.as_deref(), Some("query"));
        assert_eq!(restored.repeat, RepeatMode::All);
        assert_eq!(
            restored.current().unwrap().source_id,
            q.current().unwrap().source_id
        );
    }
}
