use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::sync::RwLock;
use std::time::{SystemTime, UNIX_EPOCH};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction {
    Upload,
    Download,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Status {
    Pending,
    Running,
    Done,
    Error,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Transfer {
    pub id: String,
    pub direction: Direction,
    pub source: String,
    pub dest: String,
    pub status: Status,
    pub bytes_done: i64,
    pub bytes_total: i64,
    pub error: Option<String>,
    pub started_at: i64,
    pub finished_at: Option<i64>,
}

impl Transfer {
    pub fn new(direction: Direction, source: String, dest: String) -> Self {
        Transfer {
            id: format!("t-{:x}", rand_id()),
            direction,
            source,
            dest,
            status: Status::Pending,
            bytes_done: 0,
            bytes_total: 0,
            error: None,
            started_at: now_secs(),
            finished_at: None,
        }
    }

    pub fn progress_pct(&self) -> f32 {
        if self.bytes_total <= 0 {
            0.0
        } else {
            ((self.bytes_done as f64 / self.bytes_total as f64) * 100.0).min(100.0) as f32
        }
    }
}

/// Estado global compartido: mapa id -> Transfer.
#[derive(Default)]
pub struct TransferQueue {
    map: RwLock<HashMap<String, Transfer>>,
}

impl TransferQueue {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn insert(&self, t: Transfer) -> String {
        let id = t.id.clone();
        self.map.write().unwrap().insert(id.clone(), t);
        id
    }

    pub fn get(&self, id: &str) -> Option<Transfer> {
        self.map.read().unwrap().get(id).cloned()
    }

    pub fn update<F: FnOnce(&mut Transfer)>(&self, id: &str, f: F) {
        if let Some(t) = self.map.write().unwrap().get_mut(id) {
            f(t);
        }
    }

    pub fn list(&self) -> Vec<Transfer> {
        self.map.read().unwrap().values().cloned().collect()
    }

    /// Resumen: counts por (direction, status). Útil para la barra de status.
    pub fn summary(&self) -> QueueSummary {
        let mut s = QueueSummary::default();
        for t in self.map.read().unwrap().values() {
            s.total += 1;
            match t.direction {
                Direction::Download => s.downloads += 1,
                Direction::Upload => s.uploads += 1,
            }
            match t.status {
                Status::Pending => s.pending += 1,
                Status::Running => s.running += 1,
                Status::Done => s.done += 1,
                Status::Error => s.error += 1,
            }
        }
        s
    }

    pub fn cleanup_finished(&self) {
        self.map.write().unwrap().retain(|_, t| {
            !matches!(t.status, Status::Done | Status::Error) || now_secs() - t.started_at < 3600
        });
    }
}

#[derive(Debug, Clone, Default, Serialize)]
pub struct QueueSummary {
    pub total: usize,
    pub downloads: usize,
    pub uploads: usize,
    pub pending: usize,
    pub running: usize,
    pub done: usize,
    pub error: usize,
}

fn now_secs() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs() as i64)
        .unwrap_or(0)
}

fn rand_id() -> u64 {
    use std::collections::hash_map::DefaultHasher;
    use std::hash::{Hash, Hasher};
    let mut h = DefaultHasher::new();
    SystemTime::now().hash(&mut h);
    h.finish()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn create_and_fetch() {
        let q = TransferQueue::new();
        let id = q.insert(Transfer::new(
            Direction::Download,
            "onedriver:/foo.txt".into(),
            "/tmp/foo.txt".into(),
        ));
        let t = q.get(&id).unwrap();
        assert_eq!(t.source, "onedriver:/foo.txt");
    }

    #[test]
    fn progress_pct() {
        let mut t = Transfer::new(Direction::Download, "a".into(), "b".into());
        t.bytes_done = 50;
        t.bytes_total = 200;
        assert_eq!(t.progress_pct(), 25.0);
    }

    #[test]
    fn summary_counts() {
        let q = TransferQueue::new();
        q.insert(Transfer::new(Direction::Download, "a".into(), "b".into()));
        q.insert(Transfer::new(Direction::Upload, "b".into(), "c".into()));
        let s = q.summary();
        assert_eq!(s.total, 2);
        assert_eq!(s.downloads, 1);
        assert_eq!(s.uploads, 1);
        assert_eq!(s.pending, 2);
    }
}
