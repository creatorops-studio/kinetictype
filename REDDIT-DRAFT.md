# Reddit drafts — kinetictype (DRAFTS ONLY, never post without permission)
# Post ONLY after the repo is live (GitHub flag lifted) and main chat says go.
# r/opensource: LATER post (after the combined first-3-tools post has aged
# + community contributions in between, keeping self-promo <10%).
# r/rust: weekly-thread comment only (no standalone showcase — the tool is
# <4 months old and Rule 7 forbids showcase posts for it).
# Other subs (video/Shorts, typography, webdev) were NOT checked — do NOT
# draft or post there until their live rules are read.

## r/opensource — LATER post (flair: Promotional, Rule 2 <10% self-promo, Rule 4 MIT LICENSE ✓, Rule 6 participate in discussion)
Title: kinetictype — render a kinetic-type Short from one JSON spec (AV1 MP4, offline Rust CLI + MCP)

Body:
I built kinetictype because every time I wanted a kinetic-type Short from an AI agent I had to hand-write a Remotion component, install Node, and spin up headless Chrome (~500 MB+) just to render 3 seconds of animated text.

kinetictype is one offline Rust binary: a JSON timeline spec in (text lines, timing, font, size, colour, position, fade / slide-up / typewriter), a vertical AV1 MP4 out. No Node, no Chrome, no upload, no account. MCP server included (`render_preview`, `render_video`, `validate_spec`, `list_templates`).

Honest numbers, measured on a small VM (in the README):
- 4.8x fewer tokens than hand-written Remotion code (116 vs 553 tokens, chars/4)
- But AV1 via rav1e is SLOW: ~40 s to encode a 3 s 720p clip (0.44 s/frame, no SIMD). A 1 s 480p clip takes ~5.6 s. I publish the full benchmark table, including the with-SIMD numbers.
- Peak RSS ~309 MiB at 720p (rav1e lookahead dominates; frames stream, none are all held — was ~744 MB before the streaming fix). No H.264, no audio in v1, Latin text only.

Repo: https://github.com/creatorops-studio/kinetictype (MIT, free)
Product page: https://creatorops-studio.com/products/kinetictype

I'm the author — happy to answer questions, and to hear where the encode time or the spec format hurts most.

## r/rust — weekly "What's Everyone Working on This Week?" thread comment ONLY
Hi — I built kinetictype, a kinetic-typography Shorts renderer in pure Rust: one JSON timeline spec in, a vertical AV1 MP4 out (rav1e, no asm in the shipped binary so `cargo install` works anywhere; my own minimal AV1-in-MP4 muxer because minimp4 only does avc1/hvc1). MCP server included. 4.8x fewer tokens than hand-written Remotion code, but honestly slow to encode (~40 s for a 3 s 720p clip). MIT, free: https://github.com/creatorops-studio/kinetictype — feedback welcome, especially on the muxer (the seq-header-in-band-vs-av1C lesson cost me a day).
