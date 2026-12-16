#!/bin/sh
# Builds the bundled Stockfish for this machine. The first build downloads the
# neural network, so it needs a network connection.
set -eu
cd "$(dirname "$0")/.."
git submodule update --init third-party/stockfish
make -C third-party/stockfish/src -j"$(getconf _NPROCESSORS_ONLN)" profile-build
