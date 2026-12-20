"""Runtime configuration for the local development server."""
from __future__ import annotations

import os
from dataclasses import dataclass, field


@dataclass
class Config:
    # HTTP directory server (also serves the global URL lookup)
    http_host: str = "127.0.0.1"
    http_port: int = 8080
    public_host: str = "127.0.0.1"

    # Game gateway (encrypted gateway transport)
    gate_host: str = "127.0.0.1"
    gate_port: int = 40000
    udp_port: int = 40000

    # World identity advertised in the server list
    world_id: int = 976
    world_name: str = "Tinsley"
    region: str = "ASIA"
    branch: str = "1.0"
    tag: str = "Release"

    # Where runtime logs / data live
    data_dir: str = field(default_factory=lambda: os.path.join(os.path.dirname(__file__), "..", "..", "data"))

    # Client install (only used by the dev safety guards on this machine).
    # Set TINSLEY_SAVED_DIR to the client's "Saved" folder to enable the guards.
    game_saved_dir: str = field(default_factory=lambda: os.environ.get("TINSLEY_SAVED_DIR", ""))

    @property
    def base_url(self) -> str:
        return f"http://{self.public_host}:{self.http_port}"

    @property
    def gate_addr(self) -> tuple[str, int]:
        return (self.public_host, self.gate_port)


DEFAULT = Config()
