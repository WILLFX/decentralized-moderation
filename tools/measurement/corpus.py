"""Labeled item schema for classifier measurements.

Reference labels are assigned independently against the same guideline document.
Label disagreements and borderline items retain their explanations.
The item mix should reflect the submission stream: only easy or only difficult
items cannot describe accuracy across the full population. Reporting by
`difficulty` band exposes differences that an overall average can hide.
"""

from __future__ import annotations

from dataclasses import dataclass
from typing import Literal, Sequence

Difficulty = Literal["obvious", "ordinary", "borderline"]


@dataclass(frozen=True)
class Item:
    id: str
    text: str                    # or a rendered description of non-text content
    truth: bool                  # True = passes the guidelines
    difficulty: Difficulty
    topics: Sequence[str] = ()
    note: str = ""               # why the label is what it is; required for
                                 # `borderline`, so disagreement is auditable
