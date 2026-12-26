#!/usr/bin/env bash
# Hermetic, SHA-256-verified EPUB fixtures for tests and CI.
# Handles Standard Ebooks download-token interstitials when present.
set -euo pipefail

dest="${SPIKE_FIXTURES:-/tmp/superreader-fixtures}"
mkdir -p "$dest"
tmp="$(mktemp -d)"
trap 'rm -rf "$tmp"' EXIT

PRIDE_URL="https://standardebooks.org/ebooks/jane-austen/pride-and-prejudice/downloads/jane-austen_pride-and-prejudice.epub?source=download"
PRIDE_SHA="5ea413a356152cbb45e83231731e69f464a41b159285bb91522bdf3966621c94"

ZHAOHUA_URL="https://gutenberg.pglaf.org/cache/epub/25271/pg25271.epub"
ZHAOHUA_SHA="91e59f1acb65d7bc77fa2d52fca8b223b893ad837f55c62de3e85fa848e0f293"

verify_sha_verbose() {
    local sum="$1" file="$2"
    if command -v sha256sum >/dev/null 2>&1; then
        printf '%s  %s\n' "$sum" "$file" | sha256sum -c -
    else
        printf '%s  %s\n' "$sum" "$file" | shasum -a 256 -c -
    fi
}

verify_sha() {
    local sum="$1" file="$2"
    [[ -f "$file" ]] && verify_sha_verbose "$sum" "$file" >/dev/null 2>&1
}

download_with_retries() {
    local url="$1" out="$2" cookies="$3"
    local try=1
    while [[ "$try" -le 4 ]]; do
        if curl -fsSL -A "Mozilla/5.0" -c "$cookies" -b "$cookies" -o "$out" "$url"; then
            return 0
        fi
        try=$((try + 1))
        sleep 3
    done
    return 1
}

extract_download_token_url() {
    local html_file="$1" base_url="$2"
    python3 - "$html_file" "$base_url" <<'PY'
import html, re, sys
from urllib.parse import urljoin

raw = open(sys.argv[1], "rb").read(262144).decode("utf-8", errors="ignore")
base = sys.argv[2]

patterns = [
    r'href=["\']([^"\']*download-token=[^"\']+)["\']',
    r'url=([^"\'>\s]*download-token=[^"\'>\s]+)',
    r'(https?://[^\s"\'<>]*download-token=[^\s"\'<>]+)',
]
for pat in patterns:
    m = re.search(pat, raw, re.IGNORECASE)
    if m:
        print(urljoin(base, html.unescape(m.group(1))))
        sys.exit(0)
sys.exit(1)
PY
}

fetch() {
    local name="$1" url="$2" sum="$3"
    local out="$dest/$name"
    if verify_sha "$sum" "$out"; then
        return 0
    fi
    rm -f "$out"

    local work="$tmp/$name"
    local cookies="$tmp/$name.cookies"
    if ! download_with_retries "$url" "$work" "$cookies"; then
        echo "network: could not download $out from $url. This is not a product or chapter failure." >&2
        return 1
    fi

    if ! verify_sha "$sum" "$work"; then
        if token_url="$(extract_download_token_url "$work" "$url" 2>/dev/null)"; then
            if ! download_with_retries "$token_url" "$work" "$cookies"; then
                echo "network: could not download $out via download-token interstitial." >&2
                return 1
            fi
        fi
    fi

    if ! verify_sha_verbose "$sum" "$work"; then
        echo "fixture sha mismatch for $out (expected $sum). This is not a chapter assertion." >&2
        return 1
    fi

    mv "$work" "$out"
}

fetch "pride-se.epub" "$PRIDE_URL" "$PRIDE_SHA"
fetch "zhaohua.epub" "$ZHAOHUA_URL" "$ZHAOHUA_SHA"

echo "fixture epubs $dest"
