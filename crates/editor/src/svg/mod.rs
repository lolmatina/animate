//! SVG import (`docs/design/phase-2-editor.md` §7.1, "Milestone 8 plan").
//!
//! [`parse`] reads an SVG with `usvg` (which resolves CSS, `<use>`, units,
//! `viewBox`, basic shapes, arcs and markers) and maps its tree to editor
//! nodes, with a report of what was left out or approximated. It touches no
//! document. [`Tx::import_svg`] inserts the result as one group, in an
//! artboard or in a new artboard sized to the SVG.

mod dump;
mod map;
mod report;

use serde::Serialize;

pub use dump::dump;
pub use report::{Effect, Kind, ReportItem};

use crate::{
    Selection, Tx,
    clipboard::ClipNode,
    editor::{EditError, invalid},
    model::*,
};

/// Larger inputs are refused before parsing.
pub const MAX_BYTES: usize = 10 << 20;

/// What an import creates, and its report.
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct SvgInfo {
    /// The file name, or "Pasted SVG".
    pub name: String,
    /// The SVG's size in px (`width`/`height`, else the `viewBox` size).
    pub width: f32,
    pub height: f32,
    /// Layers the import creates, the top-level group included.
    pub layers: usize,
    /// Empty when the import is exact.
    pub items: Vec<ReportItem>,
}

/// A parsed and mapped SVG, ready to insert.
#[derive(Clone, Debug)]
pub struct SvgImport {
    pub info: SvgInfo,
    /// The top-level group (named after the file), positioned at the
    /// origin: its transform is the `viewBox` mapping.
    pub root: ClipNode,
}

impl SvgImport {
    /// True when nothing in the SVG could be imported.
    pub fn is_empty(&self) -> bool {
        self.root.children.is_empty()
    }
}

/// The name of the import's group and of a new artboard: the file name
/// without `.svg`.
pub fn base_name(name: &str) -> &str {
    let n = name.len();
    if n > 4 && name.is_char_boundary(n - 4) && name[n - 4..].eq_ignore_ascii_case(".svg") {
        &name[..n - 4]
    } else {
        name
    }
}

/// Parses and maps an SVG. Errors are messages for the status bar.
pub fn parse(bytes: &[u8], name: &str) -> Result<SvgImport, String> {
    if bytes.len() > MAX_BYTES {
        return Err(format!("This SVG is larger than {} MB.", MAX_BYTES >> 20));
    }
    if bytes.starts_with(&[0x1f, 0x8b]) {
        return Err("Compressed SVG (.svgz) isn't supported: unzip it first.".into());
    }
    let text = std::str::from_utf8(bytes).map_err(|_| "This SVG isn't UTF-8 text.".to_owned())?;
    let options = usvg::Options {
        // Images are left out (and counted by the scan), so never load them.
        image_href_resolver: usvg::ImageHrefResolver {
            resolve_data: Box::new(|_, _, _| None),
            resolve_string: Box::new(|_, _| None),
        },
        ..usvg::Options::default()
    };
    let tree = usvg::Tree::from_str(text, &options)
        .map_err(|e| format!("This SVG can't be read: {e}."))?;
    let mut mapper = map::Mapper::default();
    scan(text, &mut mapper);
    let root = mapper.root(&tree, base_name(name));
    let size = tree.size();
    Ok(SvgImport {
        info: SvgInfo {
            name: name.to_owned(),
            width: size.width(),
            height: size.height(),
            layers: count(&root),
            items: mapper.report.items(),
        },
        root,
    })
}

fn count(n: &ClipNode) -> usize {
    1 + n.children.iter().map(count).sum::<usize>()
}

/// Counts what `usvg` drops without a trace: text (the `text` feature is
/// off), `foreignObject` and images (never loaded). Elements under
/// `display="none"` are not counted. Also collects the source's IDs.
fn scan(text: &str, mapper: &mut map::Mapper) {
    const SVG: &str = "http://www.w3.org/2000/svg";
    let options = usvg::roxmltree::ParsingOptions {
        allow_dtd: true,
        ..Default::default()
    };
    let Ok(doc) = usvg::roxmltree::Document::parse_with_options(text, options) else {
        return;
    };
    for el in doc.descendants().filter(|n| n.is_element()) {
        if let Some(id) = el.attribute("id") {
            mapper.source_ids.insert(id.to_owned());
        }
        if el.tag_name().namespace() != Some(SVG) {
            continue;
        }
        let kind = match el.tag_name().name() {
            "text" => Kind::Text,
            "foreignObject" => Kind::ForeignObject,
            "image" => Kind::Image,
            _ => continue,
        };
        let mut ancestors = el.ancestors().filter(|a| a.is_element());
        let skip = ancestors.any(|a| {
            a.attribute("display") == Some("none")
                || (a != el && matches!(a.tag_name().name(), "text" | "foreignObject"))
        });
        if !skip {
            mapper.report.add(kind, el.attribute("id").unwrap_or(""));
        }
    }
}

/// Where the workspace puts an import (`Workspace::import_svg`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SvgTarget {
    /// Into this artboard (`None`: the active one), centered; into a new
    /// artboard when the document has none.
    Artboard(Option<ArtboardKey>),
    /// Into a new artboard right of the others.
    New,
    /// A drop at a screen point: into the artboard under it, centered on
    /// the point, or else a new artboard with its top-left corner there.
    At([f32; 2]),
}

/// What an import made.
#[derive(Clone, Debug, PartialEq)]
pub struct SvgResult {
    pub info: SvgInfo,
    pub artboard: ArtboardKey,
    /// The top-level group.
    pub node: NodeKey,
    pub new_artboard: bool,
}

/// Where an import goes, in document terms.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Placement {
    /// Into an artboard, the SVG's center at `center` (artboard space).
    Artboard {
        artboard: ArtboardKey,
        center: [f32; 2],
    },
    /// A new artboard sized to the SVG, its top-left corner at `position`.
    NewArtboard { position: [f32; 2] },
}

impl Tx<'_> {
    /// Inserts an import as one group on top of the artboard's layers (in
    /// either mode, like paste; a new artboard is Design-only). The group
    /// becomes the selection. Returns its artboard and the group.
    pub fn import_svg(
        &mut self,
        import: &SvgImport,
        placement: Placement,
    ) -> Result<(ArtboardKey, NodeKey), EditError> {
        if import.is_empty() {
            return invalid("Nothing in this SVG can be imported.");
        }
        let (w, h) = (import.info.width, import.info.height);
        let mut root = import.root.clone();
        let (artboard, offset) = match placement {
            Placement::Artboard { artboard, center } => {
                self.live_artboard(artboard)?;
                (artboard, [center[0] - w / 2.0, center[1] - h / 2.0])
            }
            Placement::NewArtboard { position } => {
                let artboard = self.add_artboard(ArtboardData {
                    id: String::new(),
                    name: base_name(&import.info.name).to_owned(),
                    width: w,
                    height: h,
                    background: None,
                    position,
                    guides: Vec::new(),
                })?;
                (artboard, [0.0, 0.0])
            }
        };
        // The root's origin is (0, 0), so its x and y are its translation.
        root.data.transform.x += offset[0];
        root.data.transform.y += offset[1];
        let index = self.doc.artboards[artboard].children.len();
        let node = self.insert_clip(artboard, None, index, &root, false)?;
        self.selection = Selection::nodes(vec![node]);
        Ok((artboard, node))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn base_names() {
        assert_eq!(base_name("icon.svg"), "icon");
        assert_eq!(base_name("Logo.SVG"), "Logo");
        assert_eq!(base_name("Pasted SVG"), "Pasted SVG");
        assert_eq!(base_name(".svg"), ".svg");
    }

    #[test]
    fn refuses_svgz_and_bad_input() {
        assert!(
            parse(&[0x1f, 0x8b, 8, 0], "a.svgz")
                .unwrap_err()
                .contains(".svgz")
        );
        assert!(
            parse(&[0xff, 0xfe, 0], "a.svg")
                .unwrap_err()
                .contains("UTF-8")
        );
        assert!(
            parse(b"<svg", "a.svg")
                .unwrap_err()
                .starts_with("This SVG can't be read")
        );
    }

    #[test]
    fn scan_counts_what_usvg_drops() {
        let svg = r#"<svg xmlns="http://www.w3.org/2000/svg" width="10" height="10">
            <text id="t1">a<tspan>b</tspan></text>
            <g display="none"><text id="hidden">c</text></g>
            <image id="i" href="x.png" width="5" height="5"/>
            <foreignObject width="5" height="5"><div xmlns="http://www.w3.org/1999/xhtml">d</div></foreignObject>
            <rect width="10" height="10"/></svg>"#;
        let import = parse(svg.as_bytes(), "a.svg").unwrap();
        let items: Vec<(Kind, usize, Vec<String>)> = import
            .info
            .items
            .iter()
            .map(|i| (i.kind, i.count, i.ids.clone()))
            .collect();
        assert_eq!(
            items,
            [
                (Kind::Text, 1, vec!["t1".to_owned()]),
                (Kind::ForeignObject, 1, vec![]),
                (Kind::Image, 1, vec!["i".to_owned()]),
            ]
        );
        assert_eq!(import.info.layers, 2);
    }
}
