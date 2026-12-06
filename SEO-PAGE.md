# SEO page content — kinetictype (for https://creatorops-studio.com/products/kinetictype)
# Prepared by the free-round builder. The SEO team adds this page to the
# website AFTER the repo is live. Do not publish before the repo exists.

## Page meta
- Slug: /products/kinetictype
- Title: kinetictype — Free Open-Source Kinetic Typography & Shorts Video CLI for AI Agents | CreatorOps Studio
- Meta description: Render a kinetic-type Short from one JSON spec — animated text to a vertical AV1 MP4, with a free offline Rust CLI. MCP server for Claude Code, Cursor & Codex. No Node, no Chrome, no upload, no account. MIT licensed.
- Keywords: kinetic typography cli, kinetic type generator, shorts video cli, remotion alternative, text to video cli, av1 video generator, vertical video generator, mcp video, claude code video
- Canonical: https://creatorops-studio.com/products/kinetictype
- Repo: https://github.com/creatorops-studio/kinetictype

## JSON-LD (SoftwareApplication)
```json
{
  "@context": "https://schema.org",
  "@type": "SoftwareApplication",
  "name": "kinetictype",
  "applicationCategory": "DeveloperApplication",
  "operatingSystem": "Windows, macOS, Linux",
  "offers": {"@type": "Offer", "price": "0", "priceCurrency": "USD"},
  "license": "https://opensource.org/licenses/MIT",
  "programmingLanguage": "Rust",
  "url": "https://creatorops-studio.com/products/kinetictype",
  "downloadUrl": "https://github.com/creatorops-studio/kinetictype",
  "softwareVersion": "0.1.0",
  "description": "Free open-source kinetic typography & Shorts video CLI for AI agents — one JSON timeline spec in, a vertical AV1 MP4 out. Offline, in Rust. MCP server included."
}
```

## H1
kinetictype — Free Open-Source Kinetic Typography & Shorts Video CLI for AI Agents

## Intro (answers the search query in the first paragraph — OPTIMIZED hook, use verbatim)
kinetictype — Remotion for AI Agents: Render a kinetic-type Short from one JSON spec — animated text to a vertical AV1 MP4, with 4.8x fewer tokens than hand-written Remotion code. One offline Rust binary, no Node, no Chrome, no upload, no account. Free.

## H2 sections
### One JSON spec, one Short
`kinetictype render spec.json --output out.mp4` turns a timeline spec — text lines, timing, font, size, colour, position, and one of four animations (fade / slide-up / typewriter / none) — into a vertical AV1 MP4. Validate first with `kinetictype validate` and preview a single frame as PNG before paying for the full render. Two built-in templates (`title-card`, `quote`) get you started; `kinetictype template quote --output my-quote.json` writes one out to edit.

### Built for AI agents first
MCP server with four tools (`render_preview`, `render_video`, `validate_spec`, `list_templates`). An agent that wants the same clip without kinetictype hand-writes a Remotion component (2,213 characters, 553 tokens) plus the render command; kinetictype does the same job from a 420-character spec plus one command (116 tokens) — 4.8x fewer tokens, measured (tokens ≈ chars/4, see the repo README for the full benchmark and the reproduction script).

### Honest about the encode speed
AV1 via rav1e is slow and the README says so plainly: a 3 s 720p clip takes ~40 s to encode on a small VM (0.44 s/frame, speed 10, no SIMD). A 1 s 480p clip takes ~5.6 s. The shipped binary uses rav1e with no assembly so `cargo install` works anywhere with just cargo; with SIMD it is roughly 4–5x faster. If you need a video in seconds, use Remotion or CapCut — kinetictype is for agents that want one offline binary and can wait a minute.

### Free, offline, MIT
Single static binary (2.4 MB), no cloud, no account. No Node runtime, no headless Chrome (~500 MB+ for Remotion), no upload. AV1 only — no H.264 (patent pool), no audio in v1, Latin text only in v1 (no complex shaping). Free core is the whole renderer; Pro (coming later, $10–29/month) adds presets, brand kits and a Cloud API.

## FAQ (for the page + AI search)
- **Is kinetictype really free?** Yes — MIT licensed, free core forever. Pro is a separate paid tier for presets/brand-kits/API features.
- **Does it work offline?** Yes. 100% local; no network calls at all in the free build.
- **How slow is the encode, really?** ~40 s for a 3 s 720p clip (0.44 s/frame) on a 1.5-CPU VM, measured (mean of 3 runs). A 1 s 480p clip takes ~5.6 s. The README publishes the full benchmark table, including the with-SIMD numbers for comparison.
- **Does it replace Remotion?** No — Remotion has thousands of templates, audio, and a real ecosystem. kinetictype is one offline binary for agents that want a kinetic-type Short from one JSON spec with no Node, no Chrome, no upload.
- **What formats does it output?** AV1 video in MP4 (`.mp4`), plus PNG frame previews. No H.264, no audio in v0.1.0.
- **How do I use it with Claude Code?** Add the MCP server block from the repo README to your MCP config; the agent gets `render_preview`, `render_video`, `validate_spec`, `list_templates`.

## Screenshots / media to capture for the page
- Terminal: `validate` + `preview` + `render` on the title-card example (90 frames, encode ~40 s).
- Decoded frame 45 of the title card (KINETIC + "type in motion") as the hero image.
- Terminal: `bench` output (4.8x tokens, encode/render/RSS table).
- The demo GIF from the repo (validate → preview → templates → render a 480p clip, ffprobe confirms av1 480x854 30 frames).
