use std::sync::LazyLock;

use regex::Regex;

struct Rule(Regex, &'static str);

fn rules() -> &'static [Rule] {
    static RULES: LazyLock<Vec<Rule>> = LazyLock::new(|| {
        [
            (r"!\[[^\]]*\]\([^)]*\)", ""),            // images
            (r"\[\[([^\]|]*\|)?([^\]]*)\]\]", "$2"),  // [[wikilink|alias]]
            (r"\[([^\]]*)\]\([^)]*\)", "$1"),         // [text](url)
            (r"`[^`]*`", ""),                         // inline code
            (r"\$\$?[^$]*\$\$?", ""),                 // math
            (r"<[^>]+>", ""),                         // html tags
            (r"https?://\S+", ""),                    // bare urls
            (r"^\s*(#{1,6}|>|[-*+]|\d+[.)])\s+", ""), // heading, quote, list markers
            (r"^\s*\[[ xX]\]\s+", ""),                // task checkbox left after the list marker
            (r"[*_~]{1,3}", ""),                      // emphasis
        ]
        .into_iter()
        .map(|(re, to)| Rule(Regex::new(re).expect("static regex"), to))
        .collect()
    });
    &RULES
}

/// Reduces a markdown note to the prose you actually wrote, one line per paragraph or list item.
pub fn to_prose(md: &str) -> String {
    let mut body = md;
    if let Some(rest) = md.strip_prefix("---\n") {
        body = rest.split_once("\n---").map_or(rest, |(_, after)| after);
    }
    let mut out = String::new();
    let mut in_code = false;
    for line in body.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") || trimmed.starts_with("~~~") {
            in_code = !in_code;
            continue;
        }
        if in_code || trimmed.starts_with('|') {
            continue;
        }
        let mut line = line.to_string();
        for Rule(re, to) in rules() {
            line = re.replace_all(&line, *to).into_owned();
        }
        if !line.trim().is_empty() {
            out.push_str(line.trim());
            out.push('\n');
        }
    }
    out
}
