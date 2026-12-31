//! Keys that announce themselves: a fixed beginning and a long random tail. The shapes follow what
//! the services issue and were compared with the public betterleaks rules. A finding stops a
//! commit, so the tail asked for is near the length a real key has.

/// Prefix, shortest tail and rule of a provider key; a longer prefix stands before a shorter one
/// it begins with.
pub(super) const PREFIXES: [(&str, usize, &str); 80] = [
    ("sk-ant-", 16, "anthropic-key"),
    ("sk-proj-", 16, "openai-key"),
    ("sk-", 16, "api-secret-key"),
    ("gsk_", 40, "groq-key"),
    ("xai-", 60, "xai-key"),
    ("pplx-", 40, "perplexity-key"),
    ("csk-", 40, "cerebras-key"),
    ("nvapi-", 50, "nvidia-key"),
    ("r8_", 30, "replicate-token"),
    ("tgp_v1_", 40, "together-key"),
    ("llx-", 40, "llamacloud-key"),
    ("jina_", 50, "jina-key"),
    ("tvly-", 30, "tavily-key"),
    ("lsv2_", 32, "langsmith-key"),
    ("wandb_v1_", 60, "wandb-key"),
    ("AIza", 30, "google-api-key"),
    ("AQ.Ab8RN6", 40, "google-api-key"),
    ("ABSK", 100, "aws-bedrock-key"),
    ("hf_", 30, "huggingface-token"),
    ("api_org_", 34, "huggingface-token"),
    ("dapi", 32, "databricks-token"),
    ("ghp_", 20, "github-token"),
    ("gho_", 20, "github-token"),
    ("ghu_", 20, "github-token"),
    ("ghs_", 20, "github-token"),
    ("ghr_", 20, "github-token"),
    ("github_pat_", 20, "github-token"),
    ("glpat-", 20, "gitlab-token"),
    ("gldt-", 20, "gitlab-token"),
    ("glrt-", 20, "gitlab-token"),
    ("glcbt-", 20, "gitlab-token"),
    ("glptt-", 40, "gitlab-token"),
    ("glsoat-", 20, "gitlab-token"),
    ("glagent-", 50, "gitlab-token"),
    ("gloas-", 60, "gitlab-token"),
    ("npm_", 30, "npm-token"),
    ("pypi-AgE", 50, "pypi-token"),
    ("rubygems_", 48, "rubygems-token"),
    ("dckr_pat_", 27, "docker-token"),
    ("dckr_oat_", 32, "docker-token"),
    ("xoxb-", 10, "slack-token"),
    ("xoxa-", 10, "slack-token"),
    ("xoxp-", 10, "slack-token"),
    ("xoxr-", 10, "slack-token"),
    ("xoxd-", 60, "slack-token"),
    ("xapp-", 10, "slack-token"),
    ("sk_live_", 16, "stripe-key"),
    ("rk_live_", 16, "stripe-key"),
    ("SG.", 20, "sendgrid-key"),
    ("hvs.", 90, "vault-token"),
    ("hvb.", 130, "vault-token"),
    ("dop_v1_", 64, "digitalocean-token"),
    ("doo_v1_", 64, "digitalocean-token"),
    ("dor_v1_", 64, "digitalocean-token"),
    ("cfut_", 48, "cloudflare-token"),
    ("cfat_", 48, "cloudflare-token"),
    ("vcp_", 56, "vercel-token"),
    ("vck_", 56, "vercel-token"),
    ("vci_", 56, "vercel-token"),
    ("vca_", 56, "vercel-token"),
    ("vcr_", 56, "vercel-token"),
    ("sbp_", 40, "supabase-token"),
    ("sb_secret_", 31, "supabase-token"),
    ("figd_", 38, "figma-token"),
    ("lin_api_", 40, "linear-key"),
    ("ntn_", 40, "notion-token"),
    ("ATATT", 100, "atlassian-token"),
    ("PMAK-", 50, "postman-key"),
    ("HRKU-AA", 58, "heroku-key"),
    ("sntrys_eyJ", 40, "sentry-token"),
    ("sntryu_", 64, "sentry-token"),
    ("glsa_", 32, "grafana-token"),
    ("pul-", 40, "pulumi-token"),
    ("shpat_", 32, "shopify-token"),
    ("shpca_", 32, "shopify-token"),
    ("shppa_", 32, "shopify-token"),
    ("shpss_", 32, "shopify-token"),
    ("tskey-auth-", 16, "tailscale-key"),
    ("tskey-api-", 16, "tailscale-key"),
    ("AGE-SECRET-KEY-1", 58, "age-key"),
];

/// Whether some key starts with this byte: `A` and `e` also start AWS keys and web tokens.
pub(super) const STARTS: [bool; 256] = {
    let mut starts = [false; 256];
    starts[b'A' as usize] = true;
    starts[b'e' as usize] = true;
    let mut row = 0;
    while row < PREFIXES.len() {
        starts[PREFIXES[row].0.as_bytes()[0] as usize] = true;
        row += 1;
    }
    starts
};
