# TaskCraft – notes for later sessions

- Tests: they need Postgres at 127.0.0.1:55433 (user/password taskcraft), like CI:
  `docker run -d --name taskcraft-test-pg -e POSTGRES_USER=taskcraft -e POSTGRES_PASSWORD=taskcraft -e POSTGRES_DB=taskcraft -p 127.0.0.1:55433:5432 postgres:17-alpine`.
  Use `cargo test --workspace --no-fail-fast`; the full run takes more than 5 minutes, so start it in the background and read the log.
  CI also runs `cargo fmt --all --check` and `cargo clippy --workspace --all-targets -- -D warnings`.
- After adding or changing a route, regenerate the API spec with `python3 scripts/gen-openapi.py`; the lib test `spec_covers_every_route` fails otherwise.
- i18n: run `node scripts/i18n.mjs extract`, then add the new keys to web/src/locales/{de,fr,it}.json (append them; don't re-sort the files) and run `node scripts/i18n.mjs check de fr it`.
- Custom fields: read them from the view `project_fields` (a project's own fields plus the workspace's shared ones, `shared` = true), not from `custom_fields WHERE project_id = …`.
- The issue tracker for this repo is GitHub (ortic/TaskCraft). The Agora project management has no TaskCraft project.
- No git identity is set in the environment. Earlier sessions committed with `-c user.name=… -c user.email=…` as the repo owner.
