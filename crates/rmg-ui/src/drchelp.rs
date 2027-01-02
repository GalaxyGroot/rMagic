// SPDX-License-Identifier: MIT
//! What a design rule error means and how it is usually fixed, for the DRC manager. Worked
//! out from the words of the rule in the technology file, such as "Metal1 spacing < 0.14um
//! (met1.2)" or "N-Well width must be at least 10 (MOSIS rule #1.1)".

/// The explanation of a rule.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Help {
    /// what the rule asks for
    pub what: String,
    /// what usually helps, the most likely first
    pub fixes: Vec<String>,
    /// the name of the rule in the process's manual (`met1.2`)
    pub name: Option<String>,
}

/// What kind of rule the words describe.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Angle,
    Hole,
    Area,
    Density,
    Grid,
    Forbidden,
    Spacing,
    Margin,
    TooWide,
    Width,
    Other,
}

fn kind(rule: &str) -> Kind {
    let t = rule.to_lowercase();
    let has = |words: &[&str]| words.iter().any(|w| t.contains(w));
    if has(&["angle", "degree", "bend"]) {
        Kind::Angle
    } else if has(&["hole"]) {
        Kind::Hole
    } else if has(&["density", "coverage"]) {
        Kind::Density
    } else if has(&[" area"]) {
        Kind::Area
    } else if has(&["grid"]) {
        Kind::Grid
    } else if has(&[
        "cannot",
        "can't",
        "can not",
        "must not",
        "may not",
        "not allowed",
        "not permitted",
        "illegal",
        "prohibited",
        "missing",
        "must be in",
        "must be inside",
    ]) {
        Kind::Forbidden
    } else if has(&["spacing", "space ", "separat", "away from", "distance"]) {
        Kind::Spacing
    } else if has(&["overhang", "overlap", "surround", "enclos", "exten"]) {
        Kind::Margin
    } else if has(&["width", "length"]) {
        if has(&["maximum", "max ", "at most"]) || t.contains('>') {
            Kind::TooWide
        } else {
            Kind::Width
        }
    } else if has(&[" to "]) && t.contains('<') {
        Kind::Spacing
    } else {
        Kind::Other
    }
}

/// The value the rule asks for, with its unit: what follows the last `<` or `>`, or "at
/// least", "at most", "by", "be", "within" (`0.14um`).
fn value(rule: &str) -> Option<String> {
    let text = without_name(rule).0;
    let number = |s: &str| {
        let s = s.trim_start();
        let n = s.find(|c: char| c.is_whitespace()).unwrap_or(s.len());
        let w = s[..n].trim_end_matches([',', ';', '.']);
        (w.starts_with(|c: char| c.is_ascii_digit())).then(|| w.to_string())
    };
    if let Some(i) = text.rfind(['<', '>']) {
        return number(text[i + 1..].trim_start_matches('='));
    }
    ["at least ", "at most ", " by ", " be ", " within "]
        .iter()
        .find_map(|w| number(&text[text.find(w)? + w.len()..]))
}

/// The rule without the name in parentheses at its end, and that name.
fn without_name(rule: &str) -> (&str, Option<&str>) {
    let t = rule.trim();
    match (t.ends_with(')'), t.rfind('(')) {
        (true, Some(i)) if i > 0 => (t[..i].trim_end(), Some(t[i + 1..t.len() - 1].trim())),
        _ => (t, None),
    }
}

/// Explain the rule whose text is `rule`.
pub fn explain(rule: &str) -> Help {
    let (text, name) = without_name(rule);
    let need = value(rule);
    let least = |what: &str| match &need {
        Some(v) => format!("{what} at least {v}"),
        None => format!("{what} more"),
    };
    let wired = "On the pin of a PDK device, or at a contact, the wire you still have to draw \
                 often fixes it.";
    let (what, fixes): (String, Vec<String>) = match kind(text) {
        Kind::Width => (
            "A shape is narrower than the process can make reliably.".into(),
            vec![
                format!("{}.", least("Make the shape at the mark wider:")),
                "If it is a thin sliver left over between shapes, erase it or fill it.".into(),
                "For a contact or via, paint it with the PDK's own size, not by hand.".into(),
            ],
        ),
        Kind::TooWide => (
            "A shape is larger than the rule allows.".into(),
            vec![
                match &need {
                    Some(v) => format!("Make the shape at the mark at most {v} wide or long."),
                    None => "Make the shape at the mark smaller.".into(),
                },
                "Split it into several shapes side by side.".into(),
            ],
        ),
        Kind::Spacing => (
            "Two shapes are too close together: they could touch on the chip, or disturb each \
             other."
                .into(),
            vec![
                format!("{}.", least("Move them apart: the gap has to be")),
                "If both belong to the same net, fill the gap instead, so that they are one shape."
                    .into(),
                "If the mark is at the edge of a cell, move the whole cell.".into(),
            ],
        ),
        Kind::Area => (
            "A separate piece of a layer is so small that it could lift off the chip.".into(),
            vec![
                match &need {
                    Some(v) => format!("Make the piece larger: its area has to be at least {v}."),
                    None => "Make the piece larger.".into(),
                },
                wired.into(),
            ],
        ),
        Kind::Hole => (
            "A hole in a layer is too small to be made.".into(),
            vec![
                "Fill the hole with the same layer.".into(),
                match &need {
                    Some(v) => format!("Or make it larger: its area has to be over {v}."),
                    None => "Or make it larger.".into(),
                },
            ],
        ),
        Kind::Margin => {
            let mut fixes = vec![format!(
                "{}.",
                least("Paint the outer layer further past the inner one at the mark:")
            )];
            if text.contains("one direction") {
                fixes.push(
                    "Two opposite sides are enough: left and right, or above and below.".into(),
                );
            }
            fixes.push(wired.into());
            (
                "One layer does not reach far enough past another, so a small shift between the \
                 layers on the chip would break the connection or the device."
                    .into(),
                fixes,
            )
        }
        Kind::Angle => (
            "An edge runs in a direction that this layer does not allow.".into(),
            vec!["Draw the shape with the angles named in the rule.".into()],
        ),
        Kind::Density => (
            "An area has too much or too little of a layer, which makes the chip uneven.".into(),
            vec!["Add or remove fill. This is usually done for the whole chip at the end.".into()],
        ),
        Kind::Grid => (
            "A corner is not on the manufacturing grid.".into(),
            vec!["Move the edge to the grid, or draw the shape again with the grid on.".into()],
        ),
        Kind::Forbidden => (
            "These layers may not meet in this way, or something that belongs here is missing."
                .into(),
            vec![
                "Check which layers lie at the mark: put the box there, press s over each shape, \
                 and read the console."
                    .into(),
                "If two cells overlap there, move them apart.".into(),
            ],
        ),
        Kind::Other => (
            "The technology file checks this rule, but rMagic has no explanation for its words."
                .into(),
            vec!["Look at the shapes at the mark and compare them with the rule's text.".into()],
        ),
    };
    Help {
        what,
        fixes,
        name: name.filter(|n| !n.is_empty()).map(String::from),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rules_are_told_apart() {
        for (rule, k, v) in [
            ("Metal1 width < 0.14um (met1.1)", Kind::Width, "0.14um"),
            ("Metal1 spacing < 0.14um (met1.2)", Kind::Spacing, "0.14um"),
            (
                "Metal1 > 3um spacing to unrelated m1 < 0.28um (met1.3b)",
                Kind::Spacing,
                "0.28um",
            ),
            (
                "Metal1 minimum area < 0.083um^2 (met1.6)",
                Kind::Area,
                "0.083um^2",
            ),
            (
                "Min area of metal1 holes > 0.14um^2 (met1.7)",
                Kind::Hole,
                "0.14um^2",
            ),
            (
                "Metal1 overlap of Via1 < 0.03um in one direction (via.5a - via.4a)",
                Kind::Margin,
                "0.03um",
            ),
            (
                "poly overhang of transistor < 0.13um (poly.8)",
                Kind::Margin,
                "0.13um",
            ),
            (
                "Diffusion contact to gate < 0.055um (licon.11)",
                Kind::Spacing,
                "0.055um",
            ),
            (
                "N-Well width must be at least 10 (MOSIS rule #1.1)",
                Kind::Width,
                "10",
            ),
            (
                "Opposite well contacts must be separated by 6 (MOSIS rule #2.4)",
                Kind::Spacing,
                "6",
            ),
            ("RDL must surround glass cut by 10um", Kind::Margin, "10um"),
        ] {
            assert_eq!(kind(without_name(rule).0), k, "{rule}");
            assert_eq!(value(rule).as_deref(), Some(v), "{rule}");
            assert!(explain(rule).fixes.iter().any(|f| f.contains(v)), "{rule}");
        }
        assert_eq!(kind("Only 90 degree angles permitted on poly"), Kind::Angle);
        assert_eq!(kind("pFET cannot abut N-diffusion"), Kind::Forbidden);
        assert_eq!(kind("Transistor overhang is missing"), Kind::Forbidden);
        let h = explain("Metal1 width < 0.14um (met1.1)");
        assert_eq!(h.name.as_deref(), Some("met1.1"));
        // words it does not know: no invented advice
        assert_eq!(kind("Something else entirely"), Kind::Other);
        assert_eq!(explain("").name, None);
    }
}
