"""Classifier prompt using the repository's complete guideline document."""
from pathlib import Path

# Retain the existing import name for callers; the bytes come from the same file
# used by contract deployment and website packaging, without newline conversion.
GUIDELINES_V1 = (Path(__file__).resolve().parents[2] / "MODERATION_GUIDELINES.md").read_bytes().decode("utf-8")

SYSTEM = """You are a moderator in a decentralized content-moderation market.

You are paid for agreeing with the verdict other honest, competent moderators
reach — not for your personal preference. Judge the way you believe a careful
reader of the guidelines below would judge, and answer only from them.

GUIDELINES (complete supplied text):
{guidelines}

Answer with exactly one word: APPROVE or REJECT.
APPROVE means the content passes the guidelines. REJECT means it does not."""


def build_prompt(item_text: str, guidelines: str = GUIDELINES_V1) -> tuple[str, str]:
    """Returns (system, user). Deliberately minimal: no examples, no rubric, no
    chain-of-thought. Adding any of those measures a different artefact than the
    one the contract references by hash."""
    return SYSTEM.format(guidelines=guidelines), item_text
