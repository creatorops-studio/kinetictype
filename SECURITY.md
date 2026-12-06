# Security policy

## Reporting a vulnerability

Do not open a public issue. Email the maintainer via the contact listed on
https://creatorops-studio.com and describe the issue, the affected
version, and steps to reproduce. We will acknowledge within 5 business days.

## Scope notes

- This tool reads a JSON timeline spec and a font file you point it at, and
  writes one MP4 (or PNG preview) you name. It never uploads anything
  anywhere: the free build makes zero network calls.
- It never executes code from the spec or the font file: specs are parsed
  as data only, fonts are parsed by `fontdue`/`ttf-parser` as data only.
- It never writes to the spec or the font file (read-only by design).
  `--output` writes only the file you name, after checking the path is
  not a symlink, not a hardlink, and not the input file itself.
- Specs are capped at 1 MiB, fonts at 64 MiB, clips at 1,800 frames and
  30 seconds, so a hostile spec cannot exhaust memory or disk.
- The MP4 it writes contains only the frames it rendered from your spec:
  no metadata, no embedded font, no network-derived content.
