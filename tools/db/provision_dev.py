#!/usr/bin/env python3
"""Provision an isolated local Tinsley development PostgreSQL cluster.

This script is for a fresh, isolated development database only. It never
overwrites an existing role or database: if a target role/database already
exists it stops and reports it. Passwords are read from a local secrets JSON
file outside the repository and are never printed or written into SQL history.
"""
from __future__ import annotations

import argparse
import json
import os
import pathlib
import subprocess
import sys


def psql(psql_exe: str, host: str, port: int, user: str, password: str, db: str, sql: str) -> subprocess.CompletedProcess:
    env = os.environ.copy()
    env["PGPASSWORD"] = password
    env["PGOPTIONS"] = "-c client_min_messages=warning"
    return subprocess.run(
        [psql_exe, "-h", host, "-p", str(port), "-U", user, "-d", db, "-v", "ON_ERROR_STOP=1", "-X", "-q", "-t", "-A"],
        input=sql,
        text=True,
        capture_output=True,
        env=env,
    )


def main() -> int:
    ap = argparse.ArgumentParser()
    ap.add_argument("--secrets-file", required=True)
    ap.add_argument("--psql", default="psql")
    ap.add_argument("--host", default="127.0.0.1")
    ap.add_argument("--port", type=int, default=55432)
    args = ap.parse_args()

    data = json.loads(pathlib.Path(args.secrets_file).read_text(encoding="utf-8"))
    su = data["roles"]["superuser"]
    db = data["database"]

    # Check existing inventory before creating anything (no overwrite).
    check_sql = f"""
SELECT 'ROLE:' || rolname FROM pg_roles WHERE rolname LIKE 'tinsley_%' AND rolname <> '{su["name"]}' ORDER BY rolname;
SELECT 'DB:' || datname FROM pg_database WHERE datname = '{db}';
"""
    r = psql(args.psql, args.host, args.port, su["name"], su["password"], "postgres", check_sql)
    if r.returncode != 0:
        print("error: could not connect as superuser:", r.stderr.strip(), file=sys.stderr)
        return 2
    existing = [line.strip() for line in r.stdout.splitlines() if line.strip()]
    if existing:
        print("refusing to overwrite existing Tinsley roles/database:")
        for line in existing:
            print(" ", line)
        return 3

    role_names = {k: v["name"] for k, v in data["roles"].items()}
    stmts = []
    for key in ("migrator", "server", "blueprint", "backup"):
        role = data["roles"][key]
        pw = role["password"].replace("'", "''")
        stmts.append(
            f"CREATE ROLE {role['name']} LOGIN PASSWORD '{pw}' NOSUPERUSER NOCREATEDB NOCREATEROLE NOINHERIT;"
        )
    stmts.append("REVOKE ALL ON SCHEMA public FROM PUBLIC;")
    stmts.append(f"CREATE DATABASE {db} OWNER {role_names['migrator']} ENCODING 'UTF8' TEMPLATE template0;")
    stmts.append(f"REVOKE ALL ON DATABASE {db} FROM PUBLIC;")
    for key in ("migrator", "server", "blueprint", "backup"):
        stmts.append(f"GRANT CONNECT ON DATABASE {db} TO {role_names[key]};")
    stmts.append(f"GRANT pg_read_all_data TO {role_names['backup']};")
    sql = "\n".join(stmts) + "\n"

    # Run role creation against postgres, database creation must be outside transaction (autocommit).
    r = psql(args.psql, args.host, args.port, su["name"], su["password"], "postgres", sql)
    if r.returncode != 0:
        print("provisioning failed:", r.stderr.strip(), file=sys.stderr)
        return 1

    # Apply per-database revokes/grants inside the new database.
    db_sql = f"REVOKE ALL ON SCHEMA public FROM PUBLIC;\nGRANT USAGE ON SCHEMA public TO {role_names['migrator']};\n"
    r = psql(args.psql, args.host, args.port, su["name"], su["password"], db, db_sql)
    if r.returncode != 0:
        print("database grant setup failed:", r.stderr.strip(), file=sys.stderr)
        return 1
    print("provisioned roles:", ", ".join(role_names[k] for k in ("migrator", "server", "blueprint", "backup")))
    print("provisioned database:", db)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
