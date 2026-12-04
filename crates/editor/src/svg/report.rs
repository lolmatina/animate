//! The import report: what an SVG import left out or approximated
//! (`docs/design/phase-2-editor.md`, "Milestone 8 plan").

use std::collections::BTreeMap;

use serde::Serialize;

/// At most this many element IDs are listed per item.
const MAX_IDS: usize = 5;

/// What a report item is about.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize)]
#[serde(rename_all = "kebab-case")]
pub enum Kind {
    Text,
    ForeignObject,
    Image,
    Filter,
    Mask,
    Pattern,
    Dash,
    Blend,
    ClipChild,
    ClipDepth,
    RadialShape,
    RadialFocal,
    Spread,
    Join,
    SkewedStroke,
    ClipUnion,
}

/// Whether the content was left out or drawn differently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Effect {
    Dropped,
    Approximated,
}

impl Kind {
    pub fn effect(self) -> Effect {
        match self {
            Self::RadialShape
            | Self::RadialFocal
            | Self::Spread
            | Self::Join
            | Self::SkewedStroke
            | Self::ClipUnion => Effect::Approximated,
            _ => Effect::Dropped,
        }
    }

    fn message(self, n: usize) -> String {
        let count = |one: &str, many: &str| format!("{n} {}", if n == 1 { one } else { many });
        match self {
            Self::Text => format!(
                "{} left out: text isn't supported yet.",
                count("text element", "text elements")
            ),
            Self::ForeignObject => format!(
                "{} left out (HTML content).",
                count("foreignObject element", "foreignObject elements")
            ),
            Self::Image => format!(
                "{} left out: images aren't supported yet.",
                count("image", "images")
            ),
            Self::Filter => format!(
                "{} left out (blurs, shadows and other effects); the layers are imported without them.",
                count("filter", "filters")
            ),
            Self::Mask => format!(
                "{} ignored: the masked layers are imported unmasked.",
                count("mask", "masks")
            ),
            Self::Pattern => format!("{} left out.", count("pattern paint", "pattern paints")),
            Self::Dash => format!(
                "Dashes left out on {}: drawn solid.",
                count("stroke", "strokes")
            ),
            Self::Blend => format!(
                "{} left out: drawn normal.",
                count("blend mode", "blend modes")
            ),
            Self::ClipChild => format!(
                "{} on shapes inside a clipPath ignored.",
                count("clip-path", "clip-paths")
            ),
            Self::ClipDepth => format!(
                "{} nested more than 64 deep left out.",
                count("clip", "clips")
            ),
            Self::RadialShape => format!(
                "{} stretched or skewed: drawn as a circle of the same area.",
                count("radial gradient", "radial gradients")
            ),
            Self::RadialFocal => format!(
                "{} with a focal point: drawn centered.",
                count("radial gradient", "radial gradients")
            ),
            Self::Spread => format!(
                "{} with reflect or repeat: drawn with pad.",
                count("gradient", "gradients")
            ),
            Self::Join => format!(
                "{} drawn as miter.",
                count("miter-clip join", "miter-clip joins")
            ),
            Self::SkewedStroke => format!(
                "{} under a skew or stretch: drawn with an average width.",
                count("stroke", "strokes")
            ),
            Self::ClipUnion => format!(
                "{} with overlapping shapes that have holes: merged approximately.",
                count("clip path", "clip paths")
            ),
        }
    }
}

/// One line of the report.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct ReportItem {
    pub kind: Kind,
    pub effect: Effect,
    pub count: usize,
    pub message: String,
    /// Up to five element IDs, to find them in the source.
    pub ids: Vec<String>,
}

/// Collects report items while mapping.
#[derive(Debug, Default)]
pub(crate) struct Report {
    counts: BTreeMap<Kind, (usize, Vec<String>)>,
}

impl Report {
    /// Counts one occurrence, remembering `id` when it is not empty.
    pub fn add(&mut self, kind: Kind, id: &str) {
        let (n, ids) = self.counts.entry(kind).or_default();
        *n += 1;
        if !id.is_empty() && ids.len() < MAX_IDS && !ids.iter().any(|i| i == id) {
            ids.push(id.to_owned());
        }
    }

    /// The items, dropped ones first, each kind once.
    pub fn items(&self) -> Vec<ReportItem> {
        let mut items: Vec<ReportItem> = self
            .counts
            .iter()
            .map(|(&kind, (n, ids))| ReportItem {
                kind,
                effect: kind.effect(),
                count: *n,
                message: kind.message(*n),
                ids: ids.clone(),
            })
            .collect();
        items.sort_by_key(|i| (i.effect == Effect::Approximated, i.kind));
        items
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn counts_and_ids() {
        let mut r = Report::default();
        for id in ["a", "b", "", "a", "c", "d", "e", "f"] {
            r.add(Kind::Text, id);
        }
        r.add(Kind::Spread, "g");
        let items = r.items();
        assert_eq!(items.len(), 2);
        assert_eq!(items[0].count, 8);
        assert_eq!(items[0].ids, ["a", "b", "c", "d", "e"]);
        assert_eq!(
            items[0].message,
            "8 text elements left out: text isn't supported yet."
        );
        assert_eq!(items[1].effect, Effect::Approximated);
        assert_eq!(
            items[1].message,
            "1 gradient with reflect or repeat: drawn with pad."
        );
    }
}
