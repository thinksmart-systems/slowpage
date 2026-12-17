#!/usr/bin/env bash
set -euo pipefail

# Layer 2 enforcement of `.cursor/skills/slowpage-design/SKILL.md`:
# - Ban emoji icons in production `apps/macos/src` code (icons must come from IconMCP).
# - Restrict hardcoded `.font_family(... "...")` literals in `apps/macos/src` to approved Slowpage faces.

ROOT="${SLOWPAGE_QUALITY_ROOT:-$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)}"
TARGET_DIR="$ROOT/apps/macos/src"

if [[ ! -d "$TARGET_DIR" ]]; then
    echo "lint-ui-design: ok (no apps/macos/src directory)"
    exit 0
fi

perl -CSD -e '
use strict;
use warnings;

my $root = shift @ARGV;
my %approved_fonts = map { $_ => 1 } (
    "SF Pro",
    "PingFang SC",
    "Iowan Old Style",
    "Songti SC",
    "EB Garamond",
    "Noto Serif CJK SC",
    "Menlo",
    "Helvetica Neue",
    "Baskerville",
    "-apple-system",
    "system-ui",
);

my $failed = 0;

for my $file (@ARGV) {
    open my $fh, "<:encoding(UTF-8)", $file or die "open $file: $!";
    my $rel = $file;
    $rel =~ s/^\Q$root\E\///;
    my $line_no = 0;
    while (my $line = <$fh>) {
        $line_no++;
        # Stop scanning once inline unit-test module begins.
        last if $line =~ /^\s*#\[cfg\(test\)\]/;
        # Skip pure line comments.
        next if $line =~ /^\s*\/\//;

        # 1. Ban emoji icons (allow U+2713 checkmark symbol).
        if ($line =~ /([\x{1F300}-\x{1FAFF}\x{2600}-\x{26FF}\x{2700}-\x{2712}\x{2714}-\x{27BF}])/) {
            my $cp = sprintf("U+%04X", ord($1));
            print STDERR "error: $rel:$line_no contains banned emoji icon ($cp); icons must come from IconMCP (see .cursor/skills/slowpage-design/SKILL.md)\n";
            $failed = 1;
        }

        # 2. Ban unapproved hardcoded font family literals.
        while ($line =~ /\.font_family\s*\([^"\n]*"([^"]+)"/g) {
            my $font = $1;
            if (!$approved_fonts{$font}) {
                print STDERR "error: $rel:$line_no uses unapproved hardcoded font \"$font\" (see .cursor/skills/slowpage-design/SKILL.md)\n";
                $failed = 1;
            }
        }
    }
    close $fh;
}

exit $failed;
' "$ROOT" $(find "$TARGET_DIR" -type f -name '*.rs' | sort)

echo "lint-ui-design: ok"
