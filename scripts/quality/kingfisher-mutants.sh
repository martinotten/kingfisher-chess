#!/usr/bin/env bash
# Changes the code of every package in thousands of small ways and lists the changes no test notices.
# Takes days on a small computer. Stop it whenever you like: the next start goes on where it was.
#
# Usage: scripts/quality/kingfisher-mutants.sh [package…]      (all packages without arguments)
#   JOBS=4       how many changes are tested at once; each needs about 4 cores and 6 GB of memory
#   OUT=folder   where the results go; default ~/kingfisher-mutants
# To share the work between computers, give each its own packages.
set -euo pipefail

cd "$(dirname "$0")/../../kingfisher"
jobs=${JOBS:-$(($(getconf _NPROCESSORS_ONLN) / 4))}
out=${OUT:-$HOME/kingfisher-mutants}
packages=("$@")
if [ ${#packages[@]} -eq 0 ]; then
  packages=(domain app files engine network sound duckdb desktop checks ui)
fi
options=(--jobs "$((jobs > 0 ? jobs : 1))" --build-timeout 1200 --timeout-multiplier 6
  --minimum-test-timeout 60 -C=--locked)
export CARGO_INCREMENTAL=1

for package in "${packages[@]}"; do
  folder=$out/$package
  results=$folder/mutants.out
  mkdir -p "$folder"
  again=()
  if [ -d "$results" ]; then
    again=(--iterate)
  fi
  echo "== $package"
  status=0
  # A test that measures speed says nothing while the computer is busy.
  cargo mutants --package "kingfisher-$package" "${options[@]}" ${again[@]+"${again[@]}"} \
    --output "$folder" -- -- --skip filtering_ten_thousand_files_stays_fast || status=$?
  # 2: some were missed, 3: some took too long. Anything else means that the run itself failed.
  case $status in
    0 | 2 | 3) ;;
    *)
      echo "stopped with status $status; see $results/log" >&2
      exit "$status"
      ;;
  esac
done

echo "== missed"
cat "$out"/*/mutants.out/missed.txt | tee "$out/missed.txt"
