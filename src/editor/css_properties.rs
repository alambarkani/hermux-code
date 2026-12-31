/// Properties that are newer than the CSS syntax, which does not mark them.
const NEWER_PROPERTIES: &[&str] = &[
    "accent-color", "align-tracks", "anchor-name", "animation-composition", "animation-range",
    "animation-range-end", "animation-range-start", "animation-timeline", "appearance", "aspect-ratio",
    "backdrop-filter", "block-size", "border-block", "border-block-color", "border-block-end",
    "border-block-end-color", "border-block-end-style", "border-block-end-width", "border-block-start",
    "border-block-start-color", "border-block-start-style", "border-block-start-width", "border-block-style",
    "border-block-width", "border-end-end-radius", "border-end-start-radius", "border-inline",
    "border-inline-color", "border-inline-end", "border-inline-end-color", "border-inline-end-style",
    "border-inline-end-width", "border-inline-start", "border-inline-start-color",
    "border-inline-start-style", "border-inline-start-width", "border-inline-style", "border-inline-width",
    "border-start-end-radius", "border-start-start-radius", "color-scheme", "column-gap", "contain",
    "contain-intrinsic-block-size", "contain-intrinsic-height", "contain-intrinsic-inline-size",
    "contain-intrinsic-size", "contain-intrinsic-width", "container", "container-name", "container-type",
    "content-visibility", "corner-shape", "counter-set", "field-sizing", "font-optical-sizing",
    "font-palette", "font-synthesis", "font-synthesis-small-caps", "font-synthesis-style",
    "font-synthesis-weight", "font-variant-alternates", "font-variant-east-asian", "font-variant-emoji",
    "font-variation-settings", "forced-color-adjust", "gap", "hyphenate-character", "hyphenate-limit-chars",
    "initial-letter", "inline-size", "inset", "inset-block", "inset-block-end", "inset-block-start",
    "inset-inline", "inset-inline-end", "inset-inline-start", "interpolate-size", "isolation",
    "line-height-step", "margin-block", "margin-block-end", "margin-block-start", "margin-inline",
    "margin-inline-end", "margin-inline-start", "margin-trim", "mask", "mask-border", "mask-clip",
    "mask-composite", "mask-image", "mask-mode", "mask-origin", "mask-position", "mask-repeat", "mask-size",
    "math-depth", "math-style", "max-block-size", "max-inline-size", "min-block-size", "min-inline-size",
    "mix-blend-mode", "offset", "offset-anchor", "offset-distance", "offset-path", "offset-position",
    "offset-rotate", "overflow-anchor", "overflow-block", "overflow-clip-margin", "overflow-inline",
    "overlay", "overscroll-behavior", "overscroll-behavior-block", "overscroll-behavior-inline",
    "overscroll-behavior-x", "overscroll-behavior-y", "padding-block", "padding-block-end",
    "padding-block-start", "padding-inline", "padding-inline-end", "padding-inline-start", "page",
    "paint-order", "place-content", "place-items", "place-self", "position-anchor", "position-area",
    "position-try", "position-try-fallbacks", "position-try-order", "position-visibility",
    "print-color-adjust", "reading-flow", "rotate", "row-gap", "ruby-align", "ruby-position", "scale",
    "scroll-behavior", "scroll-margin", "scroll-margin-block", "scroll-margin-block-end",
    "scroll-margin-block-start", "scroll-margin-bottom", "scroll-margin-inline", "scroll-margin-inline-end",
    "scroll-margin-inline-start", "scroll-margin-left", "scroll-margin-right", "scroll-margin-top",
    "scroll-padding", "scroll-padding-block", "scroll-padding-block-end", "scroll-padding-block-start",
    "scroll-padding-bottom", "scroll-padding-inline", "scroll-padding-inline-end",
    "scroll-padding-inline-start", "scroll-padding-left", "scroll-padding-right", "scroll-padding-top",
    "scroll-snap-align", "scroll-snap-stop", "scroll-snap-type", "scroll-timeline", "scroll-timeline-axis",
    "scroll-timeline-name", "scrollbar-color", "scrollbar-gutter", "scrollbar-width", "shape-image-threshold",
    "shape-margin", "shape-outside", "text-box", "text-box-edge", "text-box-trim", "text-combine-upright",
    "text-decoration-skip-ink", "text-decoration-thickness", "text-emphasis", "text-emphasis-color",
    "text-emphasis-position", "text-emphasis-style", "text-spacing-trim", "text-underline-offset",
    "text-underline-position", "text-wrap", "text-wrap-mode", "text-wrap-style", "timeline-scope",
    "touch-action", "transform-box", "transition-behavior", "translate", "view-timeline",
    "view-timeline-axis", "view-timeline-inset", "view-timeline-name", "view-transition-class",
    "view-transition-name", "white-space-collapse", "zoom",
];

/// Browsers define names with a leading hyphen as they like, and authors do so with two of them.
pub fn is_property(name: &str) -> bool {
    name.starts_with('-') || NEWER_PROPERTIES.binary_search(&name).is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn properties_are_sorted_for_the_search() {
        assert!(NEWER_PROPERTIES.is_sorted());
        assert!(is_property("gap") && is_property("-webkit-app-region"));
        assert!(!is_property("colr"));
    }
}
