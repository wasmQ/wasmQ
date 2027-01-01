# Kubernetes

wasmq has a Helm chart, published to GitHub Container Registry with each release.

## Requirements

- A Kubernetes cluster with amd64 nodes (the image is not built for arm64)
- Helm 3.8 or newer
- `kubectl`, and the `wasmq` CLI on your machine

## Install

Pick a version from the [releases page](https://github.com/wasmQ/wasmQ/releases) and drop the
leading `v`:

```bash
helm install wasmq oci://ghcr.io/wasmq/charts/wasmq \
    --version <version> \
    --namespace wasmq --create-namespace

kubectl --namespace wasmq rollout status deployment/wasmq
```

To install from a checkout of the repository instead:

```bash
helm install wasmq ./charts/wasmq --namespace wasmq --create-namespace
```

This uses the `latest` image.

### Private packages

If the chart and image packages are private, create a classic personal access token with
`read:packages`. Log Helm in, and give the cluster a pull secret:

```bash
helm registry login ghcr.io --username <github-username>

kubectl create namespace wasmq
kubectl --namespace wasmq create secret docker-registry ghcr \
    --docker-server=ghcr.io \
    --docker-username=<github-username> \
    --docker-password=<token>
```

Then add `--set 'imagePullSecrets[0].name=ghcr'` to `helm install`.

## Connect

The CLI talks to `localhost:9276`, so forward that port and keep the command running:

```bash
kubectl --namespace wasmq port-forward service/wasmq 9276:9276
```

Stop any local wasmq first, as it uses the same port. In another terminal:

```bash
wasmq status
wasmq task load --id wasmq/http@0.1.0 ./http.wasm
wasmq ui
```

See the [Quick Start](./quick_start.md) to build the example Task and create Jobs.

## Secrets

`wasmq secret` commands work on local files, so run them inside the pod:

```bash
kubectl --namespace wasmq exec -it deployment/wasmq -- /opt/wasmq secret set api_key
kubectl --namespace wasmq exec deployment/wasmq -- /opt/wasmq secret grant api_key wasmq/http@0.1.0
```

Read [Secrets](./secrets.md) before you use them.

## Configuration

Set values with `--set`, or put them in a file and pass it with `--values`.

| Value                       | Default                | Description                               |
| --------------------------- | ---------------------- | ----------------------------------------- |
| `image.repository`          | `ghcr.io/wasmq/wasmq`  | Image to run                              |
| `image.tag`                 | Chart's `appVersion`   | Image tag                                 |
| `image.pullPolicy`          | `IfNotPresent`         | Image pull policy                         |
| `imagePullSecrets`          | `[]`                   | Pull secrets for a private registry       |
| `service.type`              | `ClusterIP`            | Service type                              |
| `service.port`              | `9276`                 | Service port                              |
| `persistence.enabled`       | `true`                 | Keep data in a volume                     |
| `persistence.storageClass`  | `""`                   | Storage class, or the cluster's default   |
| `persistence.accessMode`    | `ReadWriteOnce`        | Access mode of the volume                 |
| `persistence.size`          | `1Gi`                  | Size of the volume                        |
| `persistence.existingClaim` | `""`                   | Use a claim which already exists          |
| `resources`                 | `{}`                   | Resource requests and limits              |
| `nodeSelector`              | `{}`                   | Node selector                             |
| `tolerations`               | `[]`                   | Tolerations                               |
| `affinity`                  | `{}`                   | Affinity                                  |
| `podAnnotations`            | `{}`                   | Annotations of the pod                    |

## Data

Jobs (in SQLite), tasks, secrets and the secrets key are kept in one volume. Use block storage:
SQLite is unreliable on network filesystems such as NFS. The chart always runs a single replica.

**Anyone who can read the volume can read every secret**, as it holds both the secrets and their
key. Back it up with that in mind.

## Exposing wasmq

**The HTTP API has no authentication.** Keep the Service as `ClusterIP`. Other pods in the cluster
can still reach it, so restrict them with a NetworkPolicy if you don't trust them.

## Upgrade

```bash
helm upgrade wasmq oci://ghcr.io/wasmq/charts/wasmq --version <version> \
    --namespace wasmq --reuse-values
```

wasmq is unavailable while the pod is replaced.

## Uninstall

```bash
helm uninstall wasmq --namespace wasmq
```

The volume is kept, and is used again if you reinstall with the same release name and namespace.

Deleting it **permanently** destroys all Jobs, Tasks, secrets and the secrets key:

```bash
kubectl --namespace wasmq delete pvc wasmq
```
