<div align="center">
  <h1><code>wasmq</code></h1>
  <small>Job Queue for Rust applications powered by WASM</small>
</div>

<br />

<p align="center" dir="auto">
    <img src="assets/earlydev.svg" alt="Early development notice"/>
</p>

## Installation

### Install Script

On Linux (x64 and arm64, glibc 2.39 or newer) and macOS (Apple Silicon), install the latest release with:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://raw.githubusercontent.com/wasmQ/wasmQ/main/install.sh | sh
```

The script checks the download against its published SHA-256 checksum and installs `wasmq` to `~/.local/bin`.
Set `WASMQ_INSTALL_DIR` to install it elsewhere, or `WASMQ_VERSION` to install a specific release tag:

```bash
curl --proto '=https' --tlsv1.2 -sSf https://raw.githubusercontent.com/wasmQ/wasmQ/main/install.sh | WASMQ_INSTALL_DIR=/opt/bin WASMQ_VERSION=<tag> sh
```

### Docker

A Docker image is available as well. You can pull it from GitHub Container Registry.

```bash
docker pull ghcr.io/wasmq/wasmq:latest
```

```bash
docker run -p 9276:9276 ghcr.io/wasmq/wasmq
```

Then use `wasmq` CLI as regularly. `wasmq` CLI will perform requests to the `wasmq`
server running inside the Docker container.

#### Troubleshooting

##### Error response from daemon "denied"

If you are getting:

```bash
docker pull ghcr.io/wasmq/wasmq:latest
Error response from daemon: Head "https://ghcr.io/v2/wasmq/wasmq/manifests/latest": denied: denied
```

This is likely to be related to GHCR Credentials in your environment.
You can fix this by logging out using the following command:

```bash
docker logout ghcr.io
```

### Helm

Install on Kubernetes with the chart published to GitHub Container Registry, replacing `<version>`
with a release version without the leading `v`:

```bash
helm install wasmq oci://ghcr.io/wasmq/charts/wasmq --version <version>
```

See [Kubernetes](docs/src/kubernetes.md) to connect, configure and uninstall.

### GitHub Releases

You can also download precompiled binaries from the [GitHub Releases](https://github.com/wasmQ/wasmQ/releases) page.

## Network access

Tasks need a grant to open TCP connections, for protocols such as SMTP or SFTP. See
[Network access](docs/src/network.md).

## Secrets

Jobs can refer to API keys and passwords by name instead of storing them. See
[Secrets](docs/src/secrets.md), including what this does not protect against.

## Development

### Pre-requisites

- Rust toolchain (_stable_): Install Rust using [rustup](https://rustup.rs/).
- Wasm target: Use `rustup target add wasm32-wasip3` to build the example tasks.
- SQLx CLI: Use `cargo install sqlx-cli` to install the SQLx CLI tool.

## License

This project is licensed under the MIT License - see the [LICENSE-MIT](LICENSE-MIT.md) file for details.
This project is also licensed under the Apache License 2.0 - see the [LICENSE-APACHE](LICENSE-APACHE.md) file for details.
