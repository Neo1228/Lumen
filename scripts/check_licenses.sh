#!/usr/bin/env bash
# Licence notice gate: every file under assets/ has a known licence, each notice is complete,
# and every packaging script ships the notices.
#
# Usage: scripts/check_licenses.sh
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"

errors=0
fail() {
  echo "  $*" >&2
  errors=$((errors + 1))
}

# A notice must be present and carry a copyright line and the licence's closing terms.
checked="|"
need_notice() {
  local asset="$1" notice="$2" marker
  shift 2
  case "$checked" in *"|$notice|"*) return ;; esac
  checked+="$notice|"
  if [ ! -s "$notice" ]; then
    fail "$asset: missing notice $notice"
    return
  fi
  for marker in "Copyright" "$@"; do
    grep -qF "$marker" "$notice" || fail "$asset: $notice lacks \"$marker\""
  done
}

need_ofl() {
  need_notice "$1" "$2" "SIL OPEN FONT LICENSE" "PERMISSION & CONDITIONS" "TERMINATION" \
    "OTHER DEALINGS IN THE FONT SOFTWARE"
}

while IFS= read -r asset; do
  [ -f "$asset" ] || continue
  case "$asset" in
    assets/fonts/*.txt | assets/*/LICENSE | assets/*/README.md) ;;
    assets/fonts/Geist-*) need_ofl "$asset" assets/fonts/Geist-OFL.txt ;;
    assets/fonts/JetBrainsMono-*) need_ofl "$asset" assets/fonts/JetBrainsMono-OFL.txt ;;
    assets/fonts/NotoSans*) need_ofl "$asset" assets/fonts/NotoSansCJK-OFL.txt ;;
    assets/fonts/Pretendard*) need_ofl "$asset" assets/fonts/Pretendard-LICENSE.txt ;;
    assets/icons/*.svg) need_notice "$asset" assets/icons/LICENSE "ISC License" "The MIT License" ;;
    assets/brand-icons/*.svg) need_notice "$asset" assets/brand-icons/LICENSE "MIT License" ;;
    # Integration marks: each licence recorded in assets/brand-marks/SOURCES.tsv.
    assets/brand-marks/LICENSE-* | assets/brand-marks/SOURCES.tsv) ;;
    assets/brand-marks/airtable.svg | assets/brand-marks/cloudflare.svg | assets/brand-marks/datadog.svg | assets/brand-marks/discord.svg | assets/brand-marks/gitlab.svg | assets/brand-marks/imessage.svg | assets/brand-marks/intercom.svg | assets/brand-marks/iterm2.svg | assets/brand-marks/meta.svg | assets/brand-marks/neon.svg | assets/brand-marks/notion.svg | assets/brand-marks/opencode.svg | assets/brand-marks/pi.svg | assets/brand-marks/sentry.svg | assets/brand-marks/sublimetext.svg | assets/brand-marks/todoist.svg | assets/brand-marks/trae.svg | assets/brand-marks/vercel.svg | assets/brand-marks/xiaomi.svg | assets/brand-marks/zapier.svg | assets/brand-marks/zedindustries.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-simple-icons "CC0 1.0 Universal" ;;
    assets/brand-marks/antigravity.svg | assets/brand-marks/commandcode.svg | assets/brand-marks/goose.svg | assets/brand-marks/hermesagent.svg | assets/brand-marks/kiro.svg | assets/brand-marks/zai.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-lobehub "MIT License" ;;
    assets/brand-marks/slack.svg | assets/brand-marks/vscode.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-devicon "MIT License" "THE SOFTWARE IS PROVIDED" ;;
    assets/brand-marks/gitea.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-gitea "Permission is hereby granted" "THE SOFTWARE IS PROVIDED" ;;
    assets/brand-marks/aug.svg | assets/brand-marks/context7-dark.svg | assets/brand-marks/context7-light.svg | assets/brand-marks/continue.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-thesvg "MIT License" "THE SOFTWARE IS PROVIDED" ;;
    assets/brand-marks/granola-light.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-svgl "MIT License" "THE SOFTWARE IS PROVIDED" ;;
    assets/brand-marks/copilot.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-octicons "MIT License" "THE SOFTWARE IS PROVIDED" ;;
    assets/brand-marks/finder.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-file-icons "Permission to use, copy, modify" ;;
    assets/brand-marks/aider.svg)
      need_notice "$asset" assets/brand-marks/LICENSE-aider "Apache License" "END OF TERMS AND CONDITIONS" ;;
    # Owner files without a file licence: the trademark notice is what ships with them.
    assets/brand-marks/amp-dark.svg | assets/brand-marks/amp-light.svg | assets/brand-marks/ante.svg | assets/brand-marks/atlassian-dark.svg | assets/brand-marks/atlassian-light.svg | assets/brand-marks/azure-devops.svg | assets/brand-marks/bitbucket-dark.svg | assets/brand-marks/bitbucket-light.svg | assets/brand-marks/claude-agent-teams.svg | assets/brand-marks/claude.svg | assets/brand-marks/clickup.svg | assets/brand-marks/cline.svg | assets/brand-marks/codebuddy.svg | assets/brand-marks/cursor.svg | assets/brand-marks/devin.svg | assets/brand-marks/droid.svg | assets/brand-marks/feishu.svg | assets/brand-marks/github-black.svg | assets/brand-marks/github-white.svg | assets/brand-marks/idea.svg | assets/brand-marks/jcode-dark.svg | assets/brand-marks/jcode-light.svg | assets/brand-marks/jira-dark.svg | assets/brand-marks/jira-light.svg | assets/brand-marks/kilo.svg | assets/brand-marks/lark.svg | assets/brand-marks/linear-ink.svg | assets/brand-marks/linear-white.svg | assets/brand-marks/lmstudio.svg | assets/brand-marks/netlify-dark.svg | assets/brand-marks/netlify-light.svg | assets/brand-marks/omp.svg | assets/brand-marks/openclaude.svg | assets/brand-marks/openclaw.svg | assets/brand-marks/opengateway.svg | assets/brand-marks/posthog.svg | assets/brand-marks/qoder-cn.svg | assets/brand-marks/qoder.svg | assets/brand-marks/reasonix.svg | assets/brand-marks/rovo-dark.svg | assets/brand-marks/rovo-light.svg | assets/brand-marks/stripe.svg | assets/brand-marks/supabase.svg | assets/brand-marks/telegram.svg)
      grep -qF "trademarks of their owners" assets/brand-marks/README.md ||
        fail "$asset: assets/brand-marks/README.md lacks the trademark notice"
      ;;
    # Lumen's own artwork, under the project licences.
    assets/blobs/* | assets/lumen* | assets/app-icon/*) ;;
    *) fail "$asset: no licence rule; add its notice and a rule in scripts/check_licenses.sh" ;;
  esac
done < <(git ls-files --cached --others --exclude-standard -- assets)

stage="$(mktemp -d "${TMPDIR:-/tmp}/lumen-notices.XXXXXX")"
trap 'rm -rf "$stage"' EXIT
scripts/install_notices.sh "$stage"
for notice in assets/fonts/*.txt; do
  [ -s "$stage/fonts/${notice##*/}" ] || fail "install_notices.sh does not ship $notice"
done
for notice in LICENSE-APACHE LICENSE-MIT icons/LICENSE brand-icons/LICENSE brand-marks/LICENSE-simple-icons brand-marks/LICENSE-lobehub brand-marks/LICENSE-devicon brand-marks/LICENSE-gitea brand-marks/LICENSE-thesvg brand-marks/LICENSE-svgl brand-marks/LICENSE-octicons brand-marks/LICENSE-file-icons brand-marks/LICENSE-aider brand-marks/README.md glyphon/LICENSE-APACHE glyphon/LICENSE-MIT glyphon/LICENSE-ZLIB; do
  [ -s "$stage/$notice" ] || fail "install_notices.sh does not ship $notice"
done
for script in scripts/package_*.sh; do
  grep -q 'install_notices\.sh' "$script" || fail "$script does not call scripts/install_notices.sh"
done

if [ "$errors" -gt 0 ]; then
  echo "check_licenses: $errors failure(s)" >&2
  exit 1
fi
echo "check_licenses: ok"
