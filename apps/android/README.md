# mybot android

Compose client for a `mybot serve` instance running on a machine you can reach
over SSH. Android cannot run the Rust agent itself, so the phone only speaks the
HTTP API: sessions, turns as an SSE stream, approvals, and model switching.

## Layout

```
app/src/main/java/ai/mybot/android/
  data/       ConnectionProfile + DataStore, secrets in EncryptedSharedPreferences
  net/        OkHttp API client, SSE frame parser, event JSON
  tunnel/     sshj local port forward with trust-on-first-use host keys
  service/    foreground service that holds a wake + wifi lock during a turn
  ui/         connect, sessions, chat (transcript, tool cards, approvals, todos)
```

## Connect

The connect screen stores one profile:

- **SSH tunnel** (default): the app opens a local forward `127.0.0.1:<localPort>`
  to `<remoteHost>:<remotePort>` on the SSH server and talks to the API through
  it. Host keys are pinned on first use; a mismatch fails the connection.
- **Direct**: the app talks to `http://<host>:<port>` with no tunnel.

Either way the `mybot` bearer token is required. Start the server with a stable
token so the phone stores it once:

```sh
mybot serve --port 8787 --token "$(cat ~/.mybot/token)"
```

## Build

Needs JDK 17+ and the Android SDK (platform 36). `local.properties` must point
`sdk.dir` at the SDK.

```sh
JAVA_HOME=/path/to/jdk ./gradlew :app:assembleDebug
JAVA_HOME=/path/to/jdk ./gradlew :app:testDebugUnitTest
```

The debug APK lands in `app/build/outputs/apk/debug/`. Install it with
`adb install -r app/build/outputs/apk/debug/app-debug.apk`.

## Notes

- The tunnel reconnects by itself. sshj sends a keep-alive every 15 s and kills
  the transport after three unanswered probes; a 5 s watchdog checks the
  transport and redials with a growing delay — 1 s, 2 s, 4 s, 8 s, 16 s — and
  reports `reconnecting (attempt N)…` in the chat header. The forwarder thread
  ending (a local socket error) triggers the same path. After five failures the
  header shows `failed: …` with a Reconnect button. A manual disconnect, or
  switching the profile to direct, stops the retries.
- A turn runs in a foreground service with a wake lock and a high-performance
  wifi lock, so the stream survives the screen turning off. The notification's
  stop action cancels the turn.
- Cancelling uses `POST /api/sessions/{id}/cancel`, so the client never needs
  the internal turn id.
- Tool cards show the `diff` field from `tool_call` events; the parser mirrors
  `apps/desktop/src/diff.ts` so both clients color a diff identically.
- Session todos come from `GET /api/sessions/{id}` and are refreshed by the
  `todos` event, matching the desktop app.
- Model switching calls `POST /api/sessions/{id}/model` from the chat header.
- Unit tests cover the SSE assembler, diff parser, tunnel validation, and the
  turn reducer; everything else needs a device.
