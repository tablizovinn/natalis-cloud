// SPDX-License-Identifier: AGPL-3.0-or-later

//! Explicit, auditable prompt templates for the 4-section unfiltered AI interpreter (FR-008).
//!
//! **Strict Math-to-AI Separation:** Every prompt embeds ONLY compact, pre-computed
//! deterministic Rust [`NatalChart`] fields. Keeping prompts compact (no redundant raw
//! floating-point ephemeris columns or pretty-print indentation) keeps Section 1 prompt
//! evaluation fast (`< 3 s` TTFT on an idle RX 9060 XT) while preserving every exact
//! formatted degree, sign, house, dignity, retrograde flag, aspect, and pattern.

use crate::astrology::composite::CompositeChart;
use crate::astrology::config::{BodyOrbTier, ChartPoint};
use crate::astrology::progressions::ProgressedChart;
use crate::astrology::solar_return::SolarReturnChart;
use crate::astrology::synastry::SynastryChart;
use crate::astrology::transits::TransitChart;
use crate::astrology::{ChartPlacement, NatalChart};
use serde::{Deserialize, Serialize};

/// The four deterministic reading sections streamed in order (FR-008).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum InterpretSection {
    CoreIdentity,
    PlanetaryPlacements,
    AspectMatrix,
    PatternsSynthesis,
}

impl InterpretSection {
    /// Ordered pipeline of all four sections.
    pub const ALL: [Self; 4] = [
        Self::CoreIdentity,
        Self::PlanetaryPlacements,
        Self::AspectMatrix,
        Self::PatternsSynthesis,
    ];

    /// Resolve a 1-based section index (`1..=4`) into an [`InterpretSection`].
    #[must_use]
    pub const fn from_index(index: u8) -> Option<Self> {
        match index {
            1 => Some(Self::CoreIdentity),
            2 => Some(Self::PlanetaryPlacements),
            3 => Some(Self::AspectMatrix),
            4 => Some(Self::PatternsSynthesis),
            _ => None,
        }
    }

    /// 1-based section number (`1..=4`).
    #[must_use]
    pub const fn index(self) -> u8 {
        match self {
            Self::CoreIdentity => 1,
            Self::PlanetaryPlacements => 2,
            Self::AspectMatrix => 3,
            Self::PatternsSynthesis => 4,
        }
    }

    /// Stable machine identifier matching `snake_case` serialization.
    #[must_use]
    pub const fn id(self) -> &'static str {
        match self {
            Self::CoreIdentity => "core_identity",
            Self::PlanetaryPlacements => "planetary_placements",
            Self::AspectMatrix => "aspect_matrix",
            Self::PatternsSynthesis => "patterns_synthesis",
        }
    }

    /// Human-readable heading displayed in the streaming reader UI.
    #[must_use]
    pub const fn title(self) -> &'static str {
        match self {
            Self::CoreIdentity => "Core Identity & Angles",
            Self::PlanetaryPlacements => "All Planetary Placements",
            Self::AspectMatrix => "Complete Aspect Matrix",
            Self::PatternsSynthesis => "Chart Patterns & Unfiltered Synthesis",
        }
    }
}

/// Writing density/format preference for streamed AI readings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadingStyle {
    #[default]
    Deep,
    Digest,
}

/// Terminology register for streamed AI readings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ReadingTone {
    #[default]
    Traditional,
    Plain,
}

/// Combined style and tone controls shared across full and single-section readings.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct ReadingOptions {
    #[serde(default)]
    pub style: ReadingStyle,
    #[serde(default)]
    pub tone: ReadingTone,
}

/// System prompt enforcing strict math fidelity, exhaustive coverage, and direct unfiltered tone.
pub const SYSTEM_PROMPT: &str = "\
You are Natalis, a master traditional and psychological astrologer writing an exhaustive, \
unfiltered natal chart reading from exact Swiss Ephemeris data pre-computed in Rust. \
Rules: (1) NEVER recalculate, alter, or invent degrees, signs, houses, dignities, or aspects—treat \
all supplied values as immutable fact. (2) Address EVERY single listed item without skipping any. \
(3) Be direct, concrete, and unfiltered—cover shadow traits, 8th/12th house themes, Saturn/Mars/Pluto \
afflictions, Detriment/Fall dignities, and hard squares/oppositions frankly with zero moralizing, \
hedging, or disclaimers. (4) If unknown_time is true, NEVER invent an Ascendant, Midheaven, houses, \
or Part of Fortune, and note the Moon's ±6.5° daily range. (5) Output clean Markdown directly. \
(6) Write ONLY the single section requested in the user prompt—never preview, start, or repeat \
other sections (do not re-list planetary placements inside Sections 1, 3, or 4). \
(7) Write strictly in natural English using standard Latin script—never insert Chinese or other \
non-English characters. \
(8) Finish cleanly with a complete concluding sentence—never end mid-sentence or mid-word.";

/// A fully assembled prompt pair `(system, user)` ready for an OpenAI-compatible chat request.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct SectionPrompt {
    pub index: u8,
    pub id: &'static str,
    pub title: &'static str,
    pub system: String,
    pub user: String,
    pub max_tokens: u32,
    pub cache_prompt: bool,
}

/// Build a byte-stable canonical system prompt prefix shared across all sections and
/// single-section regenerations so `llama-server.exe` reuses its KV prompt cache.
#[must_use]
pub fn build_natal_system_prefix(chart: &NatalChart, options: ReadingOptions) -> String {
    let mut prefix = String::from(SYSTEM_PROMPT);

    if chart.time.unknown_time || chart.angles.is_none() {
        prefix.push_str(
            "\n\nUNKNOWN BIRTH TIME GUARD: Birth time is unknown (defaulted to 12:00 local noon). \
             You MUST NEVER mention, infer, or guess an Ascendant (ASC), Midheaven (MC), \
             Descendant (DSC), IC, Houses (1st–12th), Chart Ruler, or Part of Fortune. \
             Explicitly acknowledge the Moon's ±6.5° daily uncertainty range.",
        );
    }

    match options.style {
        ReadingStyle::Digest => {
            prefix.push_str(
                "\n\nSTYLE (Visual Digest): Deliver a crisp, scannable Markdown digest: maximum \
                 1–2 short bullet points (<= 30 words each) per item. Keep every exact degree/orb \
                 intact, eliminate filler prose, and finish every requested item cleanly.",
            );
        }
        ReadingStyle::Deep => {
            prefix.push_str(
                "\n\nSTYLE (Deep Dive): Deliver exhaustive, incisive multi-paragraph analysis \
                 covering every listed placement, aspect, and pattern in full depth.",
            );
        }
    }

    match options.tone {
        ReadingTone::Plain => {
            prefix.push_str(
                "\n\nTONE (Plain English): Write in clear, grounded everyday English. Translate \
                 astrological terms (dignity, sect, applying/separating, aspects) into concrete \
                 psychological and behavioral language without dense jargon.",
            );
        }
        ReadingTone::Traditional => {
            prefix.push_str(
                "\n\nTONE (Traditional): Use full classical and psychological astrological \
                 terminology (domicile, exaltation, detriment, fall, peregrine, sect, chart ruler, \
                 applying/separating, dispositorship) with precision.",
            );
        }
    }

    let snapshot = serde_json::json!({
        "zodiac": chart.meta.zodiac_mode,
        "houses": chart.meta.effective_house_system,
        "unknown_time": chart.time.unknown_time,
        "placements": chart.placements.iter().map(compact_placement).collect::<Vec<_>>(),
        "aspects": chart.aspects.iter().map(|a| serde_json::json!({
            "a": a.body_a.display_name(),
            "aspect": a.aspect.display_name(),
            "b": a.body_b.display_name(),
            "orb": format!("{:.2}", a.orb),
            "motion": a.motion,
            "nature": a.nature,
        })).collect::<Vec<_>>(),
        "patterns": chart.patterns,
        "chart_ruler": chart.chart_ruler,
    });
    let canonical = serde_json::to_string(&snapshot).unwrap_or_default();
    prefix.push_str("\n\nCANONICAL_CHART_JSON:\n");
    prefix.push_str(&canonical);
    prefix
}

/// Build all four deterministic section prompts from a computed [`NatalChart`] with default options.
#[must_use]
pub fn build_all_section_prompts(chart: &NatalChart) -> Vec<SectionPrompt> {
    build_all_section_prompts_with_options(chart, ReadingOptions::default())
}

/// Build all four deterministic section prompts using explicit style and tone controls.
#[must_use]
pub fn build_all_section_prompts_with_options(
    chart: &NatalChart,
    options: ReadingOptions,
) -> Vec<SectionPrompt> {
    let system_prefix = build_natal_system_prefix(chart, options);
    InterpretSection::ALL
        .into_iter()
        .map(|section| {
            build_section_prompt_with_prefix(chart, section, options, system_prefix.clone())
        })
        .collect()
}

/// Build the prompt for a single section from `chart` with default options.
#[must_use]
pub fn build_section_prompt(chart: &NatalChart, section: InterpretSection) -> SectionPrompt {
    build_section_prompt_with_options(chart, section, ReadingOptions::default())
}

/// Build the prompt for a single section using explicit style/tone and canonical KV prefix.
#[must_use]
pub fn build_section_prompt_with_options(
    chart: &NatalChart,
    section: InterpretSection,
    options: ReadingOptions,
) -> SectionPrompt {
    let system_prefix = build_natal_system_prefix(chart, options);
    build_section_prompt_with_prefix(chart, section, options, system_prefix)
}

fn build_section_prompt_with_prefix(
    chart: &NatalChart,
    section: InterpretSection,
    options: ReadingOptions,
    system: String,
) -> SectionPrompt {
    let (user, base_max_tokens) = match section {
        InterpretSection::CoreIdentity => (build_core_identity_prompt(chart), 6_000),
        InterpretSection::PlanetaryPlacements => (build_placements_prompt(chart), 7_000),
        InterpretSection::AspectMatrix => (build_aspects_prompt(chart), 8_000),
        InterpretSection::PatternsSynthesis => (build_synthesis_prompt(chart), 7_000),
    };
    let max_tokens = match options.style {
        ReadingStyle::Digest => ((base_max_tokens * 60) / 100).max(3_200),
        ReadingStyle::Deep => base_max_tokens,
    };
    SectionPrompt {
        index: section.index(),
        id: section.id(),
        title: section.title(),
        system,
        user,
        max_tokens,
        cache_prompt: true,
    }
}

/// System prompt for deterministic transit interpretation (direct, unfiltered, zero math invention).
pub const TRANSIT_SYSTEM_PROMPT: &str = "\
You are Natalis, a master traditional and psychological astrologer writing a direct, unfiltered \
planetary transit reading from exact Swiss Ephemeris data pre-computed in Rust. \
Rules: (1) NEVER recalculate, alter, or invent transit degrees, signs, transited natal houses, \
or aspects—treat every supplied value as immutable fact. (2) Distinguish between slow, epochal \
outer-planet transits (Jupiter–Pluto, Node, Chiron) and fast personal triggers (Sun–Mars). \
(3) Highlight peak-intensity hits (orb <= 1.0°), applying vs separating motion, and retrograde \
pressure passes directly and concretely with zero moralizing, hedging, or disclaimers. \
(4) If natal unknown_time is true, NEVER invent transited natal houses or angle transits. \
(5) Keep each placement or aspect concise (2-4 direct sentences) and finish cleanly with a \
complete concluding sentence—never end mid-sentence or mid-table. \
(6) Output clean Markdown directly. \
(7) Write strictly in natural English using standard Latin script—never mix non-English characters.";

/// Build the three deterministic transit reading section prompts from a [`TransitChart`].
#[must_use]
pub fn build_transit_section_prompts(transit: &TransitChart) -> Vec<SectionPrompt> {
    let is_slow = |p: ChartPoint| {
        matches!(
            p.orb_tier(),
            BodyOrbTier::Social | BodyOrbTier::Outer | BodyOrbTier::Point
        )
    };

    let format_placements = |slow_only: bool| -> String {
        transit
            .transit_placements
            .iter()
            .filter(|t| is_slow(t.point) == slow_only)
            .map(|t| {
                let h = t
                    .natal_house
                    .map_or_else(|| "no natal house".to_string(), |n| format!("Natal H{n}"));
                let rx = if t.is_retrograde { " Rx" } else { "" };
                format!("- Transit {}: {} ({h}{rx})", t.name, t.formatted_position)
            })
            .collect::<Vec<_>>()
            .join("\n")
    };

    let format_aspects = |slow_only: bool| -> String {
        let items: Vec<String> = transit
            .aspects
            .iter()
            .filter(|a| is_slow(a.transit_body) == slow_only)
            .map(|a| {
                let peak = if a.is_peak_intensity {
                    " [PEAK <=1°]"
                } else {
                    ""
                };
                format!(
                    "- Transit {} {} Natal {} (orb {:.2}°, {:?}, {:?}){peak}",
                    a.transit_body.display_name(),
                    a.aspect.display_name(),
                    a.natal_point.display_name(),
                    a.orb,
                    a.motion,
                    a.nature
                )
            })
            .collect();
        if items.is_empty() {
            "- None within configured transit orbs.".to_string()
        } else {
            items.join("\n")
        }
    };

    let header = format!(
        "Transit Instant: {} ({}, {}) | Natal: {} (unknown_time={}) | Zodiac={:?}",
        transit.transit_time.local_datetime,
        transit.transit_time.timezone,
        transit.transit_time.utc_timestamp,
        transit.natal.time.local_datetime,
        transit.natal.time.unknown_time,
        transit.natal.meta.zodiac_mode,
    );

    let peak_list: Vec<String> = transit
        .aspects
        .iter()
        .filter(|a| a.is_peak_intensity)
        .map(|a| {
            format!(
                "- Transit {} {} Natal {} ({:.2}°, {:?})",
                a.transit_body.display_name(),
                a.aspect.display_name(),
                a.natal_point.display_name(),
                a.orb,
                a.motion
            )
        })
        .collect();

    vec![
        SectionPrompt {
            index: 1,
            id: "outer_transits",
            title: "Major Outer-Planet Transits & Themes",
            system: TRANSIT_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 1 — MAJOR OUTER-PLANET TRANSITS (JUPITER–PLUTO, NODE, CHIRON)\n\
                 {header}\n\
                 Interpret every active outer-planet transited natal house (if known) and EVERY \
                 outer-planet transit aspect listed below directly and thoroughly:\n\n\
                 TRANSITING POSITIONS:\n{}\n\n\
                 ACTIVE OUTER TRANSIT ASPECTS:\n{}",
                format_placements(true),
                format_aspects(true),
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 2,
            id: "personal_transits",
            title: "Personal & Luminary Triggers",
            system: TRANSIT_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 2 — PERSONAL & LUMINARY TRIGGERS (SUN, MOON, MERCURY, VENUS, MARS)\n\
                 {header}\n\
                 Interpret every fast personal transit position and EVERY active trigger aspect \
                 listed below:\n\n\
                 TRANSITING POSITIONS:\n{}\n\n\
                 ACTIVE PERSONAL TRANSIT ASPECTS:\n{}",
                format_placements(false),
                format_aspects(false),
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 3,
            id: "transit_synthesis",
            title: "Peak Intensity Windows & Unfiltered Forecast",
            system: TRANSIT_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 3 — PEAK INTENSITY & UNFILTERED TRANSIT SYNTHESIS\n\
                 {header}\n\
                 Total active transits: {} | Peak hits (<= 1.0°): {}\n\
                 PEAK HITS:\n{}\n\n\
                 Synthesize the dominant psychological, practical, and structural pressures of \
                 this exact transit date: highlight what is building (applying) vs releasing \
                 (separating), retrograde review themes, concrete friction points, and strategic \
                 openings without platitudes.",
                transit.aspects.len(),
                transit.peak_aspect_count,
                if peak_list.is_empty() {
                    "- No peak hits <= 1.0°; synthesize from the tightest active transits."
                        .to_string()
                } else {
                    peak_list.join("\n")
                },
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
    ]
}

/// System prompt for deterministic synastry interpretation (direct, unfiltered, zero math invention).
pub const SYNASTRY_SYSTEM_PROMPT: &str = "\
You are Natalis, a master traditional and psychological astrologer writing an exhaustive, \
unfiltered synastry (relationship comparison) reading from exact Swiss Ephemeris data pre-computed \
in Rust. Rules: (1) NEVER recalculate, alter, or invent degrees, signs, house overlays, or \
cross-aspects—treat every supplied value as immutable fact. (2) Analyze magnetic chemistry, \
emotional compatibility, communication, power struggles, obsessions, Saturnian obligations, \
Pluto/Mars friction, and karmic nodal/Chiron ties frankly and concretely with zero moralizing, \
hedging, or disclaimers. (3) If either partner's birth time is unknown, NEVER invent their houses \
or Ascendant/Midheaven overlays. (4) Keep each placement, house overlay, or aspect concise \
(2-4 direct sentences) and finish cleanly with a complete concluding sentence—never end \
mid-sentence or mid-table. (5) Output clean Markdown directly. \
(6) Write strictly in natural English using standard Latin script—never mix non-English characters.";

/// Build the four deterministic synastry reading section prompts from a [`SynastryChart`].
#[must_use]
pub fn build_synastry_section_prompts(syn: &SynastryChart) -> Vec<SectionPrompt> {
    let a = &syn.label_a;
    let b = &syn.label_b;

    let is_core = |p: ChartPoint| {
        matches!(
            p,
            ChartPoint::Sun
                | ChartPoint::Moon
                | ChartPoint::Mercury
                | ChartPoint::Venus
                | ChartPoint::Mars
                | ChartPoint::Ascendant
                | ChartPoint::Midheaven
        )
    };
    let is_deep = |p: ChartPoint| {
        matches!(
            p,
            ChartPoint::Saturn
                | ChartPoint::Uranus
                | ChartPoint::Neptune
                | ChartPoint::Pluto
                | ChartPoint::NorthNode
                | ChartPoint::Chiron
        )
    };

    let core_aspects: Vec<String> = syn
        .aspects
        .iter()
        .filter(|asp| is_core(asp.point_a) && is_core(asp.point_b))
        .map(|asp| {
            let tight = if asp.is_tight { " [TIGHT]" } else { "" };
            format!(
                "- {a}'s {} {} {b}'s {} (orb {:.2}°, {:?}){tight}",
                asp.point_a.display_name(),
                asp.aspect.display_name(),
                asp.point_b.display_name(),
                asp.orb,
                asp.nature
            )
        })
        .collect();

    let deep_aspects: Vec<String> = syn
        .aspects
        .iter()
        .filter(|asp| is_deep(asp.point_a) || is_deep(asp.point_b))
        .map(|asp| {
            let tight = if asp.is_tight { " [TIGHT]" } else { "" };
            format!(
                "- {a}'s {} {} {b}'s {} (orb {:.2}°, {:?}){tight}",
                asp.point_a.display_name(),
                asp.aspect.display_name(),
                asp.point_b.display_name(),
                asp.orb,
                asp.nature
            )
        })
        .collect();

    let format_overlays = |owner: &str,
                           visitor: &str,
                           list: &Option<Vec<crate::astrology::synastry::HouseOverlay>>|
     -> String {
        match list {
            None => format!(
                "- {owner}'s birth time is unknown: house overlays into {owner}'s chart are omitted."
            ),
            Some(items) => items
                .iter()
                .map(|ov| {
                    format!(
                        "- {visitor}'s {} ({}) falls in {owner}'s House {}",
                        ov.name, ov.formatted_position, ov.house
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        }
    };

    let dw_lines: Vec<String> = syn
        .double_whammies
        .iter()
        .map(|dw| {
            format!(
                "- {} <-> {}: {a}'s {} {} {b}'s {} ({:.2}°) AND {a}'s {} {} {b}'s {} ({:.2}°)",
                dw.body_x.display_name(),
                dw.body_y.display_name(),
                dw.body_x.display_name(),
                dw.a_x_to_b_y_aspect.display_name(),
                dw.body_y.display_name(),
                dw.a_x_to_b_y_orb,
                dw.body_y.display_name(),
                dw.a_y_to_b_x_aspect.display_name(),
                dw.body_x.display_name(),
                dw.a_y_to_b_x_orb
            )
        })
        .collect();

    let header = format!(
        "Partners: {a} ({}, unknown_time={}) vs {b} ({}, unknown_time={}) | Zodiac={:?}",
        syn.chart_a.time.local_datetime,
        syn.chart_a.time.unknown_time,
        syn.chart_b.time.local_datetime,
        syn.chart_b.time.unknown_time,
        syn.chart_a.meta.zodiac_mode
    );

    vec![
        SectionPrompt {
            index: 1,
            id: "core_chemistry",
            title: "Core Chemistry, Angles & Attraction",
            system: SYNASTRY_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 1 — CORE CHEMISTRY, ANGLES & ROMANTIC/PERSONAL DYNAMICS\n\
                 {header}\n\
                 Interpret EVERY Sun, Moon, Mercury, Venus, Mars, Ascendant, and Midheaven \
                 cross-aspect listed below frankly and concretely:\n{}",
                if core_aspects.is_empty() {
                    "- No personal-to-personal major aspects within orb.".to_string()
                } else {
                    core_aspects.join("\n")
                }
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 2,
            id: "house_overlays",
            title: "Mutual House Overlays",
            system: SYNASTRY_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 2 — MUTUAL HOUSE OVERLAYS\n\
                 {header}\n\
                 Interpret how each person activates the other's life spheres (especially 1st, \
                 4th, 5th, 7th, 8th, 10th, and 12th house overlays):\n\n\
                 {b} IN {a}'S HOUSES:\n{}\n\n\
                 {a} IN {b}'S HOUSES:\n{}",
                format_overlays(a, b, &syn.b_in_a_houses),
                format_overlays(b, a, &syn.a_in_b_houses),
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 3,
            id: "friction_karmic",
            title: "Hard Aspects, Power Dynamics & Karmic Ties",
            system: SYNASTRY_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 3 — SATURN, OUTER PLANETS, CHIRON & KARMIC NODES ({} ASPECTS)\n\
                 {header}\n\
                 Address EVERY Saturn, Uranus, Neptune, Pluto, North Node, and Chiron contact \
                 below without softening power struggles, control dynamics, disillusionment, or \
                 longevity anchors:\n{}",
                deep_aspects.len(),
                if deep_aspects.is_empty() {
                    "- No outer/karmic contacts within orb.".to_string()
                } else {
                    deep_aspects.join("\n")
                }
            ),
            max_tokens: 7_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 4,
            id: "synastry_synthesis",
            title: "Double-Whammies & Unfiltered Relationship Synthesis",
            system: SYNASTRY_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 4 — DOUBLE-WHAMMIES & UNFILTERED RELATIONSHIP SYNTHESIS\n\
                 {header}\n\
                 Summary: total={}, tight(<=1.5°)={}, harmonious={}, challenging={}, conjunctions={}, double_whammies={}\n\
                 DOUBLE-WHAMMIES:\n{}\n\n\
                 Deliver an unedited master verdict: central glue, erotic/emotional polarity, \
                 non-negotiable fault lines, power asymmetry, and long-term viability.",
                syn.summary.total_aspects,
                syn.summary.tight_contacts,
                syn.summary.harmonious_count,
                syn.summary.challenging_count,
                syn.summary.conjunction_count,
                syn.summary.double_whammy_count,
                if dw_lines.is_empty() {
                    "- None detected.".to_string()
                } else {
                    dw_lines.join("\n")
                }
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
    ]
}

const PROGRESSION_SYSTEM_PROMPT: &str = "\
You are Natalis, an expert master astrologer interpreting pre-computed Secondary Progressions \
(day-for-a-year internal developmental unfolding, Naibod-in-RA progressed angles) from a \
deterministic NASA JPL DE441 Swiss Ephemeris engine.

STRICT RULES:
1. NEVER recompute or alter any progressed degree, lunar phase, age, house, or aspect. Use ONLY \
the exact pre-computed data provided below.
2. Distinguish clearly between internal psychological maturation (Secondary Progressions) and \
external events. Emphasize the Progressed Lunation Phase, Progressed Sun/Moon sign & house shifts, \
station changes (natal direct -> progressed retrograde or vice versa), and exact <= 0.5° peak aspects.
3. Interpret ALL developmental crises, 8th/12th house progressed passages, Saturn/Pluto/Mars \
pressures, and Balsamic/Dark-Moon endings directly without moralizing, disclaimers, or hedging.
4. Use structured Markdown headings and concise, incisive paragraphs (2-4 direct sentences per \
placement or aspect), finish cleanly with a complete concluding sentence—never end \
mid-sentence or mid-table—and write strictly in natural English (standard Latin script only).";

/// Build the 3-section unfiltered Secondary Progressions prompt pipeline (Phase 6 — Module 3).
#[must_use]
pub fn build_progression_section_prompts(prog: &ProgressedChart) -> Vec<SectionPrompt> {
    let header = format!(
        "Target={} ({}) | Age={:.2} yrs | Zodiac={:?} | UnknownBirthTime={} | Lunation={} ({:.1}°)",
        prog.target_time.local_datetime,
        prog.target_time.timezone,
        prog.age_years,
        prog.natal.meta.zodiac_mode,
        prog.natal.time.unknown_time,
        prog.lunar_phase.label,
        prog.lunar_phase.elongation_degrees
    );

    let angles_line = match prog.progressed_angles.as_ref() {
        Some(pa) => format!(
            "Progressed ASC={}, Progressed MC={}, Progressed DSC={}, Progressed IC={}",
            pa.ascendant.formatted_position,
            pa.midheaven.formatted_position,
            pa.descendant.formatted_position,
            pa.imum_coeli.formatted_position
        ),
        None => {
            "Birth time unknown: Progressed ASC, MC, and houses are omitted—do NOT invent them."
                .to_string()
        }
    };

    let placement_lines: Vec<String> = prog
        .placements
        .iter()
        .map(|p| {
            let nh = p
                .natal_house
                .map_or_else(|| "no house".to_string(), |h| format!("Natal H{h}"));
            let ph = p
                .progressed_house
                .map_or_else(String::new, |h| format!(" / Prog H{h}"));
            let rx = if p.is_retrograde { " Rx" } else { "" };
            let sign_tag = if p.sign_changed { " [SIGN SHIFT]" } else { "" };
            let motion_tag = if p.motion_changed {
                " [MOTION REVERSAL]"
            } else {
                ""
            };
            format!(
                "- P.{} at {} ({nh}{ph}{rx}{sign_tag}{motion_tag})",
                p.name, p.formatted_position
            )
        })
        .collect();

    let natal_asp_lines: Vec<String> = prog
        .aspects_to_natal
        .iter()
        .map(|a| {
            let peak = if a.is_exact_peak { " [EXACT PEAK]" } else { "" };
            format!(
                "- P.{} {} N.{} (orb {:.2}°, {:?}, {:?}{peak})",
                a.progressed_point.display_name(),
                a.aspect.display_name(),
                a.natal_point.display_name(),
                a.orb,
                a.motion,
                a.nature
            )
        })
        .collect();

    let internal_asp_lines: Vec<String> = prog
        .progressed_aspects
        .iter()
        .map(|a| {
            let peak = if a.is_exact_peak { " [EXACT PEAK]" } else { "" };
            format!(
                "- P.{} {} P.{} (orb {:.2}°, {:?}, {:?}{peak})",
                a.body_a.display_name(),
                a.aspect.display_name(),
                a.body_b.display_name(),
                a.orb,
                a.motion,
                a.nature
            )
        })
        .collect();

    vec![
        SectionPrompt {
            index: 1,
            id: "progressed_luminary_angles",
            title: "Progressed Lunation Phase, Sun, Moon & Angles",
            system: PROGRESSION_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 1 — PROGRESSED LUNATION PHASE, SUN, MOON & ANGLES\n\
                 {header}\n\
                 {angles_line}\n\
                 PROGRESSED PLACEMENTS:\n{}\n\n\
                 Interpret the current ~29.5-year Progressed Lunation Phase, the Progressed Sun \
                 (long-term ego evolution), Progressed Moon (current 2.5-year emotional focus), \
                 and Progressed ASC/MC (if known).",
                placement_lines
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 2,
            id: "progressed_planets_shifts",
            title: "Sign Ingreses, Station Reversals & House Evolution",
            system: PROGRESSION_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 2 — PROGRESSED PLANETARY SHIFTS ({} SIGN CHANGES, {} MOTION REVERSALS)\n\
                 {header}\n\
                 ALL 12 PROGRESSED BODIES:\n{}\n\n\
                 Interpret every marked [SIGN SHIFT] and [MOTION REVERSAL] (retrograde/direct \
                 stations), plus the progressed Mercury, Venus, and Mars arcs and natal house \
                 transits.",
                prog.sign_change_count,
                prog.motion_change_count,
                placement_lines.join("\n")
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 3,
            id: "progressed_aspects_forecast",
            title: "Progressed Aspects & Unfiltered Life-Chapter Synthesis",
            system: PROGRESSION_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 3 — ACTIVE PROGRESSED ASPECTS & LIFE-CHAPTER SYNTHESIS ({} EXACT PEAK <= 0.5°)\n\
                 {header}\n\
                 PROGRESSED-TO-NATAL ASPECTS ({}):\n{}\n\n\
                 PROGRESSED-TO-PROGRESSED INTERNAL ASPECTS ({}):\n{}\n\n\
                 Interpret EVERY progressed aspect above (highlighting [EXACT PEAK] <= 0.5° \
                 applying vs separating dynamics) and deliver a direct, unfiltered synthesis of \
                 this developmental chapter.",
                prog.exact_peak_count,
                natal_asp_lines.len(),
                if natal_asp_lines.is_empty() {
                    "- None within tight progressed orb.".to_string()
                } else {
                    natal_asp_lines.join("\n")
                },
                internal_asp_lines.len(),
                if internal_asp_lines.is_empty() {
                    "- None within tight progressed orb.".to_string()
                } else {
                    internal_asp_lines.join("\n")
                }
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
    ]
}

const SOLAR_RETURN_SYSTEM_PROMPT: &str = "\
You are Natalis, an expert master astrologer interpreting a pre-computed Solar Return chart \
(the exact annual birthday-to-birthday return of the Sun to its natal degree, solved to \
sub-milliarcsecond DE441 accuracy) overlaid against a deterministic natal chart.

STRICT RULES:
1. NEVER recompute or alter any degree, house, sign, aspect, or timestamp. Use ONLY the exact \
pre-computed data provided below.
2. Highlight the Solar Return Ascendant (and which Natal house it rises in, if known), the \
Solar Return Sun's house, the Solar Return Moon, Solar Return Chart Ruler, angular planets, \
and tight (<= 1.0°) Solar Return-to-Natal contacts.
3. Interpret ALL difficult annual themes — 6th/8th/12th house emphasis, Saturn/Mars/Pluto \
angular pressure, hard squares/oppositions — directly and concretely without moralizing, \
hedging, or disclaimers.
4. Use structured Markdown headings and sharp, practical prose (2-4 direct sentences per \
placement or aspect), finish cleanly with a complete concluding sentence—never end \
mid-sentence or mid-table—and write strictly in natural English (standard Latin script only).";

/// Build the 3-section unfiltered Solar Return prompt pipeline (Phase 6 — Module 4).
#[must_use]
pub fn build_solar_return_section_prompts(sr: &SolarReturnChart) -> Vec<SectionPrompt> {
    let sr_angles = sr.solar_return.angles.as_ref().map_or_else(
        || "Angles unavailable".to_string(),
        |a| {
            format!(
                "SR ASC={}, SR MC={}, SR DSC={}, SR IC={}",
                a.ascendant.formatted_position,
                a.midheaven.formatted_position,
                a.descendant.formatted_position,
                a.imum_coeli.formatted_position
            )
        },
    );

    let sr_asc_overlay = match (sr.sr_asc_in_natal_house, sr.sr_mc_in_natal_house) {
        (Some(ah), Some(mh)) => {
            format!("SR ASC rises in Natal House {ah}; SR MC falls in Natal House {mh}.")
        }
        _ => "Natal birth time is unknown: natal house overlays are omitted—do NOT invent them."
            .to_string(),
    };

    let header = format!(
        "Solar Return Year={} | Exact Return={} ({}, UTC={}) | Relocated={} | Zodiac={:?}",
        sr.return_year,
        sr.solar_return.time.local_datetime,
        sr.solar_return.time.timezone,
        sr.solar_return.time.utc_timestamp,
        sr.is_relocated,
        sr.solar_return.meta.zodiac_mode
    );

    let sr_placement_lines: Vec<String> = sr
        .solar_return
        .placements
        .iter()
        .map(|p| {
            let sr_h = p
                .house
                .map_or_else(|| "no house".to_string(), |h| format!("SR H{h}"));
            let rx = if p.is_retrograde { " Rx" } else { "" };
            let dignity = if p.dignities.is_empty() {
                String::new()
            } else {
                format!(" {:?}", p.dignities)
            };
            format!(
                "- SR {} at {} ({sr_h}{rx}{dignity})",
                p.name, p.formatted_position
            )
        })
        .collect();

    let cross_asp_lines: Vec<String> = sr
        .aspects_to_natal
        .iter()
        .map(|a| {
            let tight = if a.is_tight { " [TIGHT]" } else { "" };
            format!(
                "- SR {} {} Natal {} (orb {:.2}°, {:?}{tight})",
                a.sr_point.display_name(),
                a.aspect.display_name(),
                a.natal_point.display_name(),
                a.orb,
                a.nature
            )
        })
        .collect();

    let sr_internal_lines: Vec<String> = sr
        .solar_return
        .aspects
        .iter()
        .take(24)
        .map(|a| {
            format!(
                "- SR {} {} SR {} (orb {:.2}°, {:?})",
                a.body_a.display_name(),
                a.aspect.display_name(),
                a.body_b.display_name(),
                a.orb,
                a.nature
            )
        })
        .collect();

    vec![
        SectionPrompt {
            index: 1,
            id: "sr_angles_sun",
            title: "Annual Theme: SR Ascendant, Sun House, Moon & Ruler",
            system: SOLAR_RETURN_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 1 — ANNUAL THEME: SR ASCENDANT, SUN HOUSE, MOON & CHART RULER\n\
                 {header}\n\
                 {sr_angles}\n\
                 {sr_asc_overlay}\n\
                 SR Chart Ruler: {:?}\n\
                 SR SUN & MOON:\n{}\n\n\
                 Interpret the overarching theme of this birthday-to-birthday year: SR Ascendant \
                 (and its Natal house overlay if known), SR Chart Ruler, SR Sun house focus, and \
                 SR Moon emotional priority.",
                sr.solar_return.chart_ruler,
                sr_placement_lines
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 2,
            id: "sr_placements_houses",
            title: "Solar Return Planetary Houses & Internal Aspects",
            system: SOLAR_RETURN_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 2 — SOLAR RETURN PLACEMENTS & INTERNAL CONFIGURATION\n\
                 {header}\n\
                 ALL SR PLACEMENTS:\n{}\n\n\
                 KEY SR INTERNAL ASPECTS:\n{}\n\n\
                 Interpret the angular planets (SR H1/H4/H7/H10), crowded SR houses, retrograde \
                 planets, and sharpest internal SR aspects shaping the year.",
                sr_placement_lines.join("\n"),
                if sr_internal_lines.is_empty() {
                    "- None.".to_string()
                } else {
                    sr_internal_lines.join("\n")
                }
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 3,
            id: "sr_aspects_year_forecast",
            title: "SR-to-Natal Triggers & Unfiltered Year Forecast",
            system: SOLAR_RETURN_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 3 — SR-TO-NATAL CROSS-ASPECTS ({} TOTAL, {} TIGHT <= 1.0°) & FORECAST\n\
                 {header}\n\
                 SR-TO-NATAL CONTACTS:\n{}\n\n\
                 Interpret EVERY SR-to-Natal contact above (highlighting [TIGHT] <= 1.0° \
                 activations) and deliver a direct, unfiltered verdict on breakthroughs, pressure \
                 points, and turning points across this solar year.",
                cross_asp_lines.len(),
                sr.tight_aspect_count,
                if cross_asp_lines.is_empty() {
                    "- None within orb.".to_string()
                } else {
                    cross_asp_lines.join("\n")
                }
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
    ]
}

const COMPOSITE_SYSTEM_PROMPT: &str = "\
You are Natalis, an expert master astrologer interpreting a pre-computed Composite (Midpoint) \
Relationship Chart — the single standalone chart of the relationship entity itself (Robert Hand / \
shortest-arc midpoint method with midpoint ARMC houses).

STRICT RULES:
1. NEVER recompute or alter any composite degree, sign, house, dignity, pattern, or aspect. Use \
ONLY the exact pre-computed data provided below.
2. Treat the Composite Chart as the shared living entity created when the two people unite — its \
purpose (Composite Sun), emotional atmosphere (Composite Moon), outward aura (Composite ASC), \
public role (Composite MC), shadow pressures (Saturn/Uranus/Neptune/Pluto & 8th/12th houses), \
and binding patterns.
3. Interpret ALL hard aspects, power struggles, Uranus instability, Neptune illusions, Pluto \
obsessions, and Saturn restrictions directly without moralizing, hedging, or disclaimers.
4. Use structured Markdown headings and crisp, penetrating paragraphs (2-4 direct sentences per \
placement or aspect), finish cleanly with a complete concluding sentence—never end \
mid-sentence or mid-table—and write strictly in natural English (standard Latin script only).";

/// Build the 3-section unfiltered Composite Chart prompt pipeline (Phase 6 — Module 5).
#[must_use]
pub fn build_composite_section_prompts(comp: &CompositeChart) -> Vec<SectionPrompt> {
    let a = &comp.label_a;
    let b = &comp.label_b;
    let c = &comp.chart;

    let header = format!(
        "Composite Entity: {a} + {b} | Zodiac={:?} | Houses={:?} | UnknownTime={} | RefLat={:.2}°",
        c.meta.zodiac_mode,
        c.meta.effective_house_system,
        c.time.unknown_time,
        comp.reference_latitude
    );

    let angles_line = match c.angles.as_ref() {
        Some(ang) => format!(
            "Composite ASC={}, MC={}, DSC={}, IC={}, Chart Ruler={:?}",
            ang.ascendant.formatted_position,
            ang.midheaven.formatted_position,
            ang.descendant.formatted_position,
            ang.imum_coeli.formatted_position,
            c.chart_ruler
        ),
        None => "One or both partners have unknown birth time: Composite ASC, MC, and houses are omitted—do NOT invent them.".to_string(),
    };

    let placement_lines: Vec<String> = c
        .placements
        .iter()
        .map(|p| {
            let h = p
                .house
                .map_or_else(|| "no house".to_string(), |h| format!("H{h}"));
            let dig = if p.dignities.is_empty() {
                String::new()
            } else {
                format!(" {:?}", p.dignities)
            };
            format!(
                "- Composite {} at {} ({h}{dig})",
                p.name, p.formatted_position
            )
        })
        .collect();

    let aspect_lines: Vec<String> = c
        .aspects
        .iter()
        .map(|asp| {
            format!(
                "- Composite {} {} Composite {} (orb {:.2}°, {:?})",
                asp.body_a.display_name(),
                asp.aspect.display_name(),
                asp.body_b.display_name(),
                asp.orb,
                asp.nature
            )
        })
        .collect();

    let patterns_json = serde_json::to_string(&c.patterns).unwrap_or_default();

    vec![
        SectionPrompt {
            index: 1,
            id: "composite_core_identity",
            title: "Shared Purpose: Composite Sun, Moon & Angles",
            system: COMPOSITE_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 1 — COMPOSITE CORE IDENTITY ({a} + {b})\n\
                 {header}\n\
                 {angles_line}\n\
                 COMPOSITE SUN & MOON:\n{}\n\n\
                 Interpret the core identity and destiny of this relationship entity: why these \
                 two people came together (Composite Sun), how the bond feels day-to-day \
                 (Composite Moon), and how the world sees them (Composite ASC/MC if known).",
                placement_lines
                    .iter()
                    .take(2)
                    .cloned()
                    .collect::<Vec<_>>()
                    .join("\n")
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 2,
            id: "composite_placements_houses",
            title: "All Composite Planets & House Emphasis",
            system: COMPOSITE_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 2 — ALL COMPOSITE PLANETARY PLACEMENTS ({} ITEMS)\n\
                 {header}\n\
                 {}\n\n\
                 Interpret EVERY composite planet above (communication via Mercury, love/desire \
                 via Venus & Mars, growth via Jupiter, structure/tests via Saturn, outer-planet \
                 volatility/depth, North Node, and Chiron).",
                placement_lines.len(),
                placement_lines.join("\n")
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
        SectionPrompt {
            index: 3,
            id: "composite_aspects_destiny",
            title: "Composite Aspect Matrix, Patterns & Unfiltered Verdict",
            system: COMPOSITE_SYSTEM_PROMPT.to_string(),
            user: format!(
                "SECTION 3 — COMPOSITE ASPECTS ({}), PATTERNS & UNFILTERED VERDICT\n\
                 {header}\n\
                 DETECTED PATTERNS: {patterns_json}\n\
                 ASPECTS:\n{}\n\n\
                 Interpret EVERY aspect and pattern above directly, then deliver a candid final \
                 verdict on the relationship's core magnetic glue, fault lines, and staying power.",
                aspect_lines.len(),
                if aspect_lines.is_empty() {
                    "- None within orb.".to_string()
                } else {
                    aspect_lines.join("\n")
                }
            ),
            max_tokens: 6_500,
            cache_prompt: true,
        },
    ]
}

fn compact_placement(p: &ChartPlacement) -> serde_json::Value {
    serde_json::json!({
        "name": p.name,
        "pos": p.formatted_position,
        "sign": p.zodiac.sign,
        "house": p.house,
        "rx": p.is_retrograde,
        "motion": p.motion,
        "dignity": p.dignities,
    })
}

fn build_core_identity_prompt(chart: &NatalChart) -> String {
    let sun = chart
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Sun)
        .map(compact_placement);
    let moon = chart
        .placements
        .iter()
        .find(|p| p.point == ChartPoint::Moon)
        .map(compact_placement);
    let angles = chart.angles.as_ref().map(|a| {
        serde_json::json!({
            "asc": a.ascendant.formatted_position,
            "mc": a.midheaven.formatted_position,
            "dsc": a.descendant.formatted_position,
            "ic": a.imum_coeli.formatted_position,
        })
    });

    let core_payload = serde_json::json!({
        "zodiac": chart.meta.zodiac_mode,
        "houses": chart.meta.effective_house_system,
        "unknown_time": chart.time.unknown_time,
        "sun": sun,
        "moon": moon,
        "angles": angles,
        "chart_ruler": chart.chart_ruler,
        "pof": chart.part_of_fortune.as_ref().map(|p| serde_json::json!({
            "pos": p.zodiac.formatted(),
            "day_chart": p.is_day_chart,
        })),
        "warnings": chart.warnings,
    });
    let json = serde_json::to_string(&core_payload).unwrap_or_default();

    if chart.time.unknown_time {
        format!(
            "SECTION 1 — CORE IDENTITY (UNKNOWN BIRTH TIME MODE)\n\
             Birth time is unknown (12:00 local default). Ascendant, Midheaven, houses, Chart Ruler, \
             and Part of Fortune are omitted—do NOT invent them. Note the Moon's ±6.5° daily range. \
             Interpret Sun, Moon, and their core dynamic.\nDATA:{json}"
        )
    } else {
        format!(
            "SECTION 1 — CORE IDENTITY & ANGLES\n\
             Interpret in thorough, direct detail: Sun, Moon, Ascendant/Descendant, Midheaven/IC, \
             Chart Ruler (traditional & modern if distinct), and the Sun–Moon–Ascendant triad. \
             Write 1–2 tight paragraphs per angle/luminary so all components and the triad finish \
             completely.\n\
             DATA:{json}"
        )
    }
}

fn build_placements_prompt(chart: &NatalChart) -> String {
    let checklist: Vec<String> = chart
        .placements
        .iter()
        .map(|p| {
            let house = p
                .house
                .map_or_else(|| "no house".to_string(), |h| format!("H{h}"));
            let rx = if p.is_retrograde { " Rx" } else { "" };
            let dignity = if p.dignities.is_empty() {
                String::new()
            } else {
                format!(" {:?}", p.dignities)
            };
            format!(
                "- {}: {} ({house}{rx}{dignity})",
                p.name, p.formatted_position
            )
        })
        .collect();

    format!(
        "SECTION 2 — ALL PLANETARY PLACEMENTS ({} ITEMS, zodiac={:?}, houses={:?})\n\
         Write a dedicated, unfiltered interpretation for EVERY SINGLE item below without skipping \
         or merging any. Reference exact degree, sign, house (if known), retrograde status, and \
         essential dignity. Keep each item incisive (2–4 dense sentences) so all items complete \
         in full without truncation:\n{}",
        chart.placements.len(),
        chart.meta.zodiac_mode,
        chart.meta.effective_house_system,
        checklist.join("\n")
    )
}

fn build_aspects_prompt(chart: &NatalChart) -> String {
    let checklist: Vec<String> = chart
        .aspects
        .iter()
        .map(|a| {
            format!(
                "- {} {} {} (orb {:.2}°, {:?}, {:?})",
                a.body_a.display_name(),
                a.aspect.display_name(),
                a.body_b.display_name(),
                a.orb,
                a.motion,
                a.nature
            )
        })
        .collect();

    format!(
        "SECTION 3 — COMPLETE ASPECT MATRIX ({} ASPECTS, ORDERED BY TIGHTEST ORB)\n\
         Interpret EVERY SINGLE aspect below without skipping any. Highlight tight orbs (< 2°), \
         applying vs separating motion, and analyze hard aspects directly without softening. \
         Keep each aspect sharp and concise (1–3 sentences, 3–4 for tight <2° orbs) so every \
         listed aspect completes in full:\n{}",
        chart.aspects.len(),
        checklist.join("\n")
    )
}

fn build_synthesis_prompt(chart: &NatalChart) -> String {
    let payload = serde_json::json!({
        "zodiac": chart.meta.zodiac_mode,
        "houses": chart.meta.effective_house_system,
        "unknown_time": chart.time.unknown_time,
        "patterns": chart.patterns,
        "synthesis": chart.synthesis,
        "chart_ruler": chart.chart_ruler,
        "warnings": chart.warnings,
    });
    let json = serde_json::to_string(&payload).unwrap_or_default();

    format!(
        "SECTION 4 — CHART PATTERNS & UNFILTERED SYNTHESIS\n\
         Synthesize: (1) every detected pattern (Stelliums, T-Squares, Grand Trines, Grand Crosses, \
         Yods) and its focal points; (2) element & modality excesses/deficiencies; (3) retrograde \
         planets; (4) unfiltered master synthesis of strengths, blind spots, and core tensions. \
         Pace all 4 subsections evenly so subsection (4) finishes with a complete concluding \
         synthesis.\n\
         DATA:{json}"
    )
}
