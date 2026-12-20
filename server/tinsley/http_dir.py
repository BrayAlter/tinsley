"""HTTP directory server.

Serves the endpoints the client queries before it connects to the gateway:

* ``GET /query_client_url``  - global URL lookup (replaces the official global URL service)
* ``GET /server_info``       - directory record list (replaces the official dir service)
* ``GET /1.0/Release/queryversionres`` - hot update manifest (empty = no update)
* ``GET /1.0/Release``       - in-game notices (empty)
"""
from __future__ import annotations

import json
import logging
import os
import time

from aiohttp import web

from .config import Config

log = logging.getLogger("tinsley.http")


REGION_WORLDS = {
    "CN": (975, "CN"),
    "NA": (979, "Americas"),
    "ASIA": (976, "Asia"),
    "EU": (978, "Europe"),
    "HMT": (977, "HK,MO,TW"),
}


def make_app(cfg: Config) -> web.Application:
    app = web.Application()

    def client_url_payload() -> dict:
        urls = {
            "AnnouncementUrl": cfg.base_url,
            "GachaRecordUrl": f"{cfg.base_url}/gacha/redirect",
            "HotUpdateUrl": cfg.base_url,
            "ServerUrl": f"{cfg.base_url}/server_info",
        }
        regions = {}
        for region, (world_id, name) in REGION_WORLDS.items():
            if region == cfg.region:
                world_id, name = cfg.world_id, cfg.world_name
            regions[region] = {"urls": dict(urls), "worlds": [{"world": world_id, "name": name}]}
        data = {
            "configured": True,
            "audit": False,
            "area": cfg.region,
            "ea": False,
            "region": "glb_release",
            "urls": regions,
        }
        return {"ReqResult": "OK", "ErrorCode": "", "Ext": "", "Data": data}

    async def query_client_url(request: web.Request) -> web.Response:
        log.info("query_client_url %s", request.query_string)
        return web.json_response(client_url_payload())

    async def server_info(request: web.Request) -> web.Response:
        log.info("server_info %s", request.query_string)
        record = {
            "world_id": str(cfg.world_id),
            "name": cfg.world_name,
            "branch": cfg.branch,
            "tag": cfg.tag,
            "status": 1,
            "private": 0,
            "addr": {"ip": cfg.public_host, "port": cfg.gate_port},
            "addrs": [{"ip": cfg.public_host, "port": cfg.gate_port}],
            "udp_port": cfg.udp_port,
            "region": cfg.region,
        }
        return web.json_response({"server_info": [record]})

    manifest_path = os.path.join(cfg.data_dir, "manifest.json")
    paks_dir = os.path.join(cfg.game_saved_dir, "PersistentDownloadDir", "Paks") if cfg.game_saved_dir else ""
    fast_cache = os.path.join(cfg.game_saved_dir, "FastCheckCache", "fast_check_cache.json") if cfg.game_saved_dir else ""

    def manifest_is_safe(entry: dict) -> tuple[bool, str]:
        """Refuse to serve a manifest that does not exactly cover local files.

        The client deletes every local package that is missing from the
        manifest ("extra") and every package whose hash mismatches, so a
        manifest that disagrees with disk is destructive.  Only possible when
        the client's Saved directory is configured on this machine.
        """
        if not paks_dir or not os.path.isdir(paks_dir):
            return True, "local guard disabled"
        listed = {e["filename"]: e["size"] for e in entry.get("fileinfo", [])}
        seen = 0
        for d in os.listdir(paks_dir):
            dp = os.path.join(paks_dir, d)
            if not os.path.isdir(dp):
                continue
            for f in os.listdir(dp):
                fp = os.path.join(dp, f)
                if not os.path.isfile(fp):
                    continue
                seen += 1
                if f not in listed:
                    return False, f"local file not listed: {d}/{f}"
                if listed[f] != os.path.getsize(fp):
                    return False, f"size mismatch: {d}/{f}"
        if seen != len(listed):
            return False, f"count mismatch: local={seen} manifest={len(listed)}"
        return True, "ok"

    async def queryversionres(request: web.Request) -> web.Response:
        log.info("queryversionres %s", request.query_string)
        # The C++ startup-update stage sends no uuid and only looks for StartUp
        # urgent patches; it is happy with an empty Data array. The Lua
        # version-update stage (uuid=HotUpdate_User) needs the full manifest.
        if "uuid" in request.query and os.path.exists(manifest_path):
            with open(manifest_path, "rb") as f:
                payload = json.loads(f.read())
            entry = payload["Data"][0]
            ok, why = manifest_is_safe(entry)
            if not ok:
                log.error("refusing to serve manifest: %s", why)
                return web.json_response({"ReqResult": "OK", "ErrorCode": "", "Ext": "", "Data": []})
            # Force the full-MD5 local check: with a fast-check cache whose
            # completed_version matches the manifest version the client uses a
            # sampled xxh3 hash that does not match full-file hashes and then
            # deletes the packages.
            try:
                if fast_cache and os.path.exists(fast_cache):
                    os.remove(fast_cache)
                    log.info("removed fast_check_cache.json before serving manifest")
            except OSError as exc:
                log.error("could not remove fast check cache: %s", exc)
            return web.json_response(payload)
        return web.json_response({"ReqResult": "OK", "ErrorCode": "", "Ext": "", "Data": []})

    async def notices(request: web.Request) -> web.Response:
        log.info("notice %s", request.query_string)
        return web.json_response({"code": 20000, "ret": {"data": []}})

    async def gacha_redirect(request: web.Request) -> web.Response:
        return web.Response(status=200, text="ok")

    async def catch_all(request: web.Request) -> web.Response:
        log.warning("unhandled HTTP %s %s", request.method, request.path_qs)
        return web.json_response({"ReqResult": "OK", "ErrorCode": "", "Ext": "", "Data": []})

    app.router.add_get("/query_client_url", query_client_url)
    app.router.add_get("/1.0/Release/query_client_url", query_client_url)
    app.router.add_get("/server_info", server_info)
    app.router.add_get("/1.0/Release/server_info", server_info)
    app.router.add_get("/1.0/Release/queryversionres", queryversionres)
    app.router.add_get("/1.0/Release", notices)
    app.router.add_get("/gacha/redirect", gacha_redirect)
    app.router.add_route("*", "/{tail:.*}", catch_all)
    return app


def run_http(cfg: Config) -> None:
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(name)s %(levelname)s %(message)s")
    web.run_app(make_app(cfg), host=cfg.http_host, port=cfg.http_port, print=None)
