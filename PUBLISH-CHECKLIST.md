# Publish checklist — kinetictype (PREPARE ONLY, do NOT execute)
# Run these steps the moment the GitHub account flag lifts.
# Boss order 6/12/2026 07:18: NO public GitHub steps until the flag lifts.

## 0. Preconditions
- [ ] GitHub flag lifted (main chat confirms repos are public-visible again).
- [ ] Local commit exists on branch `main` (see git log below for the hash).
- [ ] Final binary hash matches the audited binary (see REPORT.md hash trail).

## 1. Create the repo (NO owner prefix — `gh repo create creatorops-studio/kinetictype` 404s on /users/)
```sh
cd ~/workspace/creatorops-ai-software/free/kinetictype
gh repo create kinetictype --public --description "kinetictype — Remotion for AI Agents: Render a kinetic-type Short from one JSON spec — animated text to a vertical AV1 MP4, with 4.8x fewer tokens than hand-written Remotion code. One offline Rust binary, no Node, no Chrome, no upload, no account. Free." --homepage https://creatorops-studio.com
git remote -v   # CHECK: origin is often missing after create — add manually if so:
# git remote add origin https://github.com/creatorops-studio/kinetictype.git
```

## 2. Push (branch must be `main`; `git init` defaults to `master`)
```sh
git branch -m master main   # only if needed
git push -u origin main
```

## 3. Topics (20) — via the topics endpoint with --input JSON file.
## A repo PATCH with --field topics does NOT apply; -f names='[...]' gets 422.
```sh
cat > /tmp/kinetictype-topics.json <<'EOF'
{"names": ["rust", "cli", "av1", "video", "kinetic-typography", "shorts", "mp4", "mcp", "ai-agents", "remotion-alternative", "text-to-video", "vertical-video", "rav1e", "offline", "open-source", "fontdue", "tiny-skia", "short-form-video", "tiktok", "youtube-shorts"]}
EOF
gh api repos/creatorops-studio/kinetictype/topics --method PUT --input /tmp/kinetictype-topics.json
```

## 4. Release v0.1.0 (assets keep the binary's basename — the #name rename does not take effect in this gh version)
```sh
cp target/release/kinetictype ./kinetictype
gh release create v0.1.0 ./kinetictype --title "v0.1.0" --notes "First release: kinetic typography & Shorts engine (AV1 MP4) as one offline Rust binary + MCP server. See README for benchmarks (4.8x fewer tokens than hand-written Remotion; ~40 s encode for a 3 s 720p clip, honest)."
```

## 5. Install verification (cargo install --git; if it 401s through the proxy, use CARGO_NET_GIT_FETCH_WITH_CLI=true)
```sh
export PATH="$HOME/.cargo/bin:$PATH"
export CARGO_TARGET_DIR=~/tmp/cargo-verify/kinetictype-install-target
export CARGO_HOME=~/tmp/cargo-verify/kinetictype-install-home
CARGO_NET_GIT_FETCH_WITH_CLI=true cargo install --git https://github.com/creatorops-studio/kinetictype --locked
kinetictype --version   # must print: kinetictype 0.1.0
```

## 6. Metadata verification (BOTH methods; unauthenticated curl can hit the 60/hour shared-IP rate limit — retry later if so; gh api is authoritative)
```sh
gh api repos/creatorops-studio/kinetictype --jq '{name, private, visibility, homepage, description}'
curl -s https://api.github.com/repos/creatorops-studio/kinetictype | grep -E '"homepage"|"private"|"visibility"'
curl -s -o /dev/null -w "%{http_code}\n" https://github.com/creatorops-studio/kinetictype
# Expected: homepage https://creatorops-studio.com, private false, visibility public, 200.
```

## 7. After publish
- [ ] Hand SEO-PAGE.md to the SEO team (parent does this) for https://creatorops-studio.com/products/kinetictype (sitemap 46 -> 47 URLs after xlaudit 45 + fontkit 46).
- [ ] Restore CI: docs/ci.yml.pending -> .github/workflows/ci.yml (needs `gh auth refresh -s workflow` via boss's browser, or the GitHub web UI).
- [ ] Report to main chat: stars + revenue ($0, no Pro yet) + funnel bottleneck.
