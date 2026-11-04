"""Resolve page lists from mode strings.

Mirrors Go's internal/signature/stamper/pages.go.
"""
from __future__ import annotations


def resolve_pages(mode: str, pages: list[int], total: int) -> list[int]:
    """Return the concrete list of page numbers (1-indexed) to stamp."""
    if mode == "first":
        return [1]
    if mode == "last":
        return [total]
    if mode == "odd":
        return list(range(1, total + 1, 2))
    if mode == "even":
        return list(range(2, total + 1, 2))
    if mode == "list":
        return [p for p in pages if 1 <= p <= total]
    # "all" or default
    return list(range(1, total + 1))
