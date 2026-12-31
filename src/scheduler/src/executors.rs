use std::collections::BTreeMap;
use std::sync::Mutex;

use tokio::sync::mpsc::{OwnedPermit, Receiver, Sender, channel};
use tonic::Status;

use wasmq_ipc::proto::SubscribeResponse;

/// Jobs sent to an executor which it has not read yet
const EXECUTOR_BUFFER: usize = 16;

pub type Assignment = Result<SubscribeResponse, Status>;

/// Executors with an open subscription
#[derive(Default)]
pub struct Executors {
    inner: Mutex<Inner>,
}

#[derive(Default)]
struct Inner {
    subscriptions: BTreeMap<u32, Sender<Assignment>>,
    last_reserved: Option<u32>,
}

impl Executors {
    /// Returns `None` if the executor is already subscribed
    pub fn subscribe(&self, id: u32) -> Option<Receiver<Assignment>> {
        let mut inner = self.inner.lock().unwrap();
        inner.remove_disconnected();

        if inner.subscriptions.contains_key(&id) {
            return None;
        }

        let (tx, rx) = channel(EXECUTOR_BUFFER);
        inner.subscriptions.insert(id, tx);

        Some(rx)
    }

    pub fn ids(&self) -> Vec<u32> {
        let mut inner = self.inner.lock().unwrap();
        inner.remove_disconnected();
        inner.subscriptions.keys().copied().collect()
    }

    /// Reserves room for a job on the next executor, by Round-Robin.
    ///
    /// Returns `None` when no executor is connected or all of them are full.
    pub fn reserve(&self) -> Option<(u32, OwnedPermit<Assignment>)> {
        let mut inner = self.inner.lock().unwrap();
        inner.remove_disconnected();

        let last = inner.last_reserved;
        let (before, after): (Vec<_>, Vec<_>) = inner
            .subscriptions
            .iter()
            .partition(|(id, _)| last.is_some_and(|last| **id <= last));
        let (id, permit) = after.into_iter().chain(before).find_map(|(id, tx)| {
            let permit = tx.clone().try_reserve_owned().ok()?;
            Some((*id, permit))
        })?;

        inner.last_reserved = Some(id);

        Some((id, permit))
    }
}

impl Inner {
    fn remove_disconnected(&mut self) {
        self.subscriptions.retain(|_, tx| !tx.is_closed());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reserve_id(executors: &Executors) -> Option<u32> {
        executors.reserve().map(|(id, _)| id)
    }

    #[test]
    fn reserves_by_round_robin() {
        let executors = Executors::default();
        assert_eq!(reserve_id(&executors), None);

        let _rx: Vec<_> = (0..3).map(|id| executors.subscribe(id).unwrap()).collect();
        let ids: Vec<_> = (0..5).filter_map(|_| reserve_id(&executors)).collect();

        assert_eq!(ids, [0, 1, 2, 0, 1]);
    }

    #[test]
    fn skips_disconnected_and_full_executors() {
        let executors = Executors::default();
        let rx0 = executors.subscribe(0).unwrap();
        let _rx1 = executors.subscribe(1).unwrap();
        assert!(executors.subscribe(0).is_none(), "id is in use");

        drop(rx0);
        assert_eq!(executors.ids(), [1]);

        let permits: Vec<_> = (0..EXECUTOR_BUFFER)
            .map(|_| executors.reserve().unwrap())
            .collect();
        assert_eq!(reserve_id(&executors), None, "executor 1 is full");

        drop(permits);
        let _rx0 = executors.subscribe(0).expect("id is free again");
        assert_eq!(executors.ids(), [0, 1]);
    }
}
