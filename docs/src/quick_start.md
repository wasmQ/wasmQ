# Quick Start

Welcome to the "wasmq" quick start guide.
"wasmq" is a Job Queue inspired on solutions like Sidekiq
from Ruby and Celery from Python.

Job Queues are useful for scheduling a piece of logic to be
executed asynchronously on a desired point on time.

For instance you might want to send a reminder email to a
user in eleven months to remind it to renew a subscription.

You could also use the Job Queue to offload your server's
with background tasks.

For instance, you could perform an AI model analysis process
in the background instead of blocking your server's thread.

## Requirements

- `wasmq`: The wasmq CLI and server
- `just`: Command runner used for convenience
- Rust _stable_ with the `wasm32-wasip3` target: `rustup target add wasm32-wasip3`

## Building an example task

Tasks are unit of logic used to define workflows in wasmq.

As of today wasmq supports Task written in Rust and compiled to WebAssembly (Wasm) format,
in the future other languages and formats may be supported.

The following task performs an HTTP request to a given URL with given data.

```bash
just build-task http
```

This will compile the example HTTP task located at `task/http` into WebAssembly format and copy
the output file to the current directory.

Tasks target WASI 0.3 (`wasm32-wasip3`) by default. Tasks built for WASI 0.2 (`wasm32-wasip2`)
are supported as well, pass the target to build one:

```bash
just build-task sum wasm32-wasip2
```

## Starting the wasmq server

Run a wasmq instance, you can either run it in Docker or locally.

### Docker

```bash
docker pull ghcr.io/wasmq/wasmq:latest
docker run -p 6283:6283 ghcr.io/wasmq/wasmq
```

> You can find more details on the GitHub's Docker
> container [summary page](https://github.com/wasmQ/wasmQ/pkgs/container/wasmq).

### Locally

Binaries for `wasmq` are published as part of the GitHub
Action workflow for Release.

Visit the [releases page](https://github.com/wasmQ/wasmQ/releases) for more details.

```bash
wasmq run
```

This keeps wasmq in the foreground. To run it in the background instead:

```bash
wasmq run --detach
```

The command returns once wasmq is ready. Logs are written to `~/.wasmq/logs/wasmq.log`.

```bash
wasmq status
wasmq stop
```

> Only one instance can run at a time per user.

## Register the Task in wasmq's Task Repository

In order to have the wasmq Task reachable it must be registered in wasmq's Task Repository.

The `task` directory from the GitHub's repository contains
example tasks. A HTTP task in included which is used for
performing HTTP requests.

```bash
wasmq task load --id wasmq/http@0.1.0 ./http.wasm
```

> Tasks are named with a namespace, task name and version.
> On this example we are storing a task `http` under
> the `wasmq` namespace.

## Create a Job

A Job is the definion of time and arguwents to execute a `Task`
on a desired moment of time with the desired arguments.

The following command creates a Job that will perform an HTTP POST
request to `https://httpbin.org/post`

```bash
wasmq job new \
    --name greet \
    --args "{\"api_url\": \"https://httpbin.org/post\",\"data\": {\"sample_key\": \"sample_value\"}}" \
    --task leo/http@0.1.0 \
    --scheduled-at 3s
```

## List Jobs

Run the following command to list all Jobs registered in wasmq:

```bash
wasmq job ls -a
```

This will list all jobs and its status.

To browse jobs interactively, open the terminal UI. It connects to the running
instance and refreshes by itself:

```bash
wasmq ui
```

## Inspect a Job

You can inspect on a Job's result, status and more details by using
the `view` subcommand along with the Job ID obtained from the previous command:

```bash
wasmq job view <JOB_ID>
```

## Congratulations!

You have created your first wasmq Job!
