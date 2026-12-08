// ARRL/RAC contest sections, checked against the April 2026 Field Day packet:
// https://www.arrl.org/files/file/Field-Day/2026/2026%20ARRL%20Field%20Day%20Packet%20v1_1.pdf
// https://contests.arrl.org/contestmultipliers.php?a=wve
// Bundled locally so readback works offline. Unknown codes remain loggable.
pub(crate) const SECTIONS: &[(&str, &str)] = &[
    ("CT", "Connecticut"),
    ("EMA", "Eastern Massachusetts"),
    ("ME", "Maine"),
    ("NH", "New Hampshire"),
    ("RI", "Rhode Island"),
    ("VT", "Vermont"),
    ("WMA", "Western Massachusetts"),
    ("ENY", "Eastern New York"),
    ("NLI", "New York City–Long Island"),
    ("NNJ", "Northern New Jersey"),
    ("NNY", "Northern New York"),
    ("SNJ", "Southern New Jersey"),
    ("WNY", "Western New York"),
    ("DE", "Delaware"),
    ("EPA", "Eastern Pennsylvania"),
    ("MDC", "Maryland–DC"),
    ("WPA", "Western Pennsylvania"),
    ("AL", "Alabama"),
    ("GA", "Georgia"),
    ("KY", "Kentucky"),
    ("NC", "North Carolina"),
    ("NFL", "Northern Florida"),
    ("PR", "Puerto Rico"),
    ("SC", "South Carolina"),
    ("SFL", "Southern Florida"),
    ("TN", "Tennessee"),
    ("VA", "Virginia"),
    ("VI", "US Virgin Islands"),
    ("WCF", "West Central Florida"),
    ("AR", "Arkansas"),
    ("LA", "Louisiana"),
    ("MS", "Mississippi"),
    ("NM", "New Mexico"),
    ("NTX", "North Texas"),
    ("OK", "Oklahoma"),
    ("STX", "South Texas"),
    ("WTX", "West Texas"),
    ("EB", "East Bay"),
    ("LAX", "Los Angeles"),
    ("ORG", "Orange"),
    ("PAC", "Pacific"),
    ("SB", "Santa Barbara"),
    ("SCV", "Santa Clara Valley"),
    ("SDG", "San Diego"),
    ("SF", "San Francisco"),
    ("SJV", "San Joaquin Valley"),
    ("SV", "Sacramento Valley"),
    ("AK", "Alaska"),
    ("AZ", "Arizona"),
    ("EWA", "Eastern Washington"),
    ("ID", "Idaho"),
    ("MT", "Montana"),
    ("NV", "Nevada"),
    ("OR", "Oregon"),
    ("UT", "Utah"),
    ("WWA", "Western Washington"),
    ("WY", "Wyoming"),
    ("MI", "Michigan"),
    ("OH", "Ohio"),
    ("WV", "West Virginia"),
    ("IL", "Illinois"),
    ("IN", "Indiana"),
    ("WI", "Wisconsin"),
    ("CO", "Colorado"),
    ("IA", "Iowa"),
    ("KS", "Kansas"),
    ("MN", "Minnesota"),
    ("MO", "Missouri"),
    ("ND", "North Dakota"),
    ("NE", "Nebraska"),
    ("SD", "South Dakota"),
    ("AB", "Alberta"),
    ("BC", "British Columbia"),
    ("GH", "Ontario Golden Horseshoe"),
    ("MB", "Manitoba"),
    ("NB", "New Brunswick"),
    ("NL", "Newfoundland and Labrador"),
    ("NS", "Nova Scotia"),
    ("ONE", "Ontario East"),
    ("ONN", "Ontario North"),
    ("ONS", "Ontario South"),
    ("PE", "Prince Edward Island"),
    ("QC", "Quebec"),
    ("SK", "Saskatchewan"),
    ("TER", "Territories"),
    ("DX", "Outside the US and Canada"),
];

pub fn name(code: &str) -> &'static str {
    let code = code.trim();
    if code.is_empty() {
        return "";
    }
    SECTIONS
        .iter()
        .find(|(key, _)| key.eq_ignore_ascii_case(code))
        .map_or("Unknown", |(_, name)| *name)
}

fn normalized(value: &str) -> String {
    value
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                ' '
            }
        })
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

// These strings never change; prepare them once rather than on every keypress.
static SEARCH_INDEX: std::sync::LazyLock<Vec<(&str, &str, String, String)>> =
    std::sync::LazyLock::new(|| {
        SECTIONS
            .iter()
            .map(|&(code, name)| (code, name, code.to_ascii_lowercase(), normalized(name)))
            .collect()
    });

// Search permits at most one edit per word, so a full edit-distance matrix is
// unnecessary. All inputs here are normalized ASCII.
fn within_one_edit(left: &str, right: &str) -> bool {
    if left.len().abs_diff(right.len()) > 1 {
        return false;
    }
    let (left, right) = (left.as_bytes(), right.as_bytes());
    let (mut i, mut j) = (0, 0);
    let mut edited = false;
    while i < left.len() && j < right.len() {
        if left[i] == right[j] {
            i += 1;
            j += 1;
            continue;
        }
        if edited {
            return false;
        }
        edited = true;
        if left.len() >= right.len() {
            i += 1;
        }
        if right.len() >= left.len() {
            j += 1;
        }
    }
    !edited || (i == left.len() && j == right.len())
}

// Ordered word prefixes support "west new"; one typo per longer word supports
// "westrn new". Exact codes bypass suggestions to preserve fast code entry.
pub fn suggestions(query: &str) -> Vec<(&'static str, &'static str)> {
    if name(query) != "Unknown" {
        return Vec::new();
    }
    let query = normalized(query);
    if query.is_empty() {
        return Vec::new();
    }
    let mut matches: Vec<_> = SEARCH_INDEX
        .iter()
        .filter_map(|(code, name, lower_code, label)| {
            let score = if label == &query {
                0
            } else if lower_code.starts_with(&query) {
                1
            } else if label.starts_with(&query) {
                2
            } else {
                let mut words = label.split_whitespace();
                let mut typos = 0;
                for token in query.split_whitespace() {
                    let cost = words.find_map(|word| {
                        if word.starts_with(token) {
                            Some(0)
                        } else if token.len() >= 4 && within_one_edit(token, word) {
                            Some(1)
                        } else {
                            None
                        }
                    })?;
                    typos += cost;
                }
                if typos > 2 {
                    return None;
                }
                3 + typos
            };
            Some((score, *code, *name))
        })
        .collect();
    matches.sort_unstable();
    matches
        .into_iter()
        .take(5)
        .map(|(_, code, name)| (code, name))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn resolves_sections_without_guessing_unknown_or_obsolete_codes() {
        assert_eq!(name(" scv "), "Santa Clara Valley");
        assert_eq!(name("CT"), "Connecticut");
        assert_eq!(name("GH"), "Ontario Golden Horseshoe");
        assert_eq!(name("TER"), "Territories");
        assert_eq!(name("DX"), "Outside the US and Canada");
        for code in ["ZZZ", "ON", "GTA", "SC V"] {
            assert_eq!(name(code), "Unknown");
        }
        assert_eq!(name("  "), "");
    }

    #[test]
    fn bounded_typo_matching_handles_insertions_deletions_and_substitutions() {
        for (left, right, expected) in [
            ("western", "western", true),
            ("westrn", "western", true),
            ("wextern", "western", true),
            ("wwestern", "western", true),
            ("westernx", "western", true),
            ("westernxx", "western", false),
            ("westren", "western", false),
            ("west", "east", false),
            ("", "", true),
            ("", "a", true),
            ("", "ab", false),
        ] {
            assert_eq!(within_one_edit(left, right), expected, "{left} / {right}");
            assert_eq!(within_one_edit(right, left), expected, "{right} / {left}");
        }
    }

    #[test]
    fn codes_names_prefixes_and_typos_rank_predictably() {
        assert!(suggestions("WNY").is_empty());
        assert!(suggestions(" ").is_empty());
        for query in [
            "western new york",
            " WESTERN   NEW YORK ",
            "western new",
            "west new",
            "westrn new york",
            "westrn new",
        ] {
            assert_eq!(suggestions(query)[0].0, "WNY", "query {query}");
        }
        assert_eq!(suggestions("santa clra valley")[0].0, "SCV");
        assert_eq!(suggestions("maine")[0].0, "ME");
        let ambiguous = suggestions("new york");
        assert!(ambiguous.iter().any(|&(code, _)| code == "ENY"));
        assert!(ambiguous.iter().any(|&(code, _)| code == "WNY"));
        assert!(ambiguous.len() > 1);
        assert!(suggestions("western").len() <= 5);
        assert!(suggestions("xyzxyz").is_empty());
    }
}
