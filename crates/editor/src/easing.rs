//! Ease presets (milestone 7 plan): one list shared by the timeline's key
//! menu, the curve editor's menu and the interpolation panel.

use crate::model::Ease;

/// A named ease.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct EasePreset {
    /// Stable name (`"ease-in"`, `"back-out"`, `"sine-in-out"`).
    pub name: &'static str,
    /// Shown label ("Ease in", "Back out", "In-out" within its family).
    pub label: &'static str,
    /// `"basic"`, `"css"`, `"back"` or `"more"`.
    pub group: &'static str,
    /// The family within "More" ("Sine", "Quad"...).
    pub family: Option<&'static str>,
    pub ease: Ease,
}

const fn preset(
    name: &'static str,
    label: &'static str,
    group: &'static str,
    ease: [f32; 4],
) -> EasePreset {
    EasePreset {
        name,
        label,
        group,
        family: None,
        ease: Ease::Cubic(ease),
    }
}

const fn more(
    name: &'static str,
    label: &'static str,
    family: &'static str,
    ease: [f32; 4],
) -> EasePreset {
    EasePreset {
        name,
        label,
        group: "more",
        family: Some(family),
        ease: Ease::Cubic(ease),
    }
}

/// Every preset, in menu order. The CSS and Back values are the CSS
/// keywords and the easings.net "back" curves; "More" is the easings.net
/// cubic family.
pub const PRESETS: &[EasePreset] = &[
    EasePreset {
        name: "hold",
        label: "Hold",
        group: "basic",
        family: None,
        ease: Ease::Hold,
    },
    EasePreset {
        name: "linear",
        label: "Linear",
        group: "basic",
        family: None,
        ease: Ease::Linear,
    },
    preset("ease", "Ease", "css", [0.25, 0.1, 0.25, 1.0]),
    preset("ease-in", "Ease in", "css", [0.42, 0.0, 1.0, 1.0]),
    preset("ease-out", "Ease out", "css", [0.0, 0.0, 0.58, 1.0]),
    preset("ease-in-out", "Ease in-out", "css", [0.42, 0.0, 0.58, 1.0]),
    preset("back-in", "Back in", "back", [0.36, 0.0, 0.66, -0.56]),
    preset("back-out", "Back out", "back", [0.34, 1.56, 0.64, 1.0]),
    preset(
        "back-in-out",
        "Back in-out",
        "back",
        [0.68, -0.6, 0.32, 1.6],
    ),
    more("sine-in", "In", "Sine", [0.12, 0.0, 0.39, 0.0]),
    more("sine-out", "Out", "Sine", [0.61, 1.0, 0.88, 1.0]),
    more("sine-in-out", "In-out", "Sine", [0.37, 0.0, 0.63, 1.0]),
    more("quad-in", "In", "Quad", [0.11, 0.0, 0.5, 0.0]),
    more("quad-out", "Out", "Quad", [0.5, 1.0, 0.89, 1.0]),
    more("quad-in-out", "In-out", "Quad", [0.45, 0.0, 0.55, 1.0]),
    more("cubic-in", "In", "Cubic", [0.32, 0.0, 0.67, 0.0]),
    more("cubic-out", "Out", "Cubic", [0.33, 1.0, 0.68, 1.0]),
    more("cubic-in-out", "In-out", "Cubic", [0.65, 0.0, 0.35, 1.0]),
    more("quart-in", "In", "Quart", [0.5, 0.0, 0.75, 0.0]),
    more("quart-out", "Out", "Quart", [0.25, 1.0, 0.5, 1.0]),
    more("quart-in-out", "In-out", "Quart", [0.76, 0.0, 0.24, 1.0]),
    more("quint-in", "In", "Quint", [0.64, 0.0, 0.78, 0.0]),
    more("quint-out", "Out", "Quint", [0.22, 1.0, 0.36, 1.0]),
    more("quint-in-out", "In-out", "Quint", [0.83, 0.0, 0.17, 1.0]),
    more("expo-in", "In", "Expo", [0.7, 0.0, 0.84, 0.0]),
    more("expo-out", "Out", "Expo", [0.16, 1.0, 0.3, 1.0]),
    more("expo-in-out", "In-out", "Expo", [0.87, 0.0, 0.13, 1.0]),
    more("circ-in", "In", "Circ", [0.55, 0.0, 1.0, 0.45]),
    more("circ-out", "Out", "Circ", [0.0, 0.55, 0.45, 1.0]),
    more("circ-in-out", "In-out", "Circ", [0.85, 0.0, 0.15, 1.0]),
];

/// The preset called `name`.
pub fn preset_named(name: &str) -> Option<&'static EasePreset> {
    PRESETS.iter().find(|p| p.name == name)
}

/// The preset equal to `ease` (cubic numbers within 1e-4), if any.
pub fn preset_of(ease: Ease) -> Option<&'static EasePreset> {
    PRESETS.iter().find(|p| same_ease(p.ease, ease))
}

/// Equal eases, cubic numbers within 1e-4.
pub fn same_ease(a: Ease, b: Ease) -> bool {
    match (a, b) {
        (Ease::Cubic(a), Ease::Cubic(b)) => a.iter().zip(b).all(|(a, b)| (a - b).abs() <= 1e-4),
        _ => a == b,
    }
}

/// The cubic a linear segment turns into when a handle is dragged: the
/// same line, with handles at the thirds.
pub const LINEAR_AS_CUBIC: [f32; 4] = [1.0 / 3.0, 1.0 / 3.0, 2.0 / 3.0, 2.0 / 3.0];

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn presets_are_valid_and_unique() {
        for (i, p) in PRESETS.iter().enumerate() {
            if let Ease::Cubic([x1, _, x2, _]) = p.ease {
                assert!(
                    (0.0..=1.0).contains(&x1) && (0.0..=1.0).contains(&x2),
                    "{}",
                    p.name
                );
            }
            assert!(
                PRESETS[..i]
                    .iter()
                    .all(|q| q.name != p.name && !same_ease(q.ease, p.ease)),
                "{} is not unique",
                p.name
            );
            assert_eq!(p.family.is_some(), p.group == "more");
        }
        assert_eq!(PRESETS.iter().filter(|p| p.group == "more").count(), 21);
        assert_eq!(
            preset_of(Ease::Cubic([0.42, 0.0, 0.58, 1.0])).unwrap().name,
            "ease-in-out"
        );
        assert_eq!(preset_named("hold").unwrap().ease, Ease::Hold);
    }
}
