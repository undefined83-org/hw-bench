#!/bin/sh
# Downloads the newest hw-bench into the current folder and checks it. Installs nothing and needs no root.
set -eu
from=${HW_BENCH_FROM:-https://github.com/undefined83-org/hw-bench/releases/latest/download}
main() {
  [ "$(uname -s)" = Linux ] || { echo 'hw-bench runs on Linux.' >&2; exit 1; }
  case "$(uname -m)" in
    x86_64 | amd64) file=hw-bench-x86_64 ;;
    aarch64 | arm64) file=hw-bench-aarch64 ;;
    *) echo "There is no hw-bench for $(uname -m)." >&2; exit 1 ;;
  esac
  tmp=$(mktemp -d)
  trap 'rm -rf "${tmp:?}"' EXIT
  for f in "$file" SHA256SUMS; do
    if command -v curl >/dev/null; then curl -fsSL "$from/$f" -o "$tmp/$f"; else wget -qO "$tmp/$f" "$from/$f"; fi
  done
  (cd "$tmp" && grep " $file\$" SHA256SUMS | sha256sum -c - >/dev/null) || { echo 'The checksum does not match. Nothing was saved.' >&2; exit 1; }
  chmod 755 "$tmp/$file"
  mv "$tmp/$file" ./hw-bench
  echo 'Saved ./hw-bench. Start it with: ./hw-bench'
}
main
