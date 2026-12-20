"""Start the local development server (HTTP directory + gateway)."""
from __future__ import annotations

import asyncio
import logging

from aiohttp import web

from tinsley.config import DEFAULT as cfg
from tinsley.gateway import Gateway
from tinsley.http_dir import make_app


async def main() -> None:
    logging.basicConfig(level=logging.INFO, format="%(asctime)s %(name)s %(levelname)s %(message)s")
    gw = Gateway(cfg)
    gate_server = await gw.start()

    runner = web.AppRunner(make_app(cfg))
    await runner.setup()
    site = web.TCPSite(runner, cfg.http_host, cfg.http_port)
    await site.start()
    logging.getLogger("tinsley").info("http dir listening on %s", cfg.base_url)

    async with gate_server:
        await gate_server.serve_forever()


if __name__ == "__main__":
    asyncio.run(main())
