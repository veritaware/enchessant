# enchessant
Offline chess analysis and overview board

## Building

```sh
./scripts/build-stockfish.sh   # once; needs make and a C++ compiler
cargo run
```

Opening names come from the bundled
[chess-openings](crates/core/openings/README.md) data.

To use a different engine binary, set `ENCHESSANT_STOCKFISH` to its path.
