# Network access

Tasks can make HTTP requests. Other protocols, such as SMTP or SFTP, need a TCP connection,
which a Task can only open to the endpoints it was granted.

```bash
wasmq network allow demo/send_email@0.1.0 smtp.example.com:587
wasmq network list
wasmq network revoke demo/send_email@0.1.0 smtp.example.com:587
wasmq network revoke demo/send_email@0.1.0   # every endpoint
```

Load the Task before granting it access. These commands work on the local files, so they must
run on the same machine as wasmq. Grants are kept in `~/.wasmq/network.json`.

- A grant is for an exact version and the SHA-256 of its module. If another module is found
  under that version, its Jobs fail until the grant is revoked and made again.
- Each attempt reads the current grants.
- A name is resolved before each attempt. A server whose addresses change between that and the
  Task's own lookup is refused, and the attempt fails.
- A name never reaches a loopback, private or link-local address. Grant the IP itself for that,
  such as `127.0.0.1:1025`.
- A Task with a grant can look up any name. UDP and listening for connections are not available.
- Grants don't restrict HTTP, which stays unrestricted.
