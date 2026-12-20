"""Game gateway skeleton.

For now this only accepts TCP connections and logs every byte the client sends,
so the gateway handshake can be observed and reimplemented.
"""
from __future__ import annotations

import asyncio
import datetime
import logging
import os

from .config import Config

log = logging.getLogger("tinsley.gateway")


class Gateway:
    def __init__(self, cfg: Config):
        self.cfg = cfg
        self.log_dir = os.path.join(cfg.data_dir, "logs")
        os.makedirs(self.log_dir, exist_ok=True)
        self.session_no = 0

    async def handle(self, reader: asyncio.StreamReader, writer: asyncio.StreamWriter) -> None:
        self.session_no += 1
        peer = writer.get_extra_info("peername")
        stamp = datetime.datetime.now().strftime("%Y%m%d-%H%M%S")
        dump_path = os.path.join(self.log_dir, f"gate-{stamp}-{self.session_no}.bin")
        log.info("connection #%d from %s", self.session_no, peer)
        total = 0
        with open(dump_path, "wb") as dump:
            try:
                while True:
                    data = await reader.read(65536)
                    if not data:
                        break
                    total += len(data)
                    dump.write(data)
                    dump.flush()
                    log.info("#%d recv %d bytes: %s", self.session_no, len(data), data[:128].hex())
            except (ConnectionResetError, asyncio.IncompleteReadError) as exc:
                log.info("#%d reset: %s", self.session_no, exc)
            finally:
                try:
                    writer.close()
                    await writer.wait_closed()
                except Exception:
                    pass
        log.info("connection #%d closed after %d bytes -> %s", self.session_no, total, dump_path)

    async def start(self) -> asyncio.AbstractServer:
        server = await asyncio.start_server(self.handle, self.cfg.gate_host, self.cfg.gate_port)
        log.info("gateway listening on %s:%d", self.cfg.gate_host, self.cfg.gate_port)
        return server
