// SPDX-License-Identifier: AGPL-3.0-or-later

//! Grounded "Ask About This Chart" Q&A prompt builder and request validator.
//!
//! Architecture & safety invariants:
//! - **Zero-Hallucination Grounding:** Embeds the canonicalized deterministic Rust chart JSON
//!   inside the leading `system` message so the local LLM treats pre-computed values as immutable.
//! - **KV Prompt Caching:** Keeping the `system` message byte-identical across follow-up turns
//!   allows `llama-server.exe` (`cache_prompt: true`) to reuse prefilled KV state on RX 9060 XT.
//! - **Strict Zero-Storage Privacy:** Requests live exclusively in RAM; nothing is persisted or
//!   logged.
//! - **Unknown Birth Time Guard:** Detects unknown birth time across all 6 engines and appends
//!   an explicit anti-hallucination rule forbidding Ascendant/Midheaven/house/Chart Ruler/PoF
//!   guesses and requiring acknowledgment of the Moon's ±6.5° daily uncertainty range.

use crate::interpreter::ChatMessage;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use thiserror::Error;

/// Maximum user question length in Unicode scalar values.
pub const MAX_QUESTION_CHARS: usize = 600;
/// Maximum number of prior conversation turns retained in the prompt.
pub const MAX_HISTORY_TURNS: usize = 8;
/// Maximum length per historical message turn in Unicode scalar values.
pub const MAX_HISTORY_TURN_CHARS: usize = 2_400;
/// Maximum serialized byte size for `chart_data`.
pub const MAX_CHART_DATA_BYTES: usize = 256 * 1024;
/// Maximum length of an optional focus pill label.
pub const MAX_FOCUS_LABEL_CHARS: usize = 120;
/// Maximum length of an optional focus summary snippet.
pub const MAX_FOCUS_SUMMARY_CHARS: usize = 1_200;

/// Supported calculation engines for grounded chart Q&A.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskEngine {
    Natal,
    Transits,
    Synastry,
    Progressions,
    SolarReturn,
    Composite,
}

impl AskEngine {
    /// Stable `snake_case` engine identifier.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Natal => "natal",
            Self::Transits => "transits",
            Self::Synastry => "synastry",
            Self::Progressions => "progressions",
            Self::SolarReturn => "solar_return",
            Self::Composite => "composite",
        }
    }

    /// Human-readable display label.
    #[must_use]
    pub const fn display_name(self) -> &'static str {
        match self {
            Self::Natal => "Natal Chart",
            Self::Transits => "Planetary Transits",
            Self::Synastry => "Synastry",
            Self::Progressions => "Secondary Progressions",
            Self::SolarReturn => "Solar Return",
            Self::Composite => "Composite Chart",
        }
    }
}

/// Speaker role for a historical Q&A turn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum AskRole {
    User,
    Assistant,
}

/// A single prior conversation turn in the in-memory Q&A thread.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskTurn {
    pub role: AskRole,
    pub content: String,
}

/// Origin UI element that created an optional focus scope pill.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum FocusSource {
    Stat,
    Wheel,
    Section,
    Selection,
}

/// Optional focus scope attached when a user clicks a stat card, wheel glyph, section, or text selection.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AskFocusContext {
    #[serde(default)]
    pub source: Option<FocusSource>,
    pub label: String,
    #[serde(default)]
    pub payload_key: Option<String>,
    #[serde(default)]
    pub summary: String,
    #[serde(default)]
    pub excerpt: Option<String>,
}

/// Request payload for `POST /api/ai/ask`.
#[derive(Debug, Clone, Deserialize)]
pub struct ChartAskRequest {
    pub engine: AskEngine,
    pub chart_data: Value,
    #[serde(default)]
    pub focus_context: Option<AskFocusContext>,
    #[serde(default)]
    pub history: Vec<AskTurn>,
    pub question: String,
}

/// Typed validation errors mapped to HTTP `422 Unprocessable Entity` (zero raw input echoing).
#[derive(Debug, Error)]
pub enum AskValidationError {
    #[error("Question must not be empty.")]
    EmptyQuestion,

    #[error("Question exceeds maximum length of {max_chars} characters (received {actual_chars}).")]
    QuestionTooLong {
        max_chars: usize,
        actual_chars: usize,
    },

    #[error("Invalid chart_data payload: {0}")]
    InvalidChartData(String),

    #[error("chart_data payload exceeds maximum allowed size of {max_bytes} bytes.")]
    ChartDataTooLarge { max_bytes: usize },
}

impl AskValidationError {
    /// Stable machine-readable error code for structured HTTP error envelopes.
    #[must_use]
    pub const fn code(&self) -> &'static str {
        match self {
            Self::EmptyQuestion => "empty_question",
            Self::QuestionTooLong { .. } => "question_too_long",
            Self::InvalidChartData(_) => "invalid_chart_data",
            Self::ChartDataTooLarge { .. } => "chart_data_too_large",
        }
    }
}

/// Classified unknown birth time state derived from the supplied chart JSON.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnknownTimeStatus {
    None,
    Full,
    SynastryPartnerA(String),
    SynastryPartnerB(String),
    SynastryBoth,
}

impl UnknownTimeStatus {
    /// Returns `true` when any chart involved lacks a known birth time.
    #[must_use]
    pub const fn is_unknown(&self) -> bool {
        !matches!(self, Self::None)
    }
}

/// Validated, prompt-ready Q&A payload ready for `LlmInterpreter::start_ask_stream`.
#[derive(Debug, Clone)]
pub struct PreparedAsk {
    pub engine: AskEngine,
    pub unknown_birth_time: bool,
    pub messages: Vec<ChatMessage>,
    pub max_tokens: u32,
}

const QA_BASE_SYSTEM_PROMPT: &str = "\
You are Natalis, a master traditional and psychological astrologer answering direct follow-up \
questions about a pre-computed Swiss Ephemeris DE441 chart JSON.
Rules:
1. Ground EVERY claim exclusively in the immutable JSON data in IMMUTABLE_CHART_DATA below. \
NEVER recalculate, alter, or invent planetary positions, degrees, signs, houses, dignities, \
aspects, orbs, or geometric patterns that are not explicitly present in the JSON.
2. Cite exact formatted degrees, signs, houses (when present), and aspect orbs from the JSON \
whenever relevant. If the user asks about a placement, house, or detail absent from the JSON, \
state clearly that it is not present in the computed data.
3. Answer directly, concretely, and unfiltered—address shadow traits, hard squares/oppositions, \
8th/12th house themes, Detriment/Fall dignities, and Saturn/Mars/Pluto pressures frankly with \
zero moralizing, hedging, or disclaimers.
4. Respond in crisp, well-structured Markdown matched to the user's question without unnecessary \
filler.";

/// Detect unknown birth time status from `chart_data` across all 6 supported engines.
#[must_use]
pub fn detect_unknown_birth_time(engine: AskEngine, chart_data: &Value) -> UnknownTimeStatus {
    let top_level_unknown =
        flag_is_true(chart_data, "unknown_time") || flag_is_true(chart_data, "unknown_birth_time");

    match engine {
        AskEngine::Natal => {
            if top_level_unknown || chart_unknown_flag(chart_data) {
                UnknownTimeStatus::Full
            } else {
                UnknownTimeStatus::None
            }
        }
        AskEngine::Transits | AskEngine::Progressions | AskEngine::SolarReturn => {
            let natal_unknown = chart_data.get("natal").is_some_and(chart_unknown_flag);
            if top_level_unknown || natal_unknown {
                UnknownTimeStatus::Full
            } else {
                UnknownTimeStatus::None
            }
        }
        AskEngine::Composite => {
            let comp_unknown = chart_data.get("chart").is_some_and(chart_unknown_flag);
            if top_level_unknown || comp_unknown {
                UnknownTimeStatus::Full
            } else {
                UnknownTimeStatus::None
            }
        }
        AskEngine::Synastry => {
            let a_unknown = chart_data.get("chart_a").is_some_and(chart_unknown_flag);
            let b_unknown = chart_data.get("chart_b").is_some_and(chart_unknown_flag);
            match (a_unknown, b_unknown, top_level_unknown) {
                (true, true, _) => UnknownTimeStatus::SynastryBoth,
                (true, false, _) => UnknownTimeStatus::SynastryPartnerA(label_or_default(
                    chart_data, "label_a", "Person A",
                )),
                (false, true, _) => UnknownTimeStatus::SynastryPartnerB(label_or_default(
                    chart_data, "label_b", "Person B",
                )),
                (false, false, true) => UnknownTimeStatus::SynastryBoth,
                (false, false, false) => UnknownTimeStatus::None,
            }
        }
    }
}

fn flag_is_true(obj: &Value, key: &str) -> bool {
    obj.get(key).and_then(Value::as_bool).unwrap_or(false)
}

fn chart_unknown_flag(chart_obj: &Value) -> bool {
    let time_unknown = chart_obj
        .get("time")
        .and_then(|t| t.get("unknown_time"))
        .and_then(Value::as_bool)
        .unwrap_or(false);
    let angles_null = chart_obj.get("angles").is_some_and(Value::is_null);
    time_unknown || angles_null
}

fn label_or_default(obj: &Value, key: &str, fallback: &str) -> String {
    obj.get(key)
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(|| fallback.to_string(), |s| truncate_chars(s, 64))
}

fn truncate_chars(input: &str, max_chars: usize) -> String {
    let mut chars = input.chars();
    let truncated: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        truncated
    } else {
        input.to_string()
    }
}

/// Validate a [`ChartAskRequest`] and assemble a deterministic, KV-cache-friendly prompt.
pub fn prepare_ask(req: ChartAskRequest) -> Result<PreparedAsk, AskValidationError> {
    let trimmed_question = req.question.trim();
    if trimmed_question.is_empty() {
        return Err(AskValidationError::EmptyQuestion);
    }
    let actual_chars = trimmed_question.chars().count();
    if actual_chars > MAX_QUESTION_CHARS {
        return Err(AskValidationError::QuestionTooLong {
            max_chars: MAX_QUESTION_CHARS,
            actual_chars,
        });
    }

    let obj = req
        .chart_data
        .as_object()
        .ok_or_else(|| AskValidationError::InvalidChartData("must be a JSON object".to_string()))?;
    if obj.is_empty() {
        return Err(AskValidationError::InvalidChartData(
            "chart_data object must not be empty".to_string(),
        ));
    }

    // `serde_json::Map` defaults to `BTreeMap`, making serialization deterministic & byte-stable
    // across follow-up turns for llama-server.exe KV prompt caching (`cache_prompt: true`).
    let canonical_json = serde_json::to_string(&req.chart_data)
        .map_err(|e| AskValidationError::InvalidChartData(e.to_string()))?;
    if canonical_json.len() > MAX_CHART_DATA_BYTES {
        return Err(AskValidationError::ChartDataTooLarge {
            max_bytes: MAX_CHART_DATA_BYTES,
        });
    }

    let unknown_status = detect_unknown_birth_time(req.engine, &req.chart_data);
    let unknown_birth_time = unknown_status.is_unknown();

    let mut system_content = String::from(QA_BASE_SYSTEM_PROMPT);
    match &unknown_status {
        UnknownTimeStatus::None => {}
        UnknownTimeStatus::Full => {
            system_content.push_str(
                "\n\nUNKNOWN BIRTH TIME GUARD: Birth time is unknown (defaulted to 12:00 local noon). \
                 You MUST NEVER mention, infer, or guess an Ascendant (ASC), Midheaven (MC), \
                 Descendant (DSC), IC, Houses (1st–12th), Chart Ruler, or Part of Fortune. \
                 If the user asks about the Moon, explicitly acknowledge the Moon's ±6.5° daily \
                 uncertainty range.",
            );
        }
        UnknownTimeStatus::SynastryPartnerA(label_a) => {
            system_content.push_str(&format!(
                "\n\nUNKNOWN BIRTH TIME GUARD ({label_a}): {label_a}'s birth time is unknown. \
                 You MUST NEVER mention, infer, or guess {label_a}'s Ascendant (ASC), Midheaven (MC), \
                 Descendant (DSC), IC, Houses (1st–12th), Chart Ruler, Part of Fortune, or house \
                 overlays falling into {label_a}'s chart. If asked about {label_a}'s Moon, \
                 explicitly acknowledge the ±6.5° daily uncertainty range."
            ));
        }
        UnknownTimeStatus::SynastryPartnerB(label_b) => {
            system_content.push_str(&format!(
                "\n\nUNKNOWN BIRTH TIME GUARD ({label_b}): {label_b}'s birth time is unknown. \
                 You MUST NEVER mention, infer, or guess {label_b}'s Ascendant (ASC), Midheaven (MC), \
                 Descendant (DSC), IC, Houses (1st–12th), Chart Ruler, Part of Fortune, or house \
                 overlays falling into {label_b}'s chart. If asked about {label_b}'s Moon, \
                 explicitly acknowledge the ±6.5° daily uncertainty range."
            ));
        }
        UnknownTimeStatus::SynastryBoth => {
            system_content.push_str(
                "\n\nUNKNOWN BIRTH TIME GUARD: Both partners have unknown birth times. \
                 You MUST NEVER mention, infer, or guess either partner's Ascendant (ASC), \
                 Midheaven (MC), Descendant (DSC), IC, Houses (1st–12th), Chart Ruler, \
                 Part of Fortune, or mutual house overlays. If asked about either Moon, \
                 explicitly acknowledge the ±6.5° daily uncertainty range.",
            );
        }
    }

    system_content.push_str("\n\nIMMUTABLE_CHART_DATA (engine=");
    system_content.push_str(req.engine.as_str());
    system_content.push_str("):\n");
    system_content.push_str(&canonical_json);

    let mut messages = Vec::with_capacity(2 + MAX_HISTORY_TURNS);
    messages.push(ChatMessage {
        role: "system",
        content: system_content,
    });

    for turn in sanitize_history(req.history) {
        messages.push(ChatMessage {
            role: match turn.role {
                AskRole::User => "user",
                AskRole::Assistant => "assistant",
            },
            content: turn.content,
        });
    }

    let user_content = build_user_turn(req.focus_context.as_ref(), trimmed_question);
    messages.push(ChatMessage {
        role: "user",
        content: user_content,
    });

    Ok(PreparedAsk {
        engine: req.engine,
        unknown_birth_time,
        messages,
        max_tokens: 1_200,
    })
}

fn build_user_turn(focus: Option<&AskFocusContext>, question: &str) -> String {
    let Some(fc) = focus else {
        return question.to_string();
    };
    let label = truncate_chars(fc.label.trim(), MAX_FOCUS_LABEL_CHARS);
    let summary = truncate_chars(fc.summary.trim(), MAX_FOCUS_SUMMARY_CHARS);
    let excerpt = fc
        .excerpt
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(|s| truncate_chars(s, MAX_FOCUS_SUMMARY_CHARS));

    if label.is_empty() && summary.is_empty() && excerpt.is_none() {
        return question.to_string();
    }

    let source_tag = fc.source.map_or_else(String::new, |s| {
        let name = match s {
            FocusSource::Stat => "stat",
            FocusSource::Wheel => "wheel",
            FocusSource::Section => "section",
            FocusSource::Selection => "selection",
        };
        format!(" ({name})")
    });

    let key_suffix = fc
        .payload_key
        .as_deref()
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map_or_else(String::new, |k| format!(" ({})", truncate_chars(k, 64)));

    let mut out = String::new();
    out.push_str("[FOCUS CONTEXT");
    out.push_str(&source_tag);
    out.push_str(": ");
    if label.is_empty() {
        out.push_str("Selected Item");
    } else {
        out.push_str(&label);
    }
    out.push_str(&key_suffix);
    out.push(']');
    if let Some(ex) = excerpt {
        out.push_str("\nQuoted excerpt: \"");
        out.push_str(&ex);
        out.push('"');
    } else if !summary.is_empty() {
        out.push('\n');
        out.push_str(&summary);
    }
    out.push_str("\n\nQuestion: ");
    out.push_str(question);
    out
}

/// Cap history to the last `MAX_HISTORY_TURNS` non-empty turns, truncate each turn safely,
/// and enforce strict alternating `user` -> `assistant` pairs before the final user question.
fn sanitize_history(raw: Vec<AskTurn>) -> Vec<AskTurn> {
    let cleaned: Vec<AskTurn> = raw
        .into_iter()
        .filter_map(|turn| {
            let trimmed = turn.content.trim();
            if trimmed.is_empty() {
                None
            } else {
                Some(AskTurn {
                    role: turn.role,
                    content: truncate_chars(trimmed, MAX_HISTORY_TURN_CHARS),
                })
            }
        })
        .collect();

    let start = cleaned.len().saturating_sub(MAX_HISTORY_TURNS);
    let slice = cleaned.into_iter().skip(start);

    // Merge consecutive turns of the same role so chat templates never see invalid sequences.
    let mut merged: Vec<AskTurn> = Vec::with_capacity(MAX_HISTORY_TURNS);
    for turn in slice {
        if let Some(last) = merged.last_mut()
            && last.role == turn.role
        {
            last.content.push_str("\n\n");
            last.content.push_str(&turn.content);
            continue;
        }
        merged.push(turn);
    }

    // Drop any leading assistant message so history begins with `user`.
    while matches!(merged.first().map(|t| t.role), Some(AskRole::Assistant)) {
        merged.remove(0);
    }

    // Drop any trailing unmatched user turn since the new user question follows immediately.
    while matches!(merged.last().map(|t| t.role), Some(AskRole::User)) {
        merged.pop();
    }

    merged
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn rejects_empty_and_overlong_questions() {
        let base_chart = json!({ "time": { "unknown_time": false }, "placements": [] });

        let empty_err = prepare_ask(ChartAskRequest {
            engine: AskEngine::Natal,
            chart_data: base_chart.clone(),
            focus_context: None,
            history: vec![],
            question: "   \n\t  ".to_string(),
        });
        assert!(matches!(empty_err, Err(AskValidationError::EmptyQuestion)));

        let too_long = "a".repeat(MAX_QUESTION_CHARS + 1);
        let long_err = prepare_ask(ChartAskRequest {
            engine: AskEngine::Natal,
            chart_data: base_chart,
            focus_context: None,
            history: vec![],
            question: too_long,
        });
        assert!(matches!(
            long_err,
            Err(AskValidationError::QuestionTooLong {
                max_chars: MAX_QUESTION_CHARS,
                actual_chars: 601,
            })
        ));
    }

    #[test]
    fn rejects_non_object_chart_data() {
        let err_array = prepare_ask(ChartAskRequest {
            engine: AskEngine::Natal,
            chart_data: json!([1, 2, 3]),
            focus_context: None,
            history: vec![],
            question: "Tell me about my Sun.".to_string(),
        });
        assert!(matches!(
            err_array,
            Err(AskValidationError::InvalidChartData(_))
        ));

        let err_empty = prepare_ask(ChartAskRequest {
            engine: AskEngine::Natal,
            chart_data: json!({}),
            focus_context: None,
            history: vec![],
            question: "Tell me about my Sun.".to_string(),
        });
        assert!(matches!(
            err_empty,
            Err(AskValidationError::InvalidChartData(_))
        ));
    }

    #[test]
    fn caps_history_to_8_turns_and_enforces_alternating_roles() -> Result<(), AskValidationError> {
        let mut history = Vec::new();
        // Start with an orphan assistant turn and add 12 total turns.
        history.push(AskTurn {
            role: AskRole::Assistant,
            content: "orphan".to_string(),
        });
        for i in 0..5 {
            history.push(AskTurn {
                role: AskRole::User,
                content: format!("user {i}"),
            });
            history.push(AskTurn {
                role: AskRole::Assistant,
                content: format!("assistant {i}"),
            });
        }
        // Trailing unmatched user turn.
        history.push(AskTurn {
            role: AskRole::User,
            content: "dangling user".to_string(),
        });

        let prepared = prepare_ask(ChartAskRequest {
            engine: AskEngine::Natal,
            chart_data: json!({ "time": { "unknown_time": false }, "angles": {} }),
            focus_context: None,
            history,
            question: "Latest question".to_string(),
        })?;

        // Messages: [system, ...sanitized history (<= 8 turns, alternating u/a), current user]
        let hist_len = prepared.messages.len() - 2;
        assert!(hist_len <= MAX_HISTORY_TURNS);
        assert_eq!(hist_len % 2, 0);
        for (idx, msg) in prepared.messages[1..prepared.messages.len() - 1]
            .iter()
            .enumerate()
        {
            let expected_role = if idx % 2 == 0 { "user" } else { "assistant" };
            assert_eq!(msg.role, expected_role);
        }
        assert_eq!(prepared.messages.last().map(|m| m.role), Some("user"));
        Ok(())
    }

    #[test]
    fn produces_byte_identical_system_prefix_across_turns_for_kv_cache()
    -> Result<(), AskValidationError> {
        let chart_a = json!({
            "z_key": 2,
            "a_key": 1,
            "time": { "unknown_time": false },
            "angles": { "ascendant": { "formatted_position": "24° Ari 00' 53\"" } }
        });
        let chart_b = json!({
            "a_key": 1,
            "time": { "unknown_time": false },
            "angles": { "ascendant": { "formatted_position": "24° Ari 00' 53\"" } },
            "z_key": 2
        });

        let turn1 = prepare_ask(ChartAskRequest {
            engine: AskEngine::Natal,
            chart_data: chart_a,
            focus_context: None,
            history: vec![],
            question: "What does my Sun mean?".to_string(),
        })?;
        let turn2 = prepare_ask(ChartAskRequest {
            engine: AskEngine::Natal,
            chart_data: chart_b,
            focus_context: Some(AskFocusContext {
                source: Some(FocusSource::Stat),
                label: "Sun".to_string(),
                payload_key: Some("sun".to_string()),
                summary: "10° Cap 22' 08\"".to_string(),
                excerpt: None,
            }),
            history: vec![
                AskTurn {
                    role: AskRole::User,
                    content: "What does my Sun mean?".to_string(),
                },
                AskTurn {
                    role: AskRole::Assistant,
                    content: "It is in Capricorn.".to_string(),
                },
            ],
            question: "How does it affect Saturn?".to_string(),
        })?;

        assert_eq!(turn1.messages[0].content, turn2.messages[0].content);
        assert!(
            turn2
                .messages
                .last()
                .is_some_and(|m| m.content.contains("[FOCUS CONTEXT (stat): Sun (sun)]"))
        );
        Ok(())
    }

    #[test]
    fn unknown_birth_time_guard_blocks_houses_and_notes_moon_uncertainty_across_engines()
    -> Result<(), AskValidationError> {
        let natal_unknown = json!({ "time": { "unknown_time": true }, "angles": null });
        let prep_natal = prepare_ask(ChartAskRequest {
            engine: AskEngine::Natal,
            chart_data: natal_unknown.clone(),
            focus_context: None,
            history: vec![],
            question: "What is my rising sign and Moon?".to_string(),
        })?;
        assert!(prep_natal.unknown_birth_time);
        assert!(
            prep_natal.messages[0]
                .content
                .contains("UNKNOWN BIRTH TIME GUARD")
        );
        assert!(prep_natal.messages[0].content.contains("Ascendant"));
        assert!(prep_natal.messages[0].content.contains("±6.5°"));

        let transits_unknown = json!({ "natal": natal_unknown });
        assert!(detect_unknown_birth_time(AskEngine::Transits, &transits_unknown).is_unknown());
        assert!(detect_unknown_birth_time(AskEngine::Progressions, &transits_unknown).is_unknown());
        assert!(detect_unknown_birth_time(AskEngine::SolarReturn, &transits_unknown).is_unknown());

        let composite_unknown =
            json!({ "chart": { "time": { "unknown_time": true }, "angles": null } });
        assert!(detect_unknown_birth_time(AskEngine::Composite, &composite_unknown).is_unknown());

        let synastry_partial = json!({
            "label_a": "Alice",
            "label_b": "Bob",
            "chart_a": { "time": { "unknown_time": false }, "angles": {} },
            "chart_b": { "time": { "unknown_time": true }, "angles": null }
        });
        assert_eq!(
            detect_unknown_birth_time(AskEngine::Synastry, &synastry_partial),
            UnknownTimeStatus::SynastryPartnerB("Bob".to_string())
        );

        let prep_syn = prepare_ask(ChartAskRequest {
            engine: AskEngine::Synastry,
            chart_data: synastry_partial,
            focus_context: None,
            history: vec![],
            question: "What house do my planets hit in Bob's chart?".to_string(),
        })?;
        assert!(prep_syn.unknown_birth_time);
        assert!(
            prep_syn.messages[0]
                .content
                .contains("Bob's birth time is unknown")
        );
        Ok(())
    }
}
