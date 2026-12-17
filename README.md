# enchessant
Offline chess analysis and overview board

## Building

```sh
./scripts/build-stockfish.sh   # once; needs make and a C++ compiler
cargo run
```

Opening names come from the bundled\n[chess-openings](crates/core/openings/README.md) data.\n\nTo use a different engine binary, set `ENCHESSANT_STOCKFISH` to its path.
