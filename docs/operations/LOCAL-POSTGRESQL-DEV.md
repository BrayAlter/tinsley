# Local PostgreSQL development foundation

Status: G2 isolated development installation and configuration. This is not a
production deployment, public endpoint or Launcher installer.

## Detected baseline

Verified before installation on the development host:

- No `psql`, `pg_ctl`, `initdb` or `postgres` executable on `PATH`.
- No PostgreSQL Windows service, running `postgres` process, registry
  installation entry, or listener on ports 5432/5433/5434/5435/55432.
- No WSL distribution installed.
- `winget` lists PostgreSQL 17.12-4 and 18.7-4 packages.

## Existing-instance detection

`python tools/db/detect_postgres.py` performs a read-only check for PostgreSQL
on `PATH`, common Windows install directories, Windows services, running
processes, loopback ports and WSL distributions. It never starts, installs or
modifies anything and never prints credentials. If it reports an existing
instance, connect to it with compatible settings or use a separate dedicated
development database; do not overwrite its data directory, roles or databases.
This detection script is the intended baseline for future Launcher automation.

## Isolated development installation

PostgreSQL 17.12 was installed as a portable, user-owned development cluster
outside the repository:

- Download archive: `postgresql-17.12-4-windows-x64-binaries.zip` from the EDB
  PostgreSQL binary distribution, SHA-256
  `a8cc32b7b87f849fe02f53a07a08f5f3fea1941bd607d347f1454e0502806a08`.
- Binaries: `$HOME/tinsley-dev/postgresql/pgsql/bin`.
- Cluster data: `$HOME/tinsley-dev/pgdata` (initialized with
  `--data-checksums`, UTF8, locale C, SCRAM-SHA-256).
- Listener: `127.0.0.1:55432` only (`listen_addresses = '127.0.0.1'`, `ssl = off`).
- Logs: `$HOME/tinsley-dev/pg.log`.
- Local credentials: generated random secrets in
  `$HOME/tinsley-dev/secrets/dev-secrets.json` (outside the repository,
  gitignored by location, never printed or committed).
- No service was registered; start/stop is explicit local `pg_ctl`.

The portable binaries are also the guided-installation baseline for future
local packaging: detect an existing PostgreSQL instance first, connect to it
if compatible, or extract a user-local portable cluster without creating a
second database engine. Do not introduce SQLite as a permanent backend.

## Roles and database

`tools/db/provision_dev.py` provisions the fresh isolated cluster and refuses
to overwrite existing Tinsley roles or databases:

- `tinsley_migrator`: database/schema/table owner, migration runner only.
- `tinsley_server`: game/account server role, CRUD on `game`, `ops` and
  `access` foundation tables, read-only active Welcome template tables.
- `tinsley_blueprint`: Blueprint role, read-only game views, CRUD on `admin`,
  read-only `ops` views; no writes to `game` base tables and no DDL.
- `tinsley_backup`: login role with `pg_read_all_data` for logical backups.
- Database: `tinsley_dev`.
- Public schema create/privileges are revoked; application roles cannot run
  DDL.

Run provisioning only against a fresh isolated cluster:

```bash
python tools/db/provision_dev.py \
  --secrets-file $HOME/tinsley-dev/secrets/dev-secrets.json \
  --psql $HOME/tinsley-dev/postgresql/pgsql/bin/psql.exe \
  --port 55432
```

The script checks for existing `tinsley_*` roles or `tinsley_dev` and exits
without changing anything if they exist.

## Start/stop and health checks

```bash
export PATH="$HOME/tinsley-dev/postgresql/pgsql/bin:$PATH"
pg_ctl -D $HOME/tinsley-dev/pgdata -l $HOME/tinsley-dev/pg.log start
pg_isready -h 127.0.0.1 -p 55432
pg_ctl -D $HOME/tinsley-dev/pgdata stop
```

Connection strings use `sslmode=disable` only for this loopback development
cluster and are supplied through environment variables or the local secrets
file, never committed. Example environment variable names for development and
tests: `TINSLEY_DATABASE_URL` (server role), `TINSLEY_TEST_MIGRATOR_URL`,
`TINSLEY_TEST_SERVER_URL`, `TINSLEY_TEST_BLUEPRINT_URL`.

## Migrations and health

Migrations live in `crates/tinsley-store/migrations/` and are applied by the
`tinsley_migrator` role through the store migrator binary (SQLx versioned
ledger). Application roles verify the expected schema version at startup and
fail closed on mismatch. Health checks report connectivity, schema version,
migration state and role-based access status without returning connection
strings or secrets.

## Backup and restore

Account snapshots (snapshot v2) are separate from full PostgreSQL logical
backups. Full backup/restore foundation uses `pg_dump` custom format and
`pg_restore` into a new scratch database with checksum and table/row-count
verification; see `docs/operations/SNAPSHOT-V2-AND-RECOVERY.md` and
`tools/db/backup_restore.py`. Never restore over `tinsley_dev` or any existing
database.

## Security boundaries and limitations

- Loopback bind and no public exposure are intentional; PostgreSQL is not
  reachable from other hosts with this configuration.
- This is a development foundation, not a hardened production deployment.
  TLS, rotation, OS-level service supervision, retention schedules and
  measured RPO/RTO drills remain future work.
- Existing-instance detection is documented and scripted only for this
  development path; full Launcher installation automation is outside G2.
- No credentials, connection strings or database URLs are committed to the
  repository.
