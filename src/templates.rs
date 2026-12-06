//! Built-in templates: two small specs an agent can start from
//! (listed by `kinetictype templates` and the MCP
//! `list_templates` tool). Both use the bundled OFL Lato font and
//! fit the default 720x1280 / 3 s clip.

use crate::spec::{Animation, Line, Spec, XPos};

/// A named template with its spec.
#[derive(Debug, Clone)]
pub struct Template {
    pub name: &'static str,
    pub description: &'static str,
    pub spec: Spec,
}

fn base() -> Spec {
    Spec {
        title: String::new(),
        width: 720,
        height: 1280,
        fps: 30,
        duration_ms: 3000,
        background: "#0B0B0F".into(),
        font: "examples/fixtures/Lato-Regular.ttf".into(),
        lines: vec![],
    }
}

/// All built-in templates.
pub fn templates() -> Vec<Template> {
    vec![
        Template {
            name: "title-card",
            description:
                "Big title fades in, subtitle slides up. For video intros and Shorts openers.",
            spec: Spec {
                title: "Title card".into(),
                lines: vec![
                    Line {
                        text: "KINETIC".into(),
                        start_ms: 0,
                        end_ms: 2200,
                        size: 120,
                        color: "#FFFFFF".into(),
                        x: XPos::Center,
                        y: 560,
                        animation: Animation::Fade,
                        bold: true,
                    },
                    Line {
                        text: "type in motion".into(),
                        start_ms: 600,
                        end_ms: 3000,
                        size: 56,
                        color: "#FFD166".into(),
                        x: XPos::Center,
                        y: 700,
                        animation: Animation::SlideUp,
                        bold: false,
                    },
                ],
                ..base()
            },
        },
        Template {
            name: "quote",
            description: "A quote typed out character by character, then held. For quote Shorts.",
            spec: Spec {
                title: "Quote".into(),
                lines: vec![Line {
                    text: "Simplicity is the soul of efficiency.".into(),
                    start_ms: 0,
                    end_ms: 3000,
                    size: 64,
                    color: "#FFFFFF".into(),
                    x: XPos::Center,
                    y: 640,
                    animation: Animation::Typewriter,
                    bold: false,
                }],
                ..base()
            },
        },
    ]
}

/// Find a template by name.
pub fn find_template(name: &str) -> Option<Template> {
    templates().into_iter().find(|t| t.name == name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn templates_are_valid() {
        for t in templates() {
            assert!(Spec::parse(&serde_json::to_string(&t.spec).unwrap()).is_ok());
        }
    }

    #[test]
    fn find_works() {
        assert!(find_template("title-card").is_some());
        assert!(find_template("nope").is_none());
    }
}
