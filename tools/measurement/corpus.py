"""Corpus schema for the `prior` measurement.

The corpus must look like the submission stream, not like a benchmark. Three
properties matter and the third is the one benchmarks usually get wrong:

1.  **Ground truth exists and is independent of the classifiers.** Labelled by
    people, against the same complete guideline document, with disagreements resolved
    and recorded rather than dropped.
2.  **The mix reflects real submissions.** the archived floor-model findings show
    the design's behaviour is dominated by `prior`, and `prior` is not one
    number — it is much higher on obvious content than on borderline content.
    A corpus of hard cases measures the wrong quantity, and so does a corpus of
    easy ones.
3.  **Borderline items are kept and marked, not excluded.** They are where the
    Schelling-point claim is actually tested. Excluding them measures the
    guidelines' performance where nobody doubted it.

`difficulty` is the label to stratify on when reporting: report `prior` per band,
never as a single average. The separability bound in the archived floor-model findings
is a threshold, so a population can sit above it on ordinary content and below it
on borderline content — and one average hides exactly that.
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
