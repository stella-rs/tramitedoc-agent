"""JSON logger that matches Go's logrus JSONFormatter output.

Format: {"level":"INFO","msg":"...","time":"2006-01-02 15:04:05"}
"""
from __future__ import annotations

import json
import logging
import sys
from datetime import datetime
from pathlib import Path


class _JsonFormatter(logging.Formatter):
    _LEVEL = {
        logging.DEBUG: "debug",
        logging.INFO: "info",
        logging.WARNING: "warning",
        logging.ERROR: "error",
        logging.CRITICAL: "fatal",
    }

    def format(self, record: logging.LogRecord) -> str:
        return json.dumps(
            {
                "level": self._LEVEL.get(record.levelno, "info"),
                "msg": record.getMessage(),
                "time": datetime.now().strftime("%Y-%m-%d %H:%M:%S"),
            },
            ensure_ascii=False,
        )


def init(log_path: str, level: str = "info") -> None:
    Path(log_path).parent.mkdir(parents=True, exist_ok=True)

    file_handler = logging.FileHandler(log_path, encoding="utf-8")
    file_handler.setFormatter(_JsonFormatter())

    console_handler = logging.StreamHandler(sys.stdout)
    console_handler.setFormatter(_JsonFormatter())

    root = logging.getLogger("tramitedoc")
    root.handlers.clear()
    root.addHandler(file_handler)
    root.addHandler(console_handler)
    root.setLevel(_parse_level(level))
    root.propagate = False


def _parse_level(level: str) -> int:
    return {
        "debug": logging.DEBUG,
        "info": logging.INFO,
        "warn": logging.WARNING,
        "warning": logging.WARNING,
        "error": logging.ERROR,
    }.get(level.lower(), logging.INFO)


def get_logger() -> logging.Logger:
    logger = logging.getLogger("tramitedoc")
    if not logger.handlers:
        # Fallback: plain stdout before init() is called
        h = logging.StreamHandler(sys.stdout)
        h.setFormatter(_JsonFormatter())
        logger.addHandler(h)
        logger.setLevel(logging.INFO)
    return logger


log = get_logger()
