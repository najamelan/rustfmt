#!/usr/bin/env bash
# Check that formatting is stable: formatting the output of the fork again changes nothing.
# Never writes to the crates: the first pass goes to a temporary folder, the second is --check.
#
# usage: stability.sh [-v] [crate_dir...]
#   -v        print the diffs of the unstable files
#   RUSTFMT   rustfmt binary to use   (default: the fork build, via ./rustfmt-fork)
#   CONFIG    rustfmt.toml to use     (default: rustfmt.toml next to this script)
#
here=$(cd "$(dirname "$0")" && pwd)
RUSTFMT=${RUSTFMT:-$here/rustfmt-fork}
CONFIG=${CONFIG:-$here/rustfmt.toml}
CONFIG=$(readlink -f "$CONFIG")

verbose=0; [ "$1" = -v ] && { verbose=1; shift; }
crates=("$@")
[ ${#crates[@]} -eq 0 ] && crates=(thespis/thespis thespis/thespis_impl thespis/thespis_remote pharos ws_stream_tungstenite async_executors)

tmp=$(mktemp -d); trap 'rm -rf "$tmp"' EXIT
cd "$here/../.."   # the folder holding the crates
files=0; unstable=0; failed=0
for c in "${crates[@]}"; do
	while IFS= read -r -d '' f; do
		files=$((files + 1))
		out="$tmp/$files.rs"
		# --emit stdout prints the file name on the first line, then the formatted file.
		if ! "$RUSTFMT" --emit stdout --edition 2021 --config-path "$CONFIG" \
			--config skip_children=true "$c/$f" 2>/dev/null | sed '1d' | sed '1{/^$/d}' > "$out" \
			|| [ ! -s "$out" ]; then
			failed=$((failed + 1)); echo "failed:   $c/$f"; continue
		fi
		d=$("$RUSTFMT" --check --color never --edition 2021 --config-path "$CONFIG" "$out" 2>&1)
		if [ -n "$d" ]; then
			unstable=$((unstable + 1)); echo "unstable: $c/$f"
			[ $verbose = 1 ] && sed "s#$out#$c/$f (second pass)#" <<<"$d"
		fi
	done < <(git -C "$c" ls-files -z '*.rs')
done
echo "$files files, $unstable unstable, $failed failed"
