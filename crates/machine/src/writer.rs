//! Writes to the store in the order they were asked for, without holding up the machine.

use std::sync::Arc;

use tokio::sync::{mpsc, oneshot};

use crate::store::{Result, Store};

type Job = Box<dyn FnOnce(&dyn Store) + Send>;

#[derive(Clone)]
pub struct Writer(mpsc::UnboundedSender<Job>);

impl Writer {
    pub fn start(store: Arc<dyn Store>) -> Self {
        let (jobs, mut queue) = mpsc::unbounded_channel::<Job>();
        tokio::spawn(async move {
            while let Some(job) = queue.recv().await {
                let store = store.clone();
                if tokio::task::spawn_blocking(move || job(&*store)).await.is_err() {
                    tracing::error!("a write to the memory card crashed");
                }
            }
        });
        Writer(jobs)
    }

    /// The answer may be ignored. Failures are logged either way.
    pub fn write<T: Send + 'static>(
        &self,
        job: impl FnOnce(&dyn Store) -> Result<T> + Send + 'static,
    ) -> oneshot::Receiver<Option<T>> {
        let (reply, answer) = oneshot::channel();
        let _ = self.0.send(Box::new(move |store| {
            let result =
                job(store).map_err(|e| tracing::error!("writing to the memory card failed: {e}")).ok();
            let _ = reply.send(result);
        }));
        answer
    }

    pub async fn flush(&self) {
        let _ = self.write(|_| Ok(())).await;
    }
}
