# Secrets

Jobs can refer to a secret, such as an API key, by name. Its value is looked up in memory right
before each attempt, so the job keeps only the name.

## Setup

There is nothing to set up. Secrets are kept encrypted in `~/.wasmq/secrets.age`. The first
`wasmq secret set` also creates the key which encrypts them, an
[age](https://age-encryption.org) identity readable only by you, in:

```
~/.config/wasmq/wasmq.key
```

**Back this file up.** Losing it loses every secret, and wasmq never replaces it once there are
secrets. Anyone who can read it and `secrets.age` can read every secret.

To keep the key elsewhere, set its absolute path, which must be outside of `~/.wasmq`:

```bash
export WASMQ_SECRETS_KEY_FILE="$HOME/wasmq/secrets/wasmq.key"
```

Set it for both `wasmq run` and the `wasmq secret` commands. The key is created there if there
are no secrets yet. A key made with `age-keygen` works too.

## Managing secrets

```bash
wasmq secret set api_key              # prompts without echo
wasmq secret set api_key < key.txt    # or reads stdin, dropping the last line break
wasmq secret list                     # names only
wasmq secret rm api_key               # also removes its grants
```

Names may have letters, digits, `_`, `-` and `.`. No command or API endpoint shows a value.
These commands work on the local files, so they must run on the same machine as wasmq.

## Granting

A Task can't use a secret until it's granted, for an exact version:

```bash
wasmq secret grant api_key wasmq/http@0.1.0
wasmq secret revoke api_key wasmq/http@0.1.0
```

## Using a secret in a Job

Any value in the arguments, at any depth, can be `"$secret.NAME"`:

```bash
wasmq job new \
    --name greet \
    --task wasmq/http@0.1.0 \
    --args '{"api_url": "https://httpbin.org/post", "data": {"key": "$secret.api_key"}}' \
    --scheduled-at 3s
```

Use single quotes, so your shell doesn't expand `$secret`.

- The whole string must be the reference: `"Bearer $secret.api_key"` is passed as it is. Store the
  complete value as the secret instead.
- Every string starting with `$secret.` is a reference. There's no way to escape it.
- The value is always a string, and Tasks need no changes.
- Each attempt reads the current value and grants, so rotations and revocations apply to retries.
- A missing or ungranted secret fails the attempt with an error which names it.
- `wasmq task run` doesn't resolve references.

## Docker

The data and the key are in separate directories, so keep each in its own volume. **Without the
second volume, the key is lost when the container is removed, and the secrets with it.**

```bash
docker run -d --name wasmq \
    -p 127.0.0.1:6283:6283 \
    -v wasmq-data:/root/.wasmq \
    -v wasmq-key:/root/.config/wasmq \
    ghcr.io/wasmq/wasmq

docker exec -it wasmq /opt/wasmq secret set api_key
```

## Limits

**A Task which was granted a secret can send it anywhere.** Tasks have unrestricted outbound HTTP
access. Only grant secrets to Tasks whose code you trust.

**Redaction does not protect against a malicious Task.** wasmq replaces values with `[REDACTED]`
in results, errors and logs, to prevent accidents. It finds a value as it is, or escaped as a JSON
or Rust string. It doesn't find it encoded (Base64, URL encoding), split, truncated, reversed or
changed in any other way. Very short values also redact unrelated text which matches them.

**The HTTP API has no authentication, and wasmq listens on every network interface.** Anyone who
can reach port 6283 can create a Job which uses a secret with a Task it's granted to, choosing
the other arguments, such as the URL the `http` example Task sends it to. They can also load a
Task under a granted name which has none loaded yet. Restrict access to the port, and load a Task
before granting to it.

Values which are written directly into Job arguments are still stored as plain text. Jobs created
before you started using references keep theirs.
