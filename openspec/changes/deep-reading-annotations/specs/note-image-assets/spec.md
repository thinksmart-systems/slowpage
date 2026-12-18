## Purpose

Let notes and reflections hold pasted images safely.

## ADDED Requirements

### Requirement: Content-addressed validated store
Pasted images SHALL be validated as PNG, JPEG or WebP by magic bytes, limited to 10 MiB, 8192 px per side and 16,777,216 total pixels, and stored once per SHA-256. References SHALL be `assets/<sha256>.<ext>` and reject traversal. Unreferenced assets SHALL be collected.

#### Scenario: Paste the same image twice
- **WHEN** the reader pastes identical bytes in two notes
- **THEN** one file exists and survives until both notes drop it

#### Scenario: Oversized or forged image
- **WHEN** the bytes exceed a cap or do not match their claimed type
- **THEN** the paste is rejected and nothing is written
