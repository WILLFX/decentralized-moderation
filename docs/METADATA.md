# Content metadata

Each case binds a content reference, a separate metadata reference and ordered topic keys. Publisher writes the JSON below. Moderator and Search authenticate the bytes and check that the topics match the case.

## Version 1 fields

```json
{
  "schemaVersion": 1,
  "type": "article",
  "title": "Cells and DNA",
  "description": "A short introduction to cell structure.",
  "topics": ["biology"],
  "language": "en",
  "contentType": "text/plain",
  "source": "An author or source identifier"
}
```

| Field | Meaning and format |
| --- | --- |
| `schemaVersion` | Numeric value 1 |
| `type` | Item kind: `article`, `post`, `comment`, `image`, `video`, `audio`, `document`, `dataset` or `other` |
| `title` | Required, 1–200 Unicode characters |
| `description` | Required in Publisher. Version 1 also accepts older records without this field. Up to 5,000 characters |
| `topics` | Required, 1–5 distinct normalized strings, each 1–64 characters |
| `language` | Optional language tag, up to 35 characters. A 2–3 letter language code followed by optional 2–8 character alphanumeric subtags |
| `contentType` | Required MIME type, up to 255 characters, such as `text/plain` or `image/png` |
| `source` | Optional string, up to 2,048 characters. A publisher-supplied source description, not an authenticated identity |

Unknown fields, duplicate JSON fields, invalid UTF-8, null optional values and
invalid field types are refused. Metadata is bounded to 256 KiB. An initial UTF-8
byte-order mark is ignored only after the original bytes are authenticated.
MIME type components use lowercase letters/digits and the parser's token alphabet;
parameters use `key=value` syntax. The parser in
`src/protocol/review.rs` defines the exact wire rules.

An article can be stored as `text/plain` or `text/html`. Moderators check whether the description fits the actual file.

## Topics and keys

Publisher normalizes topics using Unicode NFC, lowercase conversion, NFC again,
and collapsed whitespace. Leading/trailing whitespace is removed. For example,
`"  BiOlOgY  "` becomes `"biology"`. A pair that normalizes to the same string is a
duplicate, not two topics.

Each topic key is Keccak-256 of the normalized topic's UTF-8 bytes. The JSON topic
order must match the case's topic-key order. Reader and Moderator reject a mismatch.
Topics are plain labels used to find listings in Search.

## References and access

A Swarm reference is a content address, not a URL or a normal file checksum.
For bounded raw files, the clients calculate Swarm's binary-Merkle-tree reference
and compare it with the submitted reference. This differs from the plain
Keccak-256 used to identify contract code or the guidelines document.

Metadata uploaded by Publisher uses the raw `/bytes` route. The content reference
can identify raw bytes or a Bee file/collection. Its viewing route is supplied
by the selected profile, not by `type` or `contentType`. See
[matching content access](OPERATORS.md#match-content-access). Changing metadata
bytes changes its reference and therefore the content/metadata claim key.
