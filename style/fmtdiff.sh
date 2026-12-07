#!/usr/bin/env bash
# Compare hand-formatted code against rustfmt WITHOUT modifying anything.
# Only ever uses `rustfmt --check`, which prints a diff and never writes files.
#
# usage: fmtdiff.sh [-v] [crate_dir...]
#   -v        print the full diffs instead of just counts
#   RUSTFMT   rustfmt binary to use   (default: the fork build, via ./rustfmt-fork)
#   CONFIG    rustfmt.toml to use     (default: rustfmt.toml next to this script)
#
here=$(cd "$(dirname "$0")" && pwd)
RUSTFMT=${RUSTFMT:-$here/rustfmt-fork}
CONFIG=${CONFIG:-$here/rustfmt.toml}

verbose=0; [ "$1" = -v ] && { verbose=1; shift; }
crates=("$@")
[ ${#crates[@]} -eq 0 ] && crates=(thespis/thespis thespis/thespis_impl thespis/thespis_remote pharos ws_stream_tungstenite async_executors)

cd "$here/../.."   # the folder holding the crates
total=0
for c in "${crates[@]}"; do
	n=0
	while IFS= read -r -d '' f; do
		# skip_children: format only this file, don't follow `mod` declarations
		d=$("$RUSTFMT" --check --color never --edition 2021 --config-path "$CONFIG" \
			--config skip_children=true "$c/$f" 2>&1)
		[ $verbose = 1 ] && [ -n "$d" ] && echo "$d"
		n=$(( n + $(grep -c '^[+-]' <<<"$d") ))
	done < <(git -C "$c" ls-files -z '*.rs')
	printf "%-26s %6d changed lines\n" "$c" "$n"
	total=$(( total + n ))
done
printf "%-26s %6d changed lines\n" TOTAL "$total"
