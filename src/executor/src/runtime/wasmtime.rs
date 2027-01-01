use std::collections::HashSet;
use std::net::SocketAddr;
use std::sync::mpsc::{RecvTimeoutError, Sender, channel};
use std::thread;
use std::time::Duration;

use anyhow::{Context, Result};
use bytes::Bytes;
use http_body_util::BodyExt;
use serde_json::Value;
use wasmtime::component::{Component, Linker};
use wasmtime::{Config, Engine, Store};
use wasmtime_wasi::sockets::SocketAddrUse;
use wasmtime_wasi::{ResourceTable, WasiCtx, WasiCtxView, WasiView};
use wasmtime_wasi_http::{
    Error as HttpError, RequestOptions, WasiBody, WasiHttpCtx, WasiHttpCtxView, WasiHttpHooks,
    WasiHttpView,
};

use crate::probe::{MemoryMeter, Probe};

const HANDLER_FUNC_FQN: &str = "handler";
/// How often a busy Task yields, so that its usage can be read
const YIELD_INTERVAL: Duration = Duration::from_millis(100);

pub struct ComponentRunStates {
    pub wasi_ctx: WasiCtx,
    pub wasi_http_ctx: WasiHttpCtx,
    pub resource_table: ResourceTable,
    hooks: CountingHooks,
    memory: MemoryMeter,
}

/// Sends requests as by default, counting the bytes of both bodies
struct CountingHooks(Probe);

type Io = Box<dyn Future<Output = Result<(), HttpError>> + Send>;

impl WasiHttpHooks for CountingHooks {
    fn send_request(
        &mut self,
        request: http::Request<WasiBody>,
        options: Option<RequestOptions>,
        _: Io,
    ) -> Box<dyn Future<Output = Result<(http::Response<WasiBody>, Io), HttpError>> + Send> {
        let probe = self.0.clone();
        let request = request.map(|body| probe.count(body).boxed_unsync());

        Box::new(async move {
            let (response, io) = wasmtime_wasi_http::default_send_request(request, options).await?;
            let response = response.map(|body| probe.count(body.boxed_unsync()).boxed_unsync());

            Ok((response, Box::new(io) as Io))
        })
    }
}

/// Advances the epoch of an Engine until dropped. A thread, as busy Tasks may
/// leave no async worker free to do it.
struct Ticker(#[allow(dead_code)] Sender<()>);

impl Ticker {
    fn start(engine: Engine) -> Self {
        let (stop, stopped) = channel();

        thread::spawn(move || {
            while stopped.recv_timeout(YIELD_INTERVAL) == Err(RecvTimeoutError::Timeout) {
                engine.increment_epoch();
            }
        });

        Self(stop)
    }
}

impl WasiView for ComponentRunStates {
    fn ctx(&mut self) -> WasiCtxView<'_> {
        WasiCtxView {
            ctx: &mut self.wasi_ctx,
            table: &mut self.resource_table,
        }
    }
}

impl WasiHttpView for ComponentRunStates {
    fn http(&mut self) -> WasiHttpCtxView<'_> {
        WasiHttpCtxView {
            ctx: &mut self.wasi_http_ctx,
            table: &mut self.resource_table,
            hooks: &mut self.hooks,
        }
    }
}

#[derive(Clone)]
pub struct WasmtimeRuntime {}

impl WasmtimeRuntime {
    pub fn new() -> Self {
        // Fails only if a provider is already installed, which is just as good
        let _ = rustls::crypto::aws_lc_rs::default_provider().install_default();

        Self {}
    }

    pub async fn execute(
        self,
        wasm_module: Bytes,
        input: Bytes,
        addresses: HashSet<SocketAddr>,
        probe: Probe,
    ) -> Result<Value> {
        let mut config = Config::new();
        config
            .wasm_component_model_async(true)
            .wasm_component_model(true)
            .wasm_component_model_async(true)
            .wasm_component_model_more_async_builtins(true)
            .epoch_interruption(true);
        let engine = Engine::new(&config)?;
        let mut linker = Linker::new(&engine);

        // WASI 0.2 and 0.3 interfaces are versioned separately, so both can live in the
        // same linker. This keeps tasks built for `wasm32-wasip2` running next to the
        // ones built for `wasm32-wasip3`.
        wasmtime_wasi::p2::add_to_linker_async(&mut linker)?;
        wasmtime_wasi_http::p2::add_only_http_to_linker_async(&mut linker)?;
        wasmtime_wasi::p3::add_to_linker(&mut linker)?;
        wasmtime_wasi_http::p3::add_to_linker(&mut linker)?;

        let json_value =
            serde_json::from_slice::<Value>(&input).context("Failed to parse input JSON")?;
        let json = serde_json::to_string(&json_value).context("Failed to serialize input JSON")?;
        let wasi = wasi_ctx(addresses, &probe);
        let state = ComponentRunStates {
            wasi_ctx: wasi,
            resource_table: ResourceTable::new(),
            wasi_http_ctx: WasiHttpCtx::new(),
            hooks: CountingHooks(probe.clone()),
            memory: probe.limiter(),
        };
        let mut store = Store::new(&engine, state);
        store.limiter(|state| &mut state.memory);
        store.set_epoch_deadline(1);
        store.epoch_deadline_async_yield_and_update(1);
        let component = Component::from_binary(&engine, &wasm_module)?;
        let _ticker = Ticker::start(engine.clone());
        let (result,) = probe
            .time(async {
                let instance = linker.instantiate_async(&mut store, &component).await?;
                let func = instance.get_typed_func::<(String,), (Result<String, String>,)>(
                    &mut store,
                    HANDLER_FUNC_FQN,
                )?;
                func.call_async(&mut store, (json,)).await
            })
            .await?;

        match result {
            Ok(success) => {
                serde_json::from_str(&success).context("Failed to parse successful output JSON")
            }
            Err(failure) => Err(anyhow::anyhow!("WASM module execution failed: {}", failure)),
        }
    }
}

/// Without any address, TCP and name lookup stay disabled, as by default
fn wasi_ctx(addresses: HashSet<SocketAddr>, probe: &Probe) -> WasiCtx {
    let mut builder = WasiCtx::builder();
    builder.stdout(probe.output()).stderr(probe.output());

    if !addresses.is_empty() {
        builder
            .allow_tcp(true)
            .allow_ip_name_lookup(true)
            .socket_addr_check(move |address, usage| {
                let allowed = match usage {
                    SocketAddrUse::TcpConnect => addresses.contains(&SocketAddr::new(
                        address.ip().to_canonical(),
                        address.port(),
                    )),
                    // Connecting binds to any local address and port first
                    SocketAddrUse::TcpBind => address.ip().is_unspecified() && address.port() == 0,
                    _ => false,
                };

                Box::pin(async move { allowed })
            });
    }

    builder.build()
}
