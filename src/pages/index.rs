use maud::{DOCTYPE, Markup, html};

/// Landing page for Cabinet of Holdings.
///
/// `GET /`
pub async fn index() -> Markup {
    html! {
        (DOCTYPE)
        html lang="en" {
            head {
                meta charset="utf-8";
                meta name="viewport" content="width=device-width, initial-scale=1";
                title { "Cabinet of Holdings" }
                link rel="stylesheet" href="/static/styles.css";
                script src="/static/htmx.min.js" defer { }
            }
            body {
                main.container {
                    header.hero {
                        h1 { "Cabinet of Holdings" }
                        p.tagline {
                            "Store your Assets, STLs, Instruction Manuals and Projects in one local Cabinet — and find them when you need them."
                        }
                    }

                    section.features {
                        h2 { "Features" }
                        ul.feature-grid {
                            li.card {
                                h3 { "Everything together" }
                                p { "All files of an asset are grouped in one place — no more sorting parts across subfolders." }
                            }
                            li.card {
                                h3 { "Find things fast" }
                                p { "Browse and search your cabinet with preview images and full text search." }
                            }
                            li.card {
                                h3 { "Plain folders" }
                                p { "Your files stay in ordinary folders, so migrating in or out and backing up is easy." }
                            }
                            li.card {
                                h3 { "Self-hosted" }
                                p { "Runs as a single container on your own hardware — your cabinet, your rules." }
                            }
                        }
                    }

                    footer {
                        p.muted { "Cabinet of Holdings v0.1.0 — self-hosted, MIT licensed." }
                    }
                }
            }
        }
    }
}
