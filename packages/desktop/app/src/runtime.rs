//! A tokio runtime beside GPUI's executor. Network and host work runs on
//! tokio; views await the result from their GPUI tasks.

use std::future::Future;
use std::sync::OnceLock;

use anyhow::{Result, anyhow};
use tokio::runtime::{Builder, Runtime};

static RUNTIME: OnceLock<Runtime> = OnceLock::new();

pub fn handle() -> &'static Runtime {
    RUNTIME.get_or_init(|| {
        Builder::new_multi_thread()
            .worker_threads(4)
            .thread_name("alloy-io")
            .enable_all()
            .build()
            .expect("the tokio runtime starts")
    })
}

/// Runs `future` on tokio. The returned future resolves from any executor,
/// so GPUI tasks can await it.
pub fn io<F, T>(future: F) -> impl Future<Output = Result<T>> + 'static
where
    F: Future<Output = Result<T>> + Send + 'static,
    T: Send + 'static,
{
    let task = handle().spawn(future);
    async move {
        task.await
            .map_err(|error| anyhow!("background task failed: {error}"))?
    }
}

/// Runs `future` on tokio without waiting for it.
pub fn detach<F>(future: F)
where
    F: Future<Output = ()> + Send + 'static,
{
    drop(handle().spawn(future));
}
