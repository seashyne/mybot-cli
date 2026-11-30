# mybot desktop

Tauri 2 shell around the `mybot` agent. The Rust side starts the same
`mybot-server` router that `mybot serve` exposes, binds it to an ephemeral
loopback port, and hands the port plus the per-launch token to the React
frontend through the `bootstrap` command. There is no sidecar binary and no
Node runtime in the packaged app.

## Layout

```
src/              React frontend (Vite)
  api.ts          bootstrap, sessions, SSE turn reader
  components/     transcript, tool cards, approval bar, composer
src-tauri/        Tauri shell; embeds mybot-server in-process
```

## Develop

```sh
npm install
npm run tauri dev
```

`npm run tauri dev` starts Vite on port 1420 and opens the window.

## Build

```sh
npm run tauri build
```

Outputs `.deb` under `src-tauri/target/release/bundle/deb/`.
Linux needs `libwebkit2gtk-4.1-dev`, `libgtk-3-dev`, and `libayatana-appindicator3-dev`.

AppImage is not enabled by default: on Ubuntu 26.10 `linuxdeploy-plugin-gtk`
fails copying GLib schemas (`cp: … are the same file`). Add `"appimage"` to
`bundle.targets` on distros where it works, or run the `.deb`.

## Notes

- The session todo list is restored from `GET /api/sessions/{id}` and refreshed
  from the `todos` event after every `todowrite`; the panel sits above the
  composer.
- The header shows the session's `provider/model`; clicking it opens a searchable
  list from `GET /api/models`. Picking one calls `POST /api/sessions/{id}/model`,
  which swaps the provider without dropping the conversation. New sessions reuse
  the current choice.
- `edit` and `write` tool cards show a colorized diff (`+N −M` in the collapsed
  header) from the `diff` field on `tool_call` events; approval prompts render
  the same preview. Reloaded sessions rebuild diffs for `edit` calls only.
- The webview runs on `tauri://localhost`, so the loopback API is wrapped in a
  permissive CORS layer inside the shell. The bearer token is still required.
- The working directory is the process working directory; run the app from the
  project you want the agent to edit.
- `mybot serve` remains the standalone path for other frontends.
