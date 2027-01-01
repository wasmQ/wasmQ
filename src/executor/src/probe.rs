//! Records what an attempt prints and uses while it runs

use std::future::Future;
use std::io;
use std::pin::Pin;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::task::{Context, Poll};
use std::time::Instant;

use bytes::Bytes;
use http_body::{Body, Frame, SizeHint};
use rustix::time::{ClockId, clock_gettime};
use tokio::io::AsyncWrite;
use wasmtime::ResourceLimiter;
use wasmtime_wasi::cli::{IsTerminal, StdoutStream};
use wasmtime_wasi::p2::{OutputStream, Pollable, StreamResult};

use wasmq::proto::job::{JobTelemetry, Sample};
use wasmq_secret::Redactor;

const MAX_LOG_BYTES: usize = 256 * 1024;
/// Every other sample is dropped past this, which keeps the whole attempt
const MAX_SAMPLES: usize = 600;

/// Shared by the attempt being recorded and whoever reads it
#[derive(Clone)]
pub struct Probe {
    inner: Arc<Mutex<Inner>>,
}

struct Inner {
    started: Instant,
    logs: Vec<u8>,
    logs_truncated: bool,
    redactor: Redactor,
    finished: bool,
    cpu_nanos: u64,
    memory_bytes: u64,
    network_bytes: u64,
    samples: Vec<Sample>,
    /// Elapsed and CPU time of the previous sample, in milliseconds
    previous: (u64, u64),
}

impl Default for Probe {
    fn default() -> Self {
        Self {
            inner: Arc::new(Mutex::new(Inner {
                started: Instant::now(),
                logs: Vec::new(),
                logs_truncated: false,
                redactor: Redactor::default(),
                finished: false,
                cpu_nanos: 0,
                memory_bytes: 0,
                network_bytes: 0,
                samples: Vec::new(),
                previous: (0, 0),
            })),
        }
    }
}

impl Probe {
    /// Takes a sample and returns everything recorded so far
    pub fn sample(&self) -> JobTelemetry {
        let mut inner = self.lock();
        let elapsed_ms = inner.started.elapsed().as_millis() as u64;
        let cpu_ms = inner.cpu_nanos / 1_000_000;
        let (previous_elapsed, previous_cpu) = inner.previous;
        let wall = elapsed_ms.saturating_sub(previous_elapsed).max(1);
        let sample = Sample {
            elapsed_ms,
            cpu_ms,
            cpu_percent: (cpu_ms - previous_cpu) as f64 * 100.0 / wall as f64,
            memory_bytes: inner.memory_bytes,
            network_bytes: inner.network_bytes,
        };
        inner.previous = (elapsed_ms, cpu_ms);
        inner.samples.push(sample);

        if inner.samples.len() > MAX_SAMPLES {
            let mut index = 0;
            inner.samples.retain(|_| {
                index += 1;
                index % 2 == 1
            });
        }

        let text = String::from_utf8_lossy(&inner.logs);
        // A value may be cut short while output is still coming, or at the limit
        let logs = if inner.finished && !inner.logs_truncated {
            inner.redactor.text(&text)
        } else {
            inner.redactor.partial_text(&text)
        };

        JobTelemetry {
            logs,
            logs_truncated: inner.logs_truncated,
            samples: inner.samples.clone(),
        }
    }

    /// Must be called before the Task gets the values `redactor` removes
    pub(crate) fn redact(&self, redactor: Redactor) {
        self.lock().redactor = redactor;
    }

    pub(crate) fn finish(&self) {
        self.lock().finished = true;
    }

    pub(crate) fn output(&self) -> Output {
        Output(self.clone())
    }

    pub(crate) fn limiter(&self) -> MemoryMeter {
        MemoryMeter(self.clone())
    }

    /// Counts the data going through `body`
    pub(crate) fn count<B>(&self, body: B) -> CountedBody<B> {
        CountedBody {
            body,
            probe: self.clone(),
        }
    }

    /// Adds up the CPU time the thread spends polling `future`
    pub(crate) async fn time<F: Future>(&self, future: F) -> F::Output {
        let mut future = std::pin::pin!(future);

        std::future::poll_fn(|cx| {
            let before = thread_cpu_nanos();
            let poll = future.as_mut().poll(cx);
            self.lock().cpu_nanos += thread_cpu_nanos().saturating_sub(before);
            poll
        })
        .await
    }

    fn write(&self, bytes: &[u8]) {
        let mut inner = self.lock();
        let room = MAX_LOG_BYTES - inner.logs.len();

        inner.logs_truncated |= bytes.len() > room;
        inner
            .logs
            .extend_from_slice(&bytes[..bytes.len().min(room)]);
    }

    fn lock(&self) -> MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

fn thread_cpu_nanos() -> u64 {
    let time = clock_gettime(ClockId::ThreadCPUTime);
    time.tv_sec as u64 * 1_000_000_000 + time.tv_nsec as u64
}

/// Stdout and stderr of a Task
#[derive(Clone)]
pub(crate) struct Output(Probe);

impl IsTerminal for Output {
    fn is_terminal(&self) -> bool {
        false
    }
}

impl StdoutStream for Output {
    fn async_stream(&self) -> Box<dyn AsyncWrite + Send + Sync> {
        Box::new(self.clone())
    }

    // Writes directly: the default goes through a task, which may lose the last output
    fn p2_stream(&self) -> Box<dyn OutputStream> {
        Box::new(self.clone())
    }
}

#[wasmtime_wasi::async_trait]
impl Pollable for Output {
    async fn ready(&mut self) {}
}

impl OutputStream for Output {
    fn write(&mut self, bytes: Bytes) -> StreamResult<()> {
        self.0.write(&bytes);
        Ok(())
    }

    fn flush(&mut self) -> StreamResult<()> {
        Ok(())
    }

    fn check_write(&mut self) -> StreamResult<usize> {
        // Never full: output past the limit is dropped
        Ok(64 * 1024)
    }
}

impl AsyncWrite for Output {
    fn poll_write(
        self: Pin<&mut Self>,
        _: &mut Context<'_>,
        buf: &[u8],
    ) -> Poll<io::Result<usize>> {
        self.0.write(buf);
        Poll::Ready(Ok(buf.len()))
    }

    fn poll_flush(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }

    fn poll_shutdown(self: Pin<&mut Self>, _: &mut Context<'_>) -> Poll<io::Result<()>> {
        Poll::Ready(Ok(()))
    }
}

/// Tracks the size of linear memories, without limiting them
pub(crate) struct MemoryMeter(Probe);

impl ResourceLimiter for MemoryMeter {
    fn memory_growing(
        &mut self,
        current: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        let allowed = maximum.is_none_or(|maximum| desired <= maximum);

        if allowed {
            self.0.lock().memory_bytes += (desired - current) as u64;
        }

        Ok(allowed)
    }

    fn table_growing(
        &mut self,
        _: usize,
        desired: usize,
        maximum: Option<usize>,
    ) -> wasmtime::Result<bool> {
        Ok(maximum.is_none_or(|maximum| desired <= maximum))
    }
}

pub(crate) struct CountedBody<B> {
    body: B,
    probe: Probe,
}

impl<B: Body<Data = Bytes> + Unpin> Body for CountedBody<B> {
    type Data = Bytes;
    type Error = B::Error;

    fn poll_frame(
        mut self: Pin<&mut Self>,
        cx: &mut Context<'_>,
    ) -> Poll<Option<Result<Frame<Bytes>, B::Error>>> {
        let poll = Pin::new(&mut self.body).poll_frame(cx);

        if let Poll::Ready(Some(Ok(frame))) = &poll
            && let Some(data) = frame.data_ref()
        {
            self.probe.lock().network_bytes += data.len() as u64;
        }

        poll
    }

    fn is_end_stream(&self) -> bool {
        self.body.is_end_stream()
    }

    fn size_hint(&self) -> SizeHint {
        self.body.size_hint()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_a_limited_amount_of_output() {
        let probe = Probe::default();
        probe.write(&vec![b'a'; MAX_LOG_BYTES - 1]);
        probe.write(b"bc");

        let telemetry = probe.sample();
        assert!(telemetry.logs_truncated);
        assert_eq!(telemetry.logs.len(), MAX_LOG_BYTES);
    }

    #[test]
    fn redacts_output_split_across_writes() {
        let probe = Probe::default();
        probe.redact(Redactor::new(["hunter2"]));
        probe.write(b"password: hunt");
        assert!(!probe.sample().logs.contains("hunt"));

        probe.write(b"er2\n");
        probe.finish();
        assert_eq!(probe.sample().logs, "password: [REDACTED]\n");
    }
}
