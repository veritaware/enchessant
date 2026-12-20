# enchessant
Offline chess analysis and overview board

## Building

```sh
./scripts/fetch-stockfish.sh   # once, and after `cargo clean`; needs the GitHub CLI (`gh`)
cargo run
```

Opening names come from the bundled
[chess-openings](crates/core/openings/README.md) data.

To use a different engine binary, set `ENCHESSANT_STOCKFISH` to its path.
