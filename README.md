# enchessant
Offline chess analysis and overview board

## Building

```sh
./scripts/build-stockfish.sh   # once; needs make and a C++ compiler
cargo run
```

To use a different engine binary, set `ENCHESSANT_STOCKFISH` to its path.
