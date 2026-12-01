//! The background runtime. GTK runs on the main thread; network and
//! database work runs here, and the main thread awaits the results.

use std::{future::Future, sync::OnceLock};

use tokio::runtime::Runtime;

pub fn runtime() -> &'static Runtime {
    static RUNTIME: OnceLock<Runtime> = OnceLock::new();
    RUNTIME.get_or_init(|| {
        tokio::runtime::Builder::new_multi_thread()
            .worker_threads(2)
            .thread_name("tether-worker")
            .enable_all()
            .build()
            .expect("starting the background runtime")
    })
}

/// Run `future` in the background and wait for it from the main thread.
pub async fn run<F, T>(future: F) -> T
where
    F: Future<Output = T> + Send + 'static,
    T: Send + 'static,
{
    runtime().spawn(future).await.expect("a background task panicked")
}
