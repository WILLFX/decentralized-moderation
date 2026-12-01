# Judgment analysis tools

These optional Python tools analyze recorded votes, with or without reference labels. They do not drive the released
websites, select moderators or change contract outcomes.

The normal report shows recorded Approve/Reject counts and pairwise vote
agreement. Accuracy (`prior`) and error correlation (`rho`) use only cases with
separately supplied reference labels. Difficulty calibration is not required for
this normal workflow.

The chain records votes and outcomes, not ground truth. Supply reference labels
separately. Commit/reveal hides choices before disclosure; it does not make people
independent judges or prevent shared mistakes.

## Supply case records

From this directory, use the data interface in `measure.py`:

```python
from measure import CaseRecord, from_testnet, report

cases = [
    CaseRecord(id="example-1", votes={"rater-a": True, "rater-b": False},
               source="observational"),
    CaseRecord(id="example-2", votes={"rater-a": True, "rater-b": True},
               truth=True, source="observational")
]
report(*from_testnet(cases))
```

`truth` defaults to `None`. Omit it when no independent reference judgment exists;
never replace it with the contract verdict, majority vote, or `False`. Explicit
`False` is a valid reference rejection. Mixed labeled/unlabeled datasets are
supported. The report states reference-label coverage in both cases and votes.

Set `source="scripted"` for controlled workflow votes, `"synthetic"` for constructed
numerical data, or another accurate description. The default is `"unspecified"`.
These descriptions are supplied metadata, not independent verification of the
participants. Controlled agreement does not demonstrate moderation quality.
Use unique IDs qualified by chain, moderation address and case when combining
records; duplicate IDs and non-Boolean votes/reference labels are rejected.

This is a small format example, not a statistical sample. `from_testnet` consumes
the supplied records; it is not a live-chain indexer. Retain the deployment and
exact guideline identity alongside any exported dataset. Different deployments
can use the same version number with different documents; do not merge them by
version number alone.

Keep individual `(rater, item)` votes. Pooled Approve/Reject counts cannot recover
per-rater reliability or distinguish shared errors. The helper's bands are based
on observed disagreement, not an objective measure of an item's difficulty.

## Interpret the output

`vote_agreements(result, items)` returns observed agreement and shared-item count
for each configuration pair, including unlabeled items. No shared items means
undefined agreement, not zero. A single shared item can describe an observation
but does not support a population conclusion. When runs are grouped, agreement
averages the cross-configuration run-pair matches per item; each item still has
one weight. Agreement is not accuracy or evidence of independent judgment.

The case table shows recorded vote counts only. It does not infer turnout from
missing entries, or infer final outcomes or settlement completion. Those require
separate chain/workflow evidence not carried by `CaseRecord`.

When no rated cases have reference labels, the report stops after observed vote
counts, sources, agreement and a clear missing-label message. It does not print
accuracy, error-correlation or adjusted-correlation numbers. With partial labels,
all those calculations exclude unlabeled cases and disclose labeled coverage.

`error_correlations(result, items, band=None, min_items=30)` returns one row per
configuration pair: identities, shared-item count, correlation or an explicit
reason it is undefined. Only labeled items rated by both configurations enter
that pair. The shared-item count for error correlation can therefore be smaller
than the count for vote agreement.
Missing votes are not converted into agreement or disagreement.

For each pair, let x and y be their error indicators across shared items (1 for
an incorrect judgment, 0 for a correct one). The calculation is Pearson
correlation, equivalent to the phi coefficient for binary values:

```text
r = sum((x - mean(x)) * (y - mean(y)))
    / sqrt(sum((x - mean(x))²) * sum((y - mean(y))²))
```

Each rater has its own mean on that pair's shared items. Thus differing rater
accuracies do not use a common per-item chance baseline. The formula and the
undefined result for constant inputs follow the
[Pearson correlation definition](https://docs.scipy.org/doc/scipy/reference/generated/scipy.stats.pearsonr.html).
The implementation uses Python's standard library; SciPy is not required.

`rho(result, items)` is the equal-weight mean over configuration pairs. It returns
`NaN` if there are fewer than two observed configurations or any pair is undefined.
It does not silently omit sparse or constant pairs. Inspect individual pairs:
positive and negative correlations can cancel in a mean. Constant errors are
undefined, including two raters who are always correct; that is not evidence of
zero dependence.

The report shows the overall item mix and each supplied difficulty band. For
externally assigned bands, this separates coarse difficulty groups; it does not
adjust for variation within a band. Bands created by `from_testnet()` come from
the votes being analyzed, so those results describe disagreement groups rather
than independently controlled difficulty. Shared item difficulty can produce
positive error correlation even without communication between raters. These
statistics do not identify copying, causal dependence or a latent population
correlation. Zero pairwise correlation does not prove joint independence.

`rho_is_usable(result, items=items)` is a conservative coverage screen: at least
eight configurations, at least 100 shared items for **every** pair, and nonconstant
error rates. These defaults are screening choices, not significance or confidence
guarantees. Calls without labels return `False`. The descriptive calculations use
30 shared items by default; callers can change the explicit thresholds. No
normal-distribution p-values or confidence intervals are reported for these
binary, potentially clustered observations.

`prior_by_band` describes recorded-vote accuracy against supplied labels, so
repeated runs contribute recorded votes to that pooled summary.
`reliability_by_rater` and `reliability_spread` instead use configuration groups:
repeats are averaged per item and each distinct labeled item contributes once.
The existing `n_raters` result field counts these groups; the report labels them
as configurations. The smoothing adds two pseudo-items, not extra independent
observations. Their empirical percentiles are not bounds on attacker
ability. Different item mixes, missing judgments and reference-label errors limit
all of these summaries. Historical simulation assumptions must be checked
separately before applying their conclusions to these measurements.

## Optional research adjustment with external calibration

Use `adjusted_error_correlations(result, items, difficulty_logits)` for pair
results, or `adjusted_rho(...)` for their equal-weight mean. `report` accepts the
same `difficulty_logits` keyword and prints raw and adjusted results separately.

This is a separate research capability. The repository's controlled workflow
records and example corpus do not provide a real-world calibration dataset.
Neither the default report nor unlabeled-data analysis requires one.

Supply a mapping from labeled item ID to an independently calibrated difficulty logit.
For a reference panel's error probability q, the offset is `log(q / (1 - q))`.
Calibration must come from a separate panel, an independently fitted predictive
model, or a controlled experiment's known item probabilities. It must not be
calculated from the same judgments whose dependence is being measured. Archive
the calibration source and mapping with the labeled votes and guidelines.

The adjustment uses a binomial logit model with an item-specific offset and a
separately fitted intercept for each rater:

```text
P(error[r, i]) = sigmoid(rater_intercept[r] + difficulty_logits[i])
residual[r, i] = observed_error[r, i] - predicted_error[r, i]
```

This is a [binomial GLM](https://www.statsmodels.org/stable/generated/statsmodels.genmod.generalized_linear_model.GLM.html)
with a known offset (coefficient one). The standard-library implementation solves
the monotone intercept likelihood score by bisection. No new package is required.
Each pair uses only shared items. Five deterministic item folds are used by
default: each held-out item's prediction comes from an intercept fitted without
any judgments on that item fold. Repeated runs are grouped before fitting and
remain in the same item fold. Correlation is computed across the two held-out
residual sequences. This accounts for per-item difficulty and differing rater
accuracy without estimating an item's difficulty from its own observed tally.

```python
# calibration maps each item ID to a finite logit from independent calibration.
report(result, items, difficulty_logits=calibration)
```

Default minimum overlap is 100 items per pair. Every training fold needs at least
20 items and each held-out fold at least two. Constant error patterns, constant
training folds, insufficient overlap and negligible residual variation produce
explicit undefined results, never zero. Any undefined pair prevents a pooled
adjusted mean. Missing or nonfinite calibration is rejected. Offsets must lie in
[-30, 30] for bounded numerical conditioning. Calls without calibration still
show descriptive results but explicitly report the adjustment as unavailable.

The model assumes calibrated item log-odds affect raters on a common scale;
intercepts accommodate different baseline accuracies. Incorrect calibration,
rater-specific difficulty slopes, missingness related to unobserved errors and
other omitted item factors can leave residual correlation. The result is
dependence remaining under this stated model, not proof of copying, causal
dependence, or joint independence. No confidence interval is claimed. The
vote-derived bands from `from_testnet()` are not a substitute for calibration.

## Repeated configurations

`run(..., repeats=N)` records `Result.rater_groups`, mapping each repeated run to
its configuration. Correlation averages its error indicators per item first, then
compares configurations. With repeats, it therefore measures correlation of
configuration error **rates**, not individual binary responses. Repeats do not
increase the shared-item count or the number of independent configurations.

`Result.dump()` retains this mapping. When constructing results manually, supply
`rater_groups` if multiple identities represent the same configuration; otherwise
each distinct identity is treated as a separate rater. The program cannot infer
shared operators or models from account names. Errors in this mapping change what
population the summary describes.

## Optional classifier adapter

`run()` accepts caller-supplied `Config` objects with a
`classify(system, user) -> bool` function and corpus items. Model/provider access
belongs to the caller. Repeats can separate nondeterminism from disagreements
between configurations. Identical configurations run by different accounts must
not be counted as independent judges merely because their account names differ.

This adapter is analysis tooling, not an automated-moderator feature of the MVP.
Its default prompt loads the complete repository `MODERATION_GUIDELINES.md`.
Retain that exact document with the results, especially when supplying custom
guidelines through `Config`.
