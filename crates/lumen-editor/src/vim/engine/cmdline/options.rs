//! `:set`: read and change options.

use super::super::super::NumberFormats;
use super::super::Vim;

impl Vim {
    pub(super) fn set_options(&mut self, arg: &str) -> Result<(), String> {
        let mut report = Vec::new();
        for item in arg.split_whitespace() {
            let (name, value) = match item.split_once('=') {
                Some((n, v)) => (n, Some(v)),
                None => (item, None),
            };
            // `nrformats+=hex`, `nrformats-=octal`, `nrformats^=alpha`
            if let Some(value) = value
                && let Some((list, op)) = name
                    .strip_suffix('+')
                    .map(|n| (n, '+'))
                    .or_else(|| name.strip_suffix('-').map(|n| (n, '-')))
                    .or_else(|| name.strip_suffix('^').map(|n| (n, '+')))
                && matches!(list, "nrformats" | "nf")
            {
                let mut f = self.opts.number_formats;
                set_format_list(&mut f, value, op == '-', true)?;
                self.opts.number_formats = f;
                continue;
            }
            if matches!(name, "nrformats" | "nf") {
                match value {
                    Some(value) => {
                        let mut f = NumberFormats {
                            bin: false,
                            octal: false,
                            hex: false,
                            alpha: false,
                            unsigned: false,
                        };
                        set_format_list(&mut f, value, false, false)?;
                        self.opts.number_formats = f;
                    }
                    None => report.push(self.describe("nrformats").unwrap_or_default()),
                }
                continue;
            }
            let (name, query) = name.strip_suffix('?').map_or((name, false), |n| (n, true));
            let (key, on) = if let Some(rest) = name.strip_prefix("no").filter(|r| option_known(r))
            {
                (rest, false)
            } else if let Some(rest) = name.strip_prefix("inv").filter(|r| option_known(r)) {
                (rest, !self.flag(rest).unwrap_or(false))
            } else {
                (
                    name.strip_suffix('!').unwrap_or(name),
                    !name.ends_with('!') || !self.flag(name.trim_end_matches('!')).unwrap_or(false),
                )
            };
            let o = &mut self.opts;
            match (key, value) {
                ("ignorecase" | "ic", None) => o.ignore_case = on,
                ("smartcase" | "scs", None) => o.smart_case = on,
                ("hlsearch" | "hls", None) => o.hlsearch = on,
                ("incsearch" | "is", None) => o.incsearch = on,
                ("wrapscan" | "ws", None) => o.wrapscan = on,
                ("expandtab" | "et", None) => o.expandtab = on,
                ("autoindent" | "ai", None) => o.autoindent = on,
                ("number" | "nu", None) => o.number = on,
                ("relativenumber" | "rnu", None) => o.relative_number = on,
                ("tabstop" | "ts", Some(v)) => o.tabstop = parse_width(v)?,
                ("shiftwidth" | "sw", Some(v)) => {
                    o.shiftwidth = if v == "0" { 0 } else { parse_width(v)? }
                }
                ("clipboard" | "cb", Some(v)) => o.unnamed_plus = v.contains("unnamed"),
                (k, None)
                    if matches!(
                        k,
                        "tabstop"
                            | "ts"
                            | "shiftwidth"
                            | "sw"
                            | "clipboard"
                            | "cb"
                            | "nrformats"
                            | "nf"
                    ) || query =>
                {
                    report.push(self.describe(k).unwrap_or_default());
                    continue;
                }
                _ => return Err(format!("E518: Unknown option: {item}")),
            }
        }
        if !report.is_empty() {
            self.message = Some(report.join("  "));
        }
        Ok(())
    }

    fn flag(&self, name: &str) -> Option<bool> {
        let o = &self.opts;
        Some(match name {
            "ignorecase" | "ic" => o.ignore_case,
            "smartcase" | "scs" => o.smart_case,
            "hlsearch" | "hls" => o.hlsearch,
            "incsearch" | "is" => o.incsearch,
            "wrapscan" | "ws" => o.wrapscan,
            "expandtab" | "et" => o.expandtab,
            "autoindent" | "ai" => o.autoindent,
            "number" | "nu" => o.number,
            "relativenumber" | "rnu" => o.relative_number,
            _ => return None,
        })
    }

    fn describe(&self, name: &str) -> Option<String> {
        let o = &self.opts;
        match name {
            "nrformats" | "nf" => {
                let f = o.number_formats;
                let names: Vec<&str> = [
                    (f.bin, "bin"),
                    (f.octal, "octal"),
                    (f.hex, "hex"),
                    (f.alpha, "alpha"),
                    (f.unsigned, "unsigned"),
                ]
                .iter()
                .filter(|(on, _)| *on)
                .map(|(_, name)| *name)
                .collect();
                Some(format!("nrformats={}", names.join(",")))
            }
            "tabstop" | "ts" => Some(format!("tabstop={}", o.tabstop)),
            "shiftwidth" | "sw" => Some(format!("shiftwidth={}", o.shiftwidth)),
            "clipboard" | "cb" => Some(format!(
                "clipboard={}",
                if o.unnamed_plus { "unnamedplus" } else { "" }
            )),
            other => self
                .flag(other)
                .map(|on| format!("{}{other}", if on { "  " } else { "no" })),
        }
    }
}
fn option_known(name: &str) -> bool {
    matches!(
        name,
        "ignorecase"
            | "ic"
            | "smartcase"
            | "scs"
            | "hlsearch"
            | "hls"
            | "incsearch"
            | "is"
            | "wrapscan"
            | "ws"
            | "expandtab"
            | "et"
            | "autoindent"
            | "ai"
            | "number"
            | "nu"
            | "relativenumber"
            | "rnu"
    )
}

/// Turn the names in `value` (`bin,hex`) on, or off with `remove`; `merge` keeps the others.
fn set_format_list(
    formats: &mut NumberFormats,
    value: &str,
    remove: bool,
    merge: bool,
) -> Result<(), String> {
    let _ = merge;
    for name in value.split(',').filter(|n| !n.is_empty()) {
        let slot = match name {
            "bin" => &mut formats.bin,
            "octal" => &mut formats.octal,
            "hex" => &mut formats.hex,
            "alpha" => &mut formats.alpha,
            "unsigned" => &mut formats.unsigned,
            other => return Err(format!("E474: Invalid argument: nrformats={other}")),
        };
        *slot = !remove;
    }
    Ok(())
}

fn parse_width(value: &str) -> Result<usize, String> {
    value
        .parse::<usize>()
        .ok()
        .filter(|n| (1..=16).contains(n))
        .ok_or_else(|| format!("E474: Invalid argument: {value}"))
}
