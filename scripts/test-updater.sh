#!/bin/bash
set -euo pipefail
cd "$(dirname "$0")/.."
work="$(mktemp -d)"
trap 'rm -rf "$work"' EXIT
xcrun swiftc -warnings-as-errors -typecheck -target arm64-apple-macosx14.0 apps/macos/updater/*.swift
xcrun swiftc -warnings-as-errors apps/macos/updater/Release.swift apps/macos/updater/Installer.swift scripts/updater.test.swift -o "$work/check"
"$work/check"
