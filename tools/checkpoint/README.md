# Native checkpoint processor

Build `swarm-checkpoint` from the repository root with `bash tools/checkpoint/build.sh`.
It installs under ignored `tools/local-session/.tools/` without touching a saved
session. Keep the tool, checkpoints, runtime settings and recovery data outside
public website collections and release assets.

The tool streams local Anvil history. It checks run and deployment, SHA-256,
gzip integrity, required history, declared head hash format, block number and
timestamp. It rejects conflicting highest heads and corrupt newest saves.
These checks cannot prove consensus or change public-network time. Limits are
512 MiB for state hex, 513 MiB for checkpoint JSON and 1 GiB for expanded JSON.

`pack` atomically replaces a save after private staging and readback. For
`restore`, use distinct startup and snapshot paths in existing directories.
Keep exclusive control of the directories and files until `restore` returns.
It checks both outputs first, then installs each separately without overwriting.
Retry interrupted restores with the same input and paths. Only exact matches
are reused. Preserve conflicting files and choose fresh paths.
