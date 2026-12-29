# Search vocabulary v1

Search embeds `v1.json` at compile time. The other files support offline
review and generation. No publisher submission,
claim, moderation rule or index entry depends on this vocabulary.

## Reproduce

Run with Python 3.11 or newer in this directory. No installed package or network
is needed. The default command validates the catalog, regenerates the bytes in
memory and compares them with the versioned snapshot.

```sh
python3 build.py
python3 build.py --upstream /path/to/ontodag
```

The optional second command reads the exact Git revision using `git show`.
It checks each upstream name and asserted parent in the shipped Python
literals without importing the package. Use a local repository containing
the pinned commit. The working tree and default branch are irrelevant.

## Review and release

`v1.psv` is the reviewed source. Each pipe-delimited line records an opaque
permanent ID, source pack and name, display label, alternative input spellings,
literal lookup topics, direct parent IDs, allowed longer paths and the decision.
Lists use commas. The label in lowercase is also an input spelling. V1 uses
English ASCII expressions with single spaces. This authoring restriction has
no effect on the existing Unicode topic rules.

Keep IDs stable when fixing labels or moving concepts. Never recycle a retired
ID or reuse one for a different sense. Start the next version by copying the
catalog to a new numbered file and incrementing VERSION. Keep old source and
snapshot pairs in history. Compare IDs, meanings, all new ancestor paths and
the resulting lookup sets against the previous release. Review a change of
upstream revision and its notices separately. Run `python3 build.py --write
--upstream /path/to/ontodag` for the new version. It refuses to overwrite a
snapshot. After independent review, record the SHA-256 in the new numbered
pin file and update the release references in build.rs, the Search decoder
and package-websites.mjs together. Never regenerate a pin during builds.
Cargo checks the reviewed digest and embeds the verified bytes. The packager
requires those same bytes in the Search Wasm before packaging or collecting
current static assets. The existing asset manifest binds the compressed Wasm.

Admit a direct edge only if the named source asserts it and a reader asking
about the parent could reasonably expect publications about the child. Record
why in the decision column. Multiple parents must each pass that review.
Reject associations, mere co-occurrence, parts, and automatic promotion from
`in(...)` or `about(...)` terms. A pack's borrowed name alone is not evidence
of its parents. Use the pack defining the relevant relationship.

Longer routes are denied unless listed explicitly, nearest parent first.
For example c004 reaches c001 via c003>c002>c001. The route stops there.
The four AI specializations c016–c019 reach c014 only. Inferring their
membership under c010 would broaden a general query and could crowd out
direct computing subjects. Check every inherited result for relevance and
cross-domain effects, even when the upstream taxonomy is logically sound.

## Consumer contract

Always search the reader's exact normalized input independently. Preserve
literal results, including unknown, ambiguous and newly coined topics.
A label or alias can select one concept. Only `topics` supplies additional
literal strings to normalize and hash using the protocol. For example
`nlp` can help interpret a query without treating all posts tagged `nlp` as
natural language processing. Project spelling decisions are independent
of upstream concept identities.

For a selected concept, consider its own topics and the last concept of each
listed `paths` entry. Paths run from broader to narrower, excluding the start.
Never recursively expand the endpoints. The path also explains a match.
All approved expressions are eligible. The 64 KiB snapshot and 256-concept
authoring bounds remain. Search paces background reads and reports incomplete discovery if it
cannot finish. Exact search remains independent of expansion.

Only current index membership under the actual supporting topic can qualify
a result. Retain origin, approval, metadata, cancellation and fresh opening
checks. Count a reader's interest once even when several paths match.
Never classify by title, file type or description alone.

## Provenance and distribution

The source is [OntoDAG 0.35.1](https://github.com/petfold/ontodag/tree/efb66ff92e7f236974a037ba867965eb4497e1b0/src/ontodag).
`core` refers to `core_ontology.py` (v14). Other names refer to
`domain/<pack>.py`. Use the name after the colon to locate the exact tuple.
Selected names and direct relationships come from these distributed modules.
Local IDs, labels, spelling choices, discovery limits and path decisions are
project editorial choices. No external source database, definition, alignment
table, ontology store or Python package is distributed here.

Retain [the upstream BSD-3-Clause notice](LICENSE.ontodag) with the source.
The JSON embeds the complete notice for redistribution. If repackaging or
stripping fields, retain the notice, conditions and disclaimer in the materials
distributed with the app. Do not imply endorsement. Review rights separately
before adding content from a different source.
