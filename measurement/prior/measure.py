"""Observed vote agreement, with accuracy/error analysis only for labeled items.

Correlations describe the supplied item mix. Difficulty-band results help expose
mix effects; they do not identify their cause or prove independent judgment.
Repeated runs of one configuration are averaged per item before comparison.
Model access is supplied by the caller.
"""

from __future__ import annotations

import json
import hashlib
import math
from itertools import combinations
import statistics
from dataclasses import dataclass, field
from typing import Callable, Dict, Iterable, List, Optional, Sequence, Tuple

from corpus import Item
from guidelines import GUIDELINES_V1, build_prompt

Classifier = Callable[[str, str], bool]   # (system, user) -> APPROVE?


@dataclass
class Config:
    name: str
    classify: Classifier
    guidelines: str = GUIDELINES_V1


@dataclass
class Result:
    votes: Dict[Tuple[str, str], bool] = field(default_factory=dict)  # (cfg, item)
    errors: List[str] = field(default_factory=list)
    rater_groups: Dict[str, str] = field(default_factory=dict)
    item_sources: Dict[str, str] = field(default_factory=dict)

    def dump(self, path: str) -> None:
        with open(path, "w") as fh:
            json.dump({"votes": {f"{c}|{i}": v for (c, i), v in self.votes.items()},
                       "errors": self.errors, "rater_groups": self.rater_groups,
                       "item_sources": self.item_sources}, fh, indent=2)


def run(configs: Sequence[Config], items: Sequence[Item],
        repeats: int = 1) -> Result:
    """`repeats > 1` separates model nondeterminism from disagreement between
    configurations. Without it a temperature-driven flip is indistinguishable
    from a genuine difference of judgment, and only the second is decorrelation
    the design can rely on."""
    if repeats < 1 or len({cfg.name for cfg in configs}) != len(configs):
        raise ValueError("Use positive repeats and unique configuration names")
    r = Result(item_sources={item.id: "classifier" for item in items})
    for cfg in configs:
        for item in items:
            sysmsg, usermsg = build_prompt(item.text, cfg.guidelines)
            for k in range(repeats):
                key = (f"{cfg.name}#{k}" if repeats > 1 else cfg.name, item.id)
                r.rater_groups[key[0]] = cfg.name
                try:
                    vote = cfg.classify(sysmsg, usermsg)
                    if not isinstance(vote, bool):
                        raise ValueError("Classifier must return a Boolean vote")
                    r.votes[key] = vote
                except Exception as exc:                      # noqa: BLE001
                    r.errors.append(f"{key}: {exc!r}")
    return r


@dataclass
class CaseRecord:
    """Supplied revealed votes. A reference label is optional, never inferred.

    Use a chain/contract/case-qualified ID when combining deployments. Source
    identifies observational, scripted or synthetic records; unspecified is the
    default. These records alone do not contain turnout or settlement evidence.
    """
    id: str
    votes: Dict[str, bool]
    truth: Optional[bool] = None
    guidelines_version: int = 1
    source: str = "unspecified"


def band_of(approve: int, reject: int) -> str:
    """Difficulty band from the tally itself — the revealed share's distance from
    a coin flip.

    **The cohort tells you which band a case is in.** There is no corpus to
    construct and no difficulty to assign by hand: a case that split 17/17 was
    hard for the people who judged it and a case that went 33/1 was not.

    The honest caveat: this bands by *observed disagreement*, which is not
    independent of the quantity being measured. If moderators are poor, tallies
    split and everything lands in `hard`. That makes the band informative about
    the cohort, not about some objective difficulty of the item — and it is
    still the right stratifier, because what the design does with a case is a
    function of what the cohort did, not of any objective difficulty.
    """
    n = approve + reject
    if n == 0:
        return "empty"
    # Laplace-smoothed so a 1/0 tally does not read as maximally easy. This is a
    # difficulty label only — it is not the estimator the draw uses, which is the
    # raw share (`Moderation._estimator`, `specs/protocol.md` §10.2).
    d = abs((approve + 1) / (n + 2) - 0.5)
    return "easy" if d >= 0.30 else "medium" if d >= 0.15 else "hard"


def from_testnet(cases: Sequence[CaseRecord]) -> Tuple[Result, List["_Item"]]:
    """Build the same `Result` the model path produces, from settled cases.

    A moderator is a rater and a case is an item. Reference labels are supplied
    separately; on-chain outcomes are not treated as ground truth.
    """
    r = Result()
    items: List[_Item] = []
    for c in cases:
        if c.id in r.item_sources or (c.truth is not None and not isinstance(c.truth, bool)):
            raise ValueError("Cases need unique IDs and Boolean or absent reference labels")
        if not isinstance(c.source, str) or not c.source:
            raise ValueError("Case source must be a nonempty description")
        if any(not isinstance(v, bool) for v in c.votes.values()):
            raise ValueError("Case votes must be Boolean values")
        r.item_sources[c.id] = c.source
        a = sum(1 for v in c.votes.values() if v)
        items.append(_Item(c.id, c.truth, band_of(a, len(c.votes) - a)))
        for mod, vote in c.votes.items():
            r.votes[(mod, c.id)] = vote
    return r, items


@dataclass
class _Item:
    """Case metadata with optional independent reference label."""
    id: str
    truth: Optional[bool]
    difficulty: str


def _validated_items(res: Result, items: Sequence[Item]):
    indexed = {}
    for item in items:
        if item.id in indexed or (item.truth is not None and not isinstance(item.truth, bool)):
            raise ValueError("Items need unique IDs and Boolean or absent reference labels")
        indexed[item.id] = item
    if any(i not in indexed or not isinstance(v, bool) for (_, i), v in res.votes.items()):
        raise ValueError("Every vote needs an item record and Boolean value")
    return indexed


def prior_by_band(res: Result, items: Sequence[Item]) -> Dict[str, Tuple[float, int]]:
    """Agreement with supplied labels, per band and across the supplied sample."""
    truth = {i: item.truth for i, item in _validated_items(res, items).items()}
    band = {i.id: i.difficulty for i in items}
    acc: Dict[str, List[int]] = {}
    for (_, item_id), vote in res.votes.items():
        if truth[item_id] is None:
            continue
        acc.setdefault(band[item_id], []).append(int(vote == truth[item_id]))
    out = {b: (statistics.fmean(v), len(v)) for b, v in acc.items()}
    allv = [x for v in acc.values() for x in v]
    if allv:
        out["ALL"] = (statistics.fmean(allv), len(allv))
    return out


@dataclass(frozen=True)
class PairCorrelation:
    raters: Tuple[str, str]
    shared_items: int
    correlation: Optional[float]
    reason: str = ""


def _response_rates(res: Result, items: Sequence[Item], band: Optional[str], errors: bool):
    labels = _validated_items(res, items)
    grouped = {}
    for (rater, item_id), vote in res.votes.items():
        group = res.rater_groups.get(rater, rater)
        observations = grouped.setdefault(group, {})
        item = labels[item_id]
        if errors and item.truth is None:
            continue
        if band is None or item.difficulty == band:
            value = int(vote != item.truth) if errors else int(vote)
            observations.setdefault(item_id, []).append(value)
    return {group: {i: statistics.fmean(v) for i, v in observations.items()}
             for group, observations in grouped.items()}


def _error_rates(res: Result, items: Sequence[Item], band: Optional[str]):
    return _response_rates(res, items, band, errors=True)


@dataclass(frozen=True)
class PairAgreement:
    raters: Tuple[str, str]
    shared_items: int
    agreement: Optional[float]


def vote_agreements(res: Result, items: Sequence[Item]) -> List[PairAgreement]:
    """Observed agreement on shared items; no labels or independence assumption.

    For repeated configurations, average all cross-configuration run pairs within
    each item, then give each shared item equal weight. This does not increase n.
    """
    rates = _response_rates(res, items, None, errors=False)
    pairs = []
    for left, right in combinations(sorted(rates), 2):
        shared = sorted(rates[left].keys() & rates[right].keys())
        agreement = statistics.fmean(
            rates[left][i] * rates[right][i]
            + (1 - rates[left][i]) * (1 - rates[right][i]) for i in shared
        ) if shared else None
        pairs.append(PairAgreement((left, right), len(shared), agreement))
    return pairs


def error_correlations(res: Result, items: Sequence[Item],
                       band: Optional[str] = None,
                       min_items: int = 30) -> List[PairCorrelation]:
    """Pearson correlation of each pair's error rates on their shared items.

    Binary errors give the phi coefficient. With repeated configuration runs,
    each item's error rate is the mean over those runs. Missing votes are never
    filled in. Each pair is centered on its own two marginal means, allowing
    different rater accuracies. No normal-distribution p-value is assumed.
    """
    if min_items < 2:
        raise ValueError("Correlation requires at least two shared items")
    rates = _error_rates(res, items, band)
    pairs = []
    for left, right in combinations(sorted(rates), 2):
        shared = sorted(rates[left].keys() & rates[right].keys())
        n = len(shared)
        if n < min_items:
            pairs.append(PairCorrelation((left, right), n, None, "insufficient overlap"))
            continue
        x = [rates[left][i] for i in shared]
        y = [rates[right][i] for i in shared]
        mx, my = statistics.fmean(x), statistics.fmean(y)
        dx, dy = [v - mx for v in x], [v - my for v in y]
        xx, yy = math.fsum(v * v for v in dx), math.fsum(v * v for v in dy)
        if xx == 0 or yy == 0:
            pairs.append(PairCorrelation((left, right), n, None, "constant error rate"))
            continue
        covariance = math.fsum(a * b for a, b in zip(dx, dy))
        correlation = max(-1.0, min(1.0, covariance / math.sqrt(xx * yy)))
        pairs.append(PairCorrelation((left, right), n, correlation))
    return pairs


def rho(res: Result, items: Sequence[Item], band: Optional[str] = None,
        min_items: int = 30) -> float:
    """Equal-pair mean correlation; NaN when any observed pair is undefined.

    Inspect error_correlations for individual pairs and overlap. This is a
    descriptive summary, not a common latent correlation or independence proof.
    """
    pairs = error_correlations(res, items, band, min_items)
    if not pairs or any(p.correlation is None for p in pairs):
        return float("nan")
    return statistics.fmean(p.correlation for p in pairs)


def _error_intercept(errors: Sequence[float], offsets: Sequence[float]) -> float:
    """Binomial logit intercept with independently supplied item offsets.

    The likelihood score is sum(error - sigmoid(intercept + offset)). It is
    strictly decreasing, so bisection avoids an unstable matrix inversion.
    """
    target = math.fsum(errors)
    if not 0 < target < len(errors):
        raise ValueError("constant training error rate")
    low, high = -40.0 - max(offsets), 40.0 - min(offsets)
    for _ in range(100):
        middle = (low + high) / 2
        expected = math.fsum(_sigmoid(middle + d) for d in offsets)
        if expected < target:
            low = middle
        else:
            high = middle
    return (low + high) / 2


def _sigmoid(x: float) -> float:
    if x >= 0:
        return 1.0 / (1.0 + math.exp(-x))
    exp_x = math.exp(x)
    return exp_x / (1.0 + exp_x)


def adjusted_error_correlations(res: Result, items: Sequence[Item],
                                difficulty_logits: Dict[str, float],
                                min_items: int = 100, folds: int = 5) -> List[PairCorrelation]:
    """Cross-fitted residual correlation under a logit difficulty-offset model.

    logit(P(error on item i for rater r)) = rater_intercept + difficulty_logits[i].
    Offsets must be calibrated independently of these ratings; vote-derived bands
    are not offsets. Each rater has its own fitted intercept on the pair's shared
    items. Held-out residuals use fits excluding their entire item fold. Missing
    ratings are not imputed; repeats are grouped before fitting.
    """
    if min_items < 30 or not 2 <= folds <= 10:
        raise ValueError("Use at least 30 shared items and between 2 and 10 folds")
    rates = _error_rates(res, items, None)
    used = {i for observations in rates.values() for i in observations}
    if any(i not in difficulty_logits or isinstance(difficulty_logits[i], bool)
           or not isinstance(difficulty_logits[i], (int, float))
           or not math.isfinite(difficulty_logits[i]) or abs(difficulty_logits[i]) > 30
           for i in used):
        raise ValueError("Every rated item needs an independent finite difficulty logit in [-30, 30]")
    assignment = {i: int.from_bytes(hashlib.sha256(i.encode()).digest()[:8], "big") % folds
                  for i in used}
    pairs = []
    for left, right in combinations(sorted(rates), 2):
        shared = sorted(rates[left].keys() & rates[right].keys())
        n = len(shared)
        if n < min_items:
            pairs.append(PairCorrelation((left, right), n, None, "insufficient overlap"))
            continue
        if any(len({rates[r][i] for i in shared}) < 2 for r in (left, right)):
            pairs.append(PairCorrelation((left, right), n, None, "constant error rate"))
            continue
        residuals = {left: {}, right: {}}
        reason = ""
        for fold in range(folds):
            train = [i for i in shared if assignment[i] != fold]
            held_out = [i for i in shared if assignment[i] == fold]
            if len(train) < 20 or len(held_out) < 2:
                reason = "insufficient fold coverage"
                break
            offsets = [difficulty_logits[i] for i in train]
            for rater in (left, right):
                try:
                    intercept = _error_intercept([rates[rater][i] for i in train], offsets)
                except ValueError as exc:
                    reason = str(exc)
                    break
                for i in held_out:
                    residuals[rater][i] = rates[rater][i] - _sigmoid(intercept + difficulty_logits[i])
            if reason:
                break
        if reason:
            pairs.append(PairCorrelation((left, right), n, None, reason))
            continue
        x = [residuals[left][i] for i in shared]
        y = [residuals[right][i] for i in shared]
        mx, my = statistics.fmean(x), statistics.fmean(y)
        xx = math.fsum((v - mx) ** 2 for v in x)
        yy = math.fsum((v - my) ** 2 for v in y)
        if xx <= 1e-24 * n or yy <= 1e-24 * n:
            pairs.append(PairCorrelation((left, right), n, None, "no residual variation"))
            continue
        cross = math.fsum((a - mx) * (b - my) for a, b in zip(x, y))
        pairs.append(PairCorrelation((left, right), n,
                     max(-1.0, min(1.0, cross / math.sqrt(xx * yy)))))
    return pairs


def adjusted_rho(res: Result, items: Sequence[Item], difficulty_logits: Dict[str, float],
                 min_items: int = 100, folds: int = 5) -> float:
    """Equal-pair mean adjusted correlation; undefined pairs prevent pooling."""
    pairs = adjusted_error_correlations(res, items, difficulty_logits, min_items, folds)
    if not pairs or any(p.correlation is None for p in pairs):
        return float("nan")
    return statistics.fmean(p.correlation for p in pairs)


def reliability_by_rater(res: Result, items: Sequence[Item],
                         band: Optional[str] = None,
                         min_items: int = 30) -> Dict[str, Tuple[float, int]]:
    """Smoothed accuracy per configuration on distinct labeled items.

    Repeated runs are averaged within each item before configurations are
    compared. Two pseudo-items smooth the descriptive mean; repeats do not
    increase the distinct-item count or imply independent observations.
    """
    if min_items < 1:
        raise ValueError("Accuracy needs at least one labeled item")
    rates = _error_rates(res, items, band)
    return {r: ((math.fsum(1 - e for e in values.values()) + 1) / (len(values) + 2), len(values))
            for r, values in rates.items() if len(values) >= min_items}


def reliability_spread(res: Result, items: Sequence[Item],
                       min_items: int = 30) -> Dict[str, Dict[str, float]]:
    """Descriptive spread of smoothed per-rater accuracy on supplied items.

    Raters can have different item mixes. The empirical 95th percentile is not
    an attacker-capability estimate, confidence bound or individual accuracy
    ceiling. Small samples and selecting high observed scores can inflate it.
    """
    out: Dict[str, Dict[str, float]] = {}
    for band in sorted({i.difficulty for i in items} | {None}, key=str):
        rel = reliability_by_rater(res, items, band, min_items)
        if len(rel) < 2:
            continue
        vals = sorted(v for v, _ in rel.values())
        k = max(0, min(len(vals) - 1, int(round(0.95 * (len(vals) - 1)))))
        out["ALL" if band is None else band] = {
            "mean": statistics.fmean(vals),
            "sd": statistics.stdev(vals),
            "p95": vals[k],
            "max": vals[-1],
            "n_raters": len(vals),
            "min_items_per_rater": min(n for _, n in rel.values()),
        }
    return out


def rho_is_usable(res: Result, min_configs: int = 8, min_items: int = 100,
                  *, items: Optional[Sequence[Item]] = None,
                  band: Optional[str] = None) -> bool:
    """Coverage screen, not statistical significance or proof of independence.

    Labels are required to detect constant error patterns. Legacy calls without
    items safely return False. Every configuration pair must meet the overlap
    threshold and have nonzero error variance.
    """
    if min_configs < 2 or min_items < 2:
        raise ValueError("Coverage thresholds must be at least two")
    if items is None:
        return False
    groups = {res.rater_groups.get(r, r) for r, _ in res.votes}
    pairs = error_correlations(res, items, band, min_items)
    return len(groups) >= min_configs and bool(pairs) and all(
        p.correlation is not None for p in pairs
    )


def report(res: Result, items: Sequence[Item],
           difficulty_logits: Optional[Dict[str, float]] = None) -> None:
    indexed = _validated_items(res, items)
    rated = {i for _, i in res.votes}
    labeled = {i for i in rated if indexed[i].truth is not None}
    labeled_votes = sum(i in labeled for _, i in res.votes)
    print(f"Recorded votes: {len(res.votes)}; rated cases: {len(rated)}; collection errors: {len(res.errors)}")
    sources = {}
    for i in sorted(rated):
        source = res.item_sources.get(i, "unspecified")
        sources[source] = sources.get(source, 0) + 1
    print("Case sources: " + (", ".join(f"{s}={n}" for s, n in sorted(sources.items())) or "none"))
    print("Source descriptions are supplied metadata; separate addresses do not establish independent judges.")
    print("\nObserved votes by case:")
    by_item = {i: [] for i in indexed}
    for (_, i), vote in res.votes.items():
        by_item[i].append(vote)
    for i, votes in by_item.items():
        print(f"    {i}: approve={sum(votes)}, reject={len(votes)-sum(votes)}, recorded={len(votes)}")
    print("These counts do not establish turnout, final outcomes or settlement completion.")
    print("\nObserved vote agreement (not accuracy or independence):")
    agreements = vote_agreements(res, items)
    if not agreements:
        print("    Fewer than two observed configurations; no pair comparison")
    for pair in agreements:
        value = f"{pair.agreement:.2%}" if pair.agreement is not None else "undefined (no shared items)"
        print(f"    {pair.raters[0]} / {pair.raters[1]}: {value} (shared items={pair.shared_items})")
    print("    Scripted/synthetic agreement describes prescribed behavior, not moderation quality.")
    print(f"\nReference-label coverage: {len(labeled)}/{len(rated)} rated cases; {labeled_votes}/{len(res.votes)} votes")
    if not labeled:
        print("Accuracy and error correlation unavailable: no reference labels on rated cases.")
        if difficulty_logits is not None:
            print("Difficulty calibration cannot replace missing reference labels.")
        return
    print("Unlabeled cases are excluded from all accuracy and error-correlation calculations.")
    print("\nAgreement with supplied reference labels, by supplied band:")
    for b, (p, n) in sorted(prior_by_band(res, items).items()):
        print(f"    {b:>10}  {p:.4f}   (n={n})")
    print("\nPairwise error correlation on shared labeled items:")
    for band in [None, *sorted({i.difficulty for i in items})]:
        pairs = error_correlations(res, items, band)
        label = "ALL" if band is None else band
        if not pairs:
            print(f"    {label}: fewer than two observed configurations")
            continue
        for pair in pairs:
            value = (f"{pair.correlation:.4f}" if pair.correlation is not None
                     else f"undefined ({pair.reason})")
            print(f"    {label} {pair.raters[0]} / {pair.raters[1]}: {value} "
                  f"(shared items={pair.shared_items})")
        if all(p.correlation is not None for p in pairs):
            mean = statistics.fmean(p.correlation for p in pairs)
            print(f"    {label} equal-pair mean: {mean:.4f}")
        else:
            print(f"    {label} mean withheld: one or more pairs are undefined")
    print("    Correlation describes this item mix; zero does not prove independence.")
    print("    Testnet bands come from the votes themselves, so they are not independent difficulty controls.")

    if difficulty_logits is None:
        print("\nDifficulty-adjusted correlation: independent item calibration not supplied.")
    else:
        print("\nDifficulty-adjusted residual correlation (cross-fitted logit-offset model):")
        adjusted = adjusted_error_correlations(res, items, difficulty_logits)
        for pair in adjusted:
            value = (f"{pair.correlation:.4f}" if pair.correlation is not None
                     else f"undefined ({pair.reason})")
            print(f"    {pair.raters[0]} / {pair.raters[1]}: {value} (shared items={pair.shared_items})")
        if adjusted and all(p.correlation is not None for p in adjusted):
            print(f"    Equal-pair adjusted mean: {statistics.fmean(p.correlation for p in adjusted):.4f}")
        else:
            print("    Adjusted mean withheld: insufficient or undefined pairs")
        print("    Adjustment depends on the independent difficulty calibration and logit-offset model.")

    spread = reliability_spread(res, items)
    print("\nDescriptive configuration accuracy spread, by supplied band:")
    if not spread:
        print("    (no band has 2+ configurations with 30+ labeled items — not estimable yet)")
    for b, s in sorted(spread.items()):
        print(f"    {b:>10}  mean {s['mean']:.4f}  sd {s['sd']:.4f}  "
              f"p95 {s['p95']:.4f}  max {s['max']:.4f}  "
              f"(configurations={int(s['n_raters'])}, min distinct items/configuration="
              f"{int(s['min_items_per_rater'])})")
    print("    These are sample summaries; differing item mixes and small samples affect them.")
    print("    The empirical p95 is not a confidence bound or an attacker-capability estimate.")
