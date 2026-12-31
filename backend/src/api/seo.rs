// SPDX-License-Identifier: AGPL-3.0-or-later

//! Server-Side SEO HTML injection for indexable SPA routes.
//!
//! Injects route-specific `<title>`, `<meta name="description">`, `<link rel="canonical">`,
//! Open Graph / Twitter Card tags (with `og-card.png`), `FAQPage` JSON-LD, and semantic
//! `<noscript>` copy into `index.html` before any JavaScript runs so Google, Bing, ChatGPT
//! Search, Facebook, X, Discord, Reddit, and Pinterest always see unique route metadata.

pub const SITE_ORIGIN: &str = "https://natalischart.com";
pub const OG_IMAGE_URL: &str = "https://natalischart.com/og-card.png";

const HEAD_START: &str = "<!-- SEO_HEAD_START -->";
const HEAD_END: &str = "<!-- SEO_HEAD_END -->";
const NOSCRIPT_START: &str = "<!-- SEO_NOSCRIPT_START -->";
const NOSCRIPT_END: &str = "<!-- SEO_NOSCRIPT_END -->";

pub struct SeoRouteMeta {
    pub path: &'static str,
    pub title: &'static str,
    pub description: &'static str,
    pub heading: &'static str,
    pub body_summary: &'static str,
    pub faqs: &'static [(&'static str, &'static str)],
}

pub const SEO_ROUTE_METAS: &[SeoRouteMeta] = &[
    SeoRouteMeta {
        path: "/free-birth-chart",
        title: "Free Natal Birth Chart Calculator (Swiss Ephemeris DE441) — NatalisChart",
        description: "Calculate an exact sub-arcsecond natal birth chart with 5 house systems, Tropical or Sidereal (Lahiri) zodiac, interactive SVG wheel, and grounded AI readings.",
        heading: "Free Natal Birth Chart Calculator",
        body_summary: "Compute your exact sub-arcsecond natal birth chart using NASA JPL DE441 / Swiss Ephemeris precision. Explore 13 placements, essential dignities, 5 house systems (Placidus, Whole Sign, Equal, Koch, Porphyry), Tropical and Sidereal (Lahiri) zodiacs, geometric aspect patterns, SVG/PNG exports, and grounded AI readings.",
        faqs: &[
            (
                "How accurate is the NatalisChart birth chart calculator?",
                "Every chart is calculated with the Swiss Ephemeris DE441 planetary engine for sub-arcsecond accuracy across years 1800–2399, paired with offline IANA timezone rules and 237,860+ GeoNames cities plus OpenStreetMap fallback.",
            ),
            (
                "Do I need to create an account to calculate my birth chart?",
                "No. Unlimited birth chart calculations across all 6 engines, interactive SVG wheels, and Markdown/PNG exports are completely free without signing up.",
            ),
            (
                "Can I calculate a birth chart without knowing my exact birth time?",
                "Yes. Check Unknown birth time to calculate planetary signs and aspects using local solar noon while safely omitting time-sensitive Ascendant, Midheaven, and house cusps.",
            ),
        ],
    },
    SeoRouteMeta {
        path: "/synastry-calculator",
        title: "Free Synastry Compatibility Calculator & Bi-Wheel — NatalisChart",
        description: "Compare two birth charts with a zero-overlap Bi-Wheel SVG, mutual house overlays, tightened synastry orbs, and double-whammy detection.",
        heading: "Free Synastry Compatibility Calculator",
        body_summary: "Compare two birth charts side-by-side with an interactive zero-overlap Bi-Wheel SVG, mutual house overlays, tightened synastry orbs, and automatic double-whammy aspect detection — free and private in your browser.",
        faqs: &[
            (
                "What is a synastry double-whammy aspect?",
                "A double-whammy happens when two planets form mutual aspects between both people in both directions (for example, Person A Venus aspecting Person B Mars and Person B Venus aspecting Person A Mars). NatalisChart detects them automatically.",
            ),
            (
                "Does the synastry calculator show house overlays?",
                "Yes. When both birth times are provided, NatalisChart calculates mutual house overlays showing which house of your partner's chart each of your planets activates.",
            ),
            (
                "Can I export or share my synastry chart?",
                "Yes. You can download a crisp vector SVG, 2x PNG Bi-Wheel, Markdown summary report, or vertical 1080×1920 Synastry Story Card PNG for free.",
            ),
        ],
    },
    SeoRouteMeta {
        path: "/sidereal-chart",
        title: "Free Sidereal (Lahiri) Birth Chart Calculator — NatalisChart",
        description: "Generate a true Sidereal (Lahiri ayanamsa) Vedic-ready birth chart with exact degrees, house cusps, dignities, and aspect matrix.",
        heading: "Free Sidereal (Lahiri) Birth Chart",
        body_summary: "Pre-configured to Sidereal (Lahiri ayanamsa) using Swiss Ephemeris DE441 precision. Switch effortlessly between Tropical and Sidereal zodiacs and compare Placidus, Whole Sign, Equal, Koch, or Porphyry house systems for free.",
        faqs: &[
            (
                "Why is my Sidereal sign different from my Tropical sign?",
                "The Sidereal zodiac adjusts for the precession of the equinoxes using the Lahiri ayanamsa (~24° offset today), aligning zodiac signs closer to the observable constellations. Roughly 80% of people shift at least one major sign.",
            ),
            (
                "Which ayanamsa does NatalisChart use?",
                "NatalisChart uses the standard Lahiri (Chitrapaksha) ayanamsa computed directly by the Swiss Ephemeris DE441 engine for Vedic-ready consistency.",
            ),
            (
                "Can I use Whole Sign houses with my Sidereal chart?",
                "Yes. Select Whole Sign in the Houses dropdown at any time — all 5 house systems are completely free on both Tropical and Sidereal charts.",
            ),
        ],
    },
    SeoRouteMeta {
        path: "/solar-return-calculator",
        title: "Free Solar Return Chart Calculator (Sub-Arcsecond) — NatalisChart",
        description: "Solve your exact birthday-to-birthday Solar Return instant to under 0.001 arcseconds with optional relocation city support.",
        heading: "Free Solar Return Calculator",
        body_summary: "Find your exact annual Solar Return chart solved via Newton-Raphson root-finding to under 0.001 arcseconds, including optional birthday relocation city support to explore how shifting locations affects your year-ahead house placements.",
        faqs: &[
            (
                "What is a Solar Return chart?",
                "A Solar Return is cast for the exact moment the transiting Sun returns to the precise degree, minute, and second of your natal Sun each year, highlighting key themes from one birthday to the next.",
            ),
            (
                "Can I relocate my Solar Return chart to a different city?",
                "Yes. Enter any city in the Solar Return panel to cast your birthday return chart for where you plan to celebrate or compare relocation angles.",
            ),
            (
                "Why is my Solar Return sometimes a day before or after my birthday?",
                "Because the solar year is roughly 365.2422 days long and leap years reset the calendar, the exact Sun Return moment drifts slightly each year.",
            ),
        ],
    },
    SeoRouteMeta {
        path: "/rising-sign-calculator",
        title: "Free Rising Sign (Ascendant) Calculator — NatalisChart",
        description: "Find your exact Rising sign (Ascendant) degree, house cusps, and chart ruler using sub-arcsecond Swiss Ephemeris DE441 math and automatic timezone lookup.",
        heading: "Free Rising Sign (Ascendant) Calculator",
        body_summary: "Calculate your exact Rising sign (Ascendant), degree, traditional and modern chart ruler, and full house cusp grid using Swiss Ephemeris DE441 precision and automatic historical timezone resolution.",
        faqs: &[
            (
                "Why do I need my exact birth time for my Rising sign?",
                "Earth rotates one full zodiac degree roughly every 4 minutes, so the Rising sign (Ascendant) changes approximately every 2 hours. Even a 15-minute difference can shift your Rising sign near a cusp.",
            ),
            (
                "What is the difference between my Sun, Moon, and Rising sign?",
                "Your Sun sign reflects core identity and goals, your Moon sign describes emotional needs and instincts, and your Rising sign represents first impressions and the starting point of your 1st house.",
            ),
            (
                "Does NatalisChart calculate my chart ruler too?",
                "Yes. Alongside your exact Ascendant degree, NatalisChart identifies your chart ruler, essential dignity, house placement, and aspects.",
            ),
        ],
    },
    SeoRouteMeta {
        path: "/moon-sign-calculator",
        title: "Free Moon Sign Calculator (Swiss Ephemeris) — NatalisChart",
        description: "Calculate your exact Moon sign, degree, lunar phase, and emotional archetype with NASA JPL DE441 precision across Tropical and Sidereal zodiacs.",
        heading: "Free Moon Sign Calculator",
        body_summary: "Discover your exact Moon sign, zodiac degree, and plain-English emotional archetype using sub-arcsecond Swiss Ephemeris DE441 math across both Tropical and Sidereal (Lahiri) zodiacs.",
        faqs: &[
            (
                "Can I find my Moon sign if I do not know my birth time?",
                "Often yes. Because the Moon stays in one sign for roughly 2.5 days, most birthdays yield the same Moon sign all day. If the Moon changed signs on your birth date, NatalisChart flags the ±6.5° daily range.",
            ),
            (
                "What does my Moon sign represent in astrology?",
                "Your Moon sign describes your instinctive emotional responses, comfort habits, inner needs, and how you process stress and closeness behind the scenes.",
            ),
            (
                "Can I download a shareable Moon and Big Three card?",
                "Yes. Click Story Card (9:16) or Square Card (1:1) below your chart to download a clean gold-and-midnight PNG showing your Sun, Moon, Rising, and element balance.",
            ),
        ],
    },
    SeoRouteMeta {
        path: "/big-three-calculator",
        title: "Free Sun, Moon & Rising (Big Three) Calculator — NatalisChart",
        description: "Instant Sun, Moon, and Rising sign calculator with plain-English archetype summaries, element balance, and downloadable Instagram Story (9:16) & Square (1:1) share cards.",
        heading: "Free Sun, Moon & Rising (Big Three) Calculator",
        body_summary: "See your complete Big Three — Sun identity, Moon inner world, and Rising first impression — with plain-English archetype cards, element balance bars, and one-click Instagram Story (9:16) and Square (1:1) PNG downloads.",
        faqs: &[
            (
                "What are the Big Three in astrology?",
                "Your Big Three are your Sun sign (core identity), Moon sign (emotional landscape), and Rising sign / Ascendant (outward style and first impression). Together they form the fastest summary of a birth chart.",
            ),
            (
                "Are the Big Three Story and Square share cards free to download?",
                "Yes. Both the 1080×1920 vertical Story Card (Instagram, TikTok, Pinterest) and the 1080×1080 Square Card (X, Facebook, Instagram feed) are free with no account required.",
            ),
            (
                "Can I generate a full Big Three reading and PDF report?",
                "Yes. Create a free account for 1 monthly AI Visual Digest reading, grab the $4.99 One-Time Chart Pass with no subscription, or upgrade to Natalis Pro for 60 monthly Deep Dive readings and printable PDFs.",
            ),
        ],
    },
    SeoRouteMeta {
        path: "/pricing",
        title: "Pricing — NatalisChart (Free, $4.99 Chart Pass & Pro Plans)",
        description: "Simple, transparent pricing for NatalisChart: unlimited free birth charts, $4.99 One-Time Chart Pass (no subscription), or Natalis Pro ($9.99/mo or $79/yr).",
        heading: "Simple, Transparent Pricing",
        body_summary: "Start free forever with unlimited Swiss Ephemeris DE441 charts across all 6 engines, Tropical and Sidereal zodiacs, and 5 house systems. Unlock full AI Deep Dive readings and printable PDFs with a $4.99 One-Time Chart Pass (no subscription) or Natalis Pro ($9.99/mo or $79/yr).",
        faqs: &[
            (
                "Can I get a full printable PDF report without a subscription?",
                "Yes. The $4.99 One-Time Chart Pass gives you 3 full Deep Dive AI readings and 25 grounded Q&A credits that never expire, plus crisp printable PDF reports with zero recurring billing.",
            ),
            (
                "Are Sidereal charts and Whole Sign houses locked behind Pro?",
                "No. Tropical and Sidereal (Lahiri) zodiacs, all 5 house systems, and all 6 chart engines are completely free for every visitor.",
            ),
            (
                "Is NatalisChart automated software?",
                "Yes. NatalisChart is 100% automated digital software for educational, self-reflection, and entertainment purposes — no live human readings.",
            ),
        ],
    },
    SeoRouteMeta {
        path: "/legal/terms",
        title: "Terms of Service — NatalisChart",
        description: "Terms of Service for NatalisChart (natalischart.com), an automated Swiss Ephemeris birth chart calculator and AI astrology platform.",
        heading: "Terms of Service",
        body_summary: "Review the Terms of Service governing accounts, digital subscriptions, acceptable use, and automated software services on NatalisChart (natalischart.com).",
        faqs: &[],
    },
    SeoRouteMeta {
        path: "/legal/privacy",
        title: "Privacy Policy — NatalisChart",
        description: "Privacy Policy for NatalisChart (natalischart.com): guest charts stay in your browser, zero ad pixels, and full account deletion anytime.",
        heading: "Privacy Policy",
        body_summary: "NatalisChart keeps guest charts locally in your browser (IndexedDB), uses zero advertising pixels or cross-site tracking cookies, and allows signed-in accounts to permanently delete their Cloud Vault anytime.",
        faqs: &[],
    },
    SeoRouteMeta {
        path: "/legal/refunds",
        title: "Refund & Cancellation Policy — NatalisChart",
        description: "Refund and subscription cancellation policy for NatalisChart Pro and One-Time Chart Pass digital purchases.",
        heading: "Refund & Cancellation Policy",
        body_summary: "Cancel Natalis Pro anytime directly from the billing portal. Contact natalis.support@gmail.com for billing questions or refund requests on digital purchases.",
        faqs: &[],
    },
    SeoRouteMeta {
        path: "/legal/disclaimer",
        title: "Astrology & AI Disclaimer — NatalisChart",
        description: "Important educational, self-reflection, and entertainment disclaimer for NatalisChart automated astrology calculations and AI interpretations.",
        heading: "Astrology & AI Disclaimer",
        body_summary: "NatalisChart is 100% automated digital software provided strictly for educational, self-reflection, and entertainment purposes — not medical, legal, psychological, or financial advice.",
        faqs: &[],
    },
];

fn html_escape(input: &str) -> String {
    let mut out = String::with_capacity(input.len());
    for ch in input.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn build_faq_json_ld(faqs: &[(&str, &str)]) -> String {
    if faqs.is_empty() {
        return String::new();
    }
    let items: Vec<serde_json::Value> = faqs
        .iter()
        .map(|(q, a)| {
            serde_json::json!({
                "@type": "Question",
                "name": q,
                "acceptedAnswer": {
                    "@type": "Answer",
                    "text": a
                }
            })
        })
        .collect();
    let payload = serde_json::json!({
        "@context": "https://schema.org",
        "@type": "FAQPage",
        "mainEntity": items
    });
    let json = serde_json::to_string(&payload).unwrap_or_default();
    if json.is_empty() {
        return String::new();
    }
    // Prevent accidental premature script closing tag.
    let safe_json = json.replace("</", "<\\/");
    format!("\n    <script type=\"application/ld+json\">{safe_json}</script>")
}

fn build_head_block(meta: &SeoRouteMeta) -> String {
    let canonical = format!("{SITE_ORIGIN}{}", meta.path);
    let title = html_escape(meta.title);
    let desc = html_escape(meta.description);
    let canonical_esc = html_escape(&canonical);
    let og_img = html_escape(OG_IMAGE_URL);
    let faq_ld = build_faq_json_ld(meta.faqs);

    format!(
        "{HEAD_START}\n    \
<link rel=\"canonical\" href=\"{canonical_esc}\" />\n    \
<meta name=\"description\" content=\"{desc}\" />\n    \
<meta property=\"og:site_name\" content=\"NatalisChart\" />\n    \
<meta property=\"og:url\" content=\"{canonical_esc}\" />\n    \
<meta property=\"og:title\" content=\"{title}\" />\n    \
<meta property=\"og:description\" content=\"{desc}\" />\n    \
<meta property=\"og:type\" content=\"website\" />\n    \
<meta property=\"og:image\" content=\"{og_img}\" />\n    \
<meta property=\"og:image:width\" content=\"1200\" />\n    \
<meta property=\"og:image:height\" content=\"630\" />\n    \
<meta property=\"og:image:alt\" content=\"{title}\" />\n    \
<meta name=\"twitter:card\" content=\"summary_large_image\" />\n    \
<meta name=\"twitter:title\" content=\"{title}\" />\n    \
<meta name=\"twitter:description\" content=\"{desc}\" />\n    \
<meta name=\"twitter:image\" content=\"{og_img}\" />\n    \
<title>{title}</title>{faq_ld}\n    \
{HEAD_END}"
    )
}

fn build_noscript_block(meta: &SeoRouteMeta) -> String {
    let heading = html_escape(meta.heading);
    let summary = html_escape(meta.body_summary);
    let mut faq_html = String::new();
    if !meta.faqs.is_empty() {
        faq_html.push_str("\n        <section><h2>Frequently Asked Questions</h2>");
        for (q, a) in meta.faqs {
            faq_html.push_str(&format!(
                "<h3>{}</h3><p>{}</p>",
                html_escape(q),
                html_escape(a)
            ));
        }
        faq_html.push_str("</section>");
    }

    format!(
        "{NOSCRIPT_START}\n    \
<noscript>\n      \
<main>\n        \
<h1>{heading}</h1>\n        \
<p>{summary}</p>{faq_html}\n        \
<nav aria-label=\"NatalisChart Pages\">\n          \
<ul>\n            \
<li><a href=\"/\">NatalisChart Home</a></li>\n            \
<li><a href=\"/free-birth-chart\">Free Birth Chart Calculator</a></li>\n            \
<li><a href=\"/synastry-calculator\">Synastry Compatibility Calculator</a></li>\n            \
<li><a href=\"/sidereal-chart\">Sidereal (Lahiri) Birth Chart</a></li>\n            \
<li><a href=\"/solar-return-calculator\">Solar Return Calculator</a></li>\n            \
<li><a href=\"/rising-sign-calculator\">Rising Sign (Ascendant) Calculator</a></li>\n            \
<li><a href=\"/moon-sign-calculator\">Moon Sign Calculator</a></li>\n            \
<li><a href=\"/big-three-calculator\">Big Three (Sun, Moon &amp; Rising) Calculator</a></li>\n            \
<li><a href=\"/pricing\">Pricing</a></li>\n            \
<li><a href=\"/legal/terms\">Terms of Service</a></li>\n            \
<li><a href=\"/legal/privacy\">Privacy Policy</a></li>\n            \
<li><a href=\"/legal/refunds\">Refund Policy</a></li>\n            \
<li><a href=\"/legal/disclaimer\">Astrology &amp; AI Disclaimer</a></li>\n          \
</ul>\n        \
</nav>\n      \
</main>\n    \
</noscript>\n    \
{NOSCRIPT_END}"
    )
}

fn replace_marker_block(
    html: &str,
    start_marker: &str,
    end_marker: &str,
    replacement: &str,
) -> String {
    let Some(start) = html.find(start_marker) else {
        return html.to_string();
    };
    let Some(rel_end) = html[start..].find(end_marker) else {
        return html.to_string();
    };
    let end = start + rel_end + end_marker.len();
    let mut out = String::with_capacity(html.len() + replacement.len());
    out.push_str(&html[..start]);
    out.push_str(replacement);
    out.push_str(&html[end..]);
    out
}

/// Inject route-specific SEO head metadata, FAQPage JSON-LD, and `<noscript>` content
/// into the compiled `index.html` template.
pub fn render_seo_html(template: &str, meta: &SeoRouteMeta) -> String {
    let with_head = replace_marker_block(template, HEAD_START, HEAD_END, &build_head_block(meta));
    replace_marker_block(
        &with_head,
        NOSCRIPT_START,
        NOSCRIPT_END,
        &build_noscript_block(meta),
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    const SAMPLE_TEMPLATE: &str = "<!doctype html><html><head>\
<!-- SEO_HEAD_START --><title>Default</title><!-- SEO_HEAD_END -->\
</head><body><div id=\"root\"></div>\
<!-- SEO_NOSCRIPT_START --><noscript>Default</noscript><!-- SEO_NOSCRIPT_END -->\
</body></html>";

    #[test]
    fn renders_unique_seo_meta_and_valid_faq_json_ld_for_all_routes() {
        let mut seen_titles = HashSet::new();
        for meta in SEO_ROUTE_METAS {
            assert!(
                seen_titles.insert(meta.title),
                "duplicate title for {}",
                meta.path
            );
            let rendered = render_seo_html(SAMPLE_TEMPLATE, meta);
            let expected_canonical = format!("href=\"{SITE_ORIGIN}{}\"", meta.path);
            assert!(rendered.contains(&expected_canonical));
            assert!(rendered.contains(OG_IMAGE_URL));
            assert!(rendered.contains("summary_large_image"));
            assert!(rendered.contains(&format!("<h1>{}</h1>", html_escape(meta.heading))));
            if !meta.faqs.is_empty() {
                let marker = "<script type=\"application/ld+json\">";
                let start = rendered.find(marker).map(|i| i + marker.len());
                assert!(start.is_some(), "missing FAQ JSON-LD for {}", meta.path);
                if let Some(s) = start {
                    let end = rendered[s..].find("</script>").map(|e| s + e);
                    assert!(end.is_some());
                    if let Some(e) = end {
                        let parsed: Result<serde_json::Value, _> =
                            serde_json::from_str(&rendered[s..e]);
                        assert!(parsed.is_ok(), "invalid JSON-LD for {}", meta.path);
                    }
                }
            }
        }
        assert_eq!(SEO_ROUTE_METAS.len(), 12);
    }

    #[test]
    fn escapes_html_attributes_and_preserves_template_without_markers() {
        let meta = SeoRouteMeta {
            path: "/test",
            title: "A \"B\" <C> & 'D'",
            description: "Desc <script>",
            heading: "Heading & More",
            body_summary: "Body <p>",
            faqs: &[],
        };
        let rendered = render_seo_html(SAMPLE_TEMPLATE, &meta);
        assert!(rendered.contains("A &quot;B&quot; &lt;C&gt; &amp; &#39;D&#39;"));
        assert!(rendered.contains("Desc &lt;script&gt;"));
        assert!(rendered.contains("<h1>Heading &amp; More</h1>"));
        assert!(!rendered.contains("Desc <script>"));

        let plain = "<html><head><title>Plain</title></head></html>";
        assert_eq!(render_seo_html(plain, &meta), plain);
    }
}
