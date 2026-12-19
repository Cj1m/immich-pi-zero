# Upstream e2e harness patches

These patches are applied to a fresh checkout of Immich at the version this
server reports (`python3 e2e/immich_version.py`). The upstream test files under
`e2e/src/specs/` are left unchanged.

## `e2e/src/utils.ts`

- `resetDatabase`, `connectDatabase`, `createFace`, and `setPersonThumbnail` talk
  to this server's SQLite file through `e2e/sqlite_bridge.py`. Upstream uses
  Postgres on port 5435.
- After a reset that clears `user`, the bridge recreates the bootstrap admin
  (`admin@immich.cloud` / `password`) because this server creates the first
  admin from the environment and does not implement `POST /api/auth/admin-sign-up`.
- `adminSetup` logs in when signup is unavailable.
- `waitForWebsocketEvent` continues after at most 400 ms. This server finishes
  an upload before the HTTP response and does not emit `on_upload_success`.
- `testAssetDirInternal` is the host path of `e2e/test-assets`, because the
  server runs on the host rather than in the upstream container.
- `putFile`, `putTextFile`, `move`, `copyFolder`, `deleteFile`, `deleteFolder`,
  `truncateFolder`, and `mkFolder` operate on the local filesystem. `/data/...`
  is rewritten onto `IMMICH_DATA_DIR`.

## `e2e/vitest.config.ts` and `e2e/vitest.maintenance.config.ts`

- Docker Compose global setup is disabled. The harness starts this server.
- Retries are 0 so a parity run finishes in reasonable time and each failure is
  recorded once.
- `e2e/summarize.py` appends a stable `[n]` index when several cases share one
  title. Upstream `it.each` rows that do not interpolate the case would
  otherwise collapse into a single baseline id.

## `e2e/playwright.config.ts`

- The Compose `webServer` block is removed. The harness serves the bundled web
  UI from this server.
- Retries are 0 for the same reason as Vitest.

## Auth proxy

This server accepts a session only from the `immich_access_token` cookie. The
upstream suite sends `Authorization: Bearer`. `e2e/auth_proxy.mjs` listens on
port 2285 and copies a Bearer token onto that cookie before forwarding to the
server on port 2287. WebSocket upgrades are forwarded the same way.

## Hosts and processes started by the harness

- `e2e-auth-server` is mapped to `127.0.0.1` so OAuth tests can keep using
  `http://e2e-auth-server:2286`.
- The official `@immich/e2e-auth-server` from the same Immich tag listens on
  port 2286.
- Originals are sealed with AES-256-GCM and stored in the same S3-compatible
  container CI already uses (`pgsty/silo`).
