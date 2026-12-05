use std::path::PathBuf;
use std::sync::mpsc;
use std::thread::JoinHandle;

use crate::{BestRecords, PlayRecord, RecordDb};

/// 기록 DB를 별도 스레드에서 연다. 메인 스레드는 DB 파일 I/O를 기다리지 않는다.
pub struct RecordStore {
    plays: Option<mpsc::Sender<PlayRecord>>,
    loaded: Option<mpsc::Receiver<BestRecords>>,
    thread: Option<JoinHandle<()>>,
}

impl RecordStore {
    /// 스레드를 띄워 DB를 열고 최고 기록을 모두 읽는다. 결과는 `poll_loaded`로 받는다.
    /// DB를 열거나 읽지 못하면 에러를 로그로 남기고 빈 기록을 돌려준다. 그 뒤 저장은 하지 않는다.
    pub fn spawn(path: PathBuf) -> Self {
        let (play_sender, play_receiver) = mpsc::channel::<PlayRecord>();
        let (loaded_sender, loaded_receiver) = mpsc::channel();
        let spawned = std::thread::Builder::new()
            .name(String::from("records"))
            .spawn(move || {
                let mut db = match RecordDb::open(&path).and_then(|db| {
                    let best = db.load_best()?;
                    Ok((db, best))
                }) {
                    Ok((db, best)) => {
                        let _ = loaded_sender.send(best);
                        db
                    }
                    Err(error) => {
                        log::error!("{}: {error}; play records are not saved", path.display());
                        let _ = loaded_sender.send(BestRecords::new());
                        return;
                    }
                };
                for play in play_receiver {
                    if let Err(error) = db.save(&play) {
                        log::error!("failed to save the play record: {error}");
                    }
                }
            });
        let thread = match spawned {
            Ok(thread) => Some(thread),
            Err(error) => {
                log::error!("failed to start the record thread: {error}");
                None
            }
        };
        Self {
            plays: Some(play_sender),
            loaded: Some(loaded_receiver),
            thread,
        }
    }

    /// 최고 기록을 다 읽었으면 한 번만 돌려준다. 읽기에 실패했으면 빈 기록이다.
    pub fn poll_loaded(&mut self) -> Option<BestRecords> {
        let receiver = self.loaded.as_ref()?;
        let records = match receiver.try_recv() {
            Ok(records) => records,
            Err(mpsc::TryRecvError::Empty) => return None,
            Err(mpsc::TryRecvError::Disconnected) => BestRecords::new(),
        };
        self.loaded = None;
        Some(records)
    }

    /// 아직 `poll_loaded`가 기록을 돌려주지 않았다.
    pub fn is_loading(&self) -> bool {
        self.loaded.is_some()
    }

    /// 기록 스레드에 저장을 맡긴다. 순서대로 저장한다.
    pub fn save(&self, play: PlayRecord) {
        let Some(sender) = &self.plays else {
            return;
        };
        if sender.send(play).is_err() {
            log::warn!("record thread is not running; the play record is dropped");
        }
    }
}

impl Drop for RecordStore {
    fn drop(&mut self) {
        // 송신자를 버려 스레드가 남은 저장을 마치고 끝나게 하고, 프로그램이 그 전에 끝나지 않게 기다린다.
        self.plays = None;
        if let Some(thread) = self.thread.take()
            && thread.join().is_err()
        {
            log::error!("record thread panicked");
        }
    }
}
