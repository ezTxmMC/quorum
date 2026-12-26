use crate::i18n::Lang;
use crate::state::catalog::{
    all_models_for_provider, default_visible_model, enabled_providers, is_model_hidden,
    model_display_label, provider_meta,
};
use crate::state::models::{ProviderStatus, Settings};
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use uuid::Uuid;

pub const PARTICIPANT_PALETTE: &[u32] = &[
    0x60A5FA, // Sky Blue
    0xA78BFA, // Violet
    0x34D399, // Emerald
    0xFBBF24, // Amber
    0xFB7185, // Rose
    0x22D3EE, // Cyan
];

pub const ROLE_SUGGESTIONS: &[(&str, &str)] = &[
    ("Architekt", "Architect"),
    ("Kritiker", "Critic"),
    ("Pragmatiker", "Pragmatist"),
    ("Visionär", "Visionary"),
    ("Sicherheit", "Security"),
    ("Nutzer-Fokus", "User Advocate"),
];

pub const MAX_PARTICIPANTS: usize = 6;
pub const MIN_PARTICIPANTS: usize = 2;
const DEFAULT_MAX_ROUNDS: u32 = 4;
const MAX_TRANSCRIPT_PROMPT_CHARS: usize = 28_000;

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum DurationPreset {
    Quick,
    #[default]
    Standard,
    Deep,
    Open,
    Custom,
}

impl DurationPreset {
    pub const fn selectable() -> &'static [Self] {
        &[Self::Quick, Self::Standard, Self::Deep, Self::Open]
    }

    pub const fn duration_secs(self) -> Option<u64> {
        match self {
            Self::Quick => Some(120),
            Self::Standard => Some(300),
            Self::Deep => Some(600),
            Self::Open => None,
            Self::Custom => Some(300),
        }
    }

    pub const fn default_max_rounds(self) -> u32 {
        match self {
            Self::Quick => 2,
            Self::Standard => 4,
            Self::Deep => 7,
            Self::Open => 12,
            Self::Custom => 4,
        }
    }

    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Quick, Lang::En) => "Quick",
            (Self::Quick, _) => "Kurz",
            (Self::Standard, Lang::En) => "Balanced",
            (Self::Standard, _) => "Mittel",
            (Self::Deep, Lang::En) => "Deep Dive",
            (Self::Deep, _) => "Tiefgehend",
            (Self::Open, Lang::En) => "Until Consensus",
            (Self::Open, _) => "Bis Einigung",
            (Self::Custom, Lang::En) => "Custom",
            (Self::Custom, _) => "Eigene Dauer",
        }
    }

    pub const fn subtitle(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Quick, Lang::En) => "2 min · max 2 rounds",
            (Self::Quick, _) => "2 Min · max. 2 Runden",
            (Self::Standard, Lang::En) => "5 min · max 4 rounds",
            (Self::Standard, _) => "5 Min · max. 4 Runden",
            (Self::Deep, Lang::En) => "10 min · max 7 rounds",
            (Self::Deep, _) => "10 Min · max. 7 Runden",
            (Self::Open, Lang::En) => "No timer · max 12 rounds",
            (Self::Open, _) => "Ohne Limit · max. 12 Runden",
            (Self::Custom, Lang::En) => "Custom timer",
            (Self::Custom, _) => "Individuell",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Quick => "zap",
            Self::Standard => "clock",
            Self::Deep => "flame",
            Self::Open => "sparkles",
            Self::Custom => "sliders-horizontal",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ConversationStyle {
    #[default]
    Balanced,
    Debate,
    Brainstorm,
    Architecture,
}

impl ConversationStyle {
    pub const fn all() -> &'static [Self] {
        &[
            Self::Balanced,
            Self::Debate,
            Self::Brainstorm,
            Self::Architecture,
        ]
    }

    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Balanced, Lang::En) => "Constructive",
            (Self::Balanced, _) => "Konstruktiv",
            (Self::Debate, Lang::En) => "Pro & Con",
            (Self::Debate, _) => "Pro & Kontra",
            (Self::Brainstorm, Lang::En) => "Brainstorming",
            (Self::Brainstorm, _) => "Brainstorming",
            (Self::Architecture, Lang::En) => "Architecture",
            (Self::Architecture, _) => "Architektur",
        }
    }

    pub const fn hint(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Balanced, Lang::En) => "Collaborative trade-offs toward a clear consensus",
            (Self::Balanced, _) => "Gemeinsame Abwägung bis zur tragfähigen Lösung",
            (Self::Debate, Lang::En) => "Challenge assumptions with sharp counterarguments",
            (Self::Debate, _) => "These, Gegenthese und kritische Prüfung",
            (Self::Brainstorm, Lang::En) => "Explore diverse options and combine best ideas",
            (Self::Brainstorm, _) => "Kreative Optionen sammeln und kombinieren",
            (Self::Architecture, Lang::En) => "ADR mindset: trade-offs, risks, implementation plan",
            (Self::Architecture, _) => "ADR-Stil: Trade-offs, Risiken & Umsetzungsplan",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Balanced => "messages-square",
            Self::Debate => "git-compare",
            Self::Brainstorm => "sparkles",
            Self::Architecture => "layers",
        }
    }

    pub const fn prompt_directive(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Balanced, Lang::En) => {
                "Work constructively with the other models to weigh trade-offs, resolve open questions, and converge on the strongest shared recommendation."
            }
            (Self::Balanced, _) => {
                "Arbeite konstruktiv mit den anderen Modellen zusammen, wäge Vor- und Nachteile ab, kläre offene Fragen und finde die beste gemeinsame Empfehlung."
            }
            (Self::Debate, Lang::En) => {
                "Stress-test every claim with clear pro/con arguments, expose blind spots, and only agree once objections are credibly addressed."
            }
            (Self::Debate, _) => {
                "Prüfe jede These kritisch mit klaren Pro-/Kontra-Argumenten, decke blinde Flecken auf und stimme erst zu, wenn Einwände sauber geklärt sind."
            }
            (Self::Brainstorm, Lang::En) => {
                "Generate creative alternatives, build on promising ideas from other participants, and refine them into a cohesive actionable concept."
            }
            (Self::Brainstorm, _) => {
                "Entwickle kreative Alternativen, greife starke Ideen der anderen auf und kombiniere sie zu einem schlüssigen, umsetzbaren Konzept."
            }
            (Self::Architecture, Lang::En) => {
                "Discuss like a senior architecture review board: evaluate scalability, maintainability, failure modes, cost, and a concrete rollout plan."
            }
            (Self::Architecture, _) => {
                "Diskutiere wie ein erfahrenes Architektur-Board: bewerte Skalierbarkeit, Wartbarkeit, Risiken, Aufwand und einen konkreten Umsetzungsplan."
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ParticipantStance {
    #[default]
    Pending,
    Agree,
    Partial,
    Disagree,
}

impl ParticipantStance {
    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Pending, Lang::En) => "Waiting",
            (Self::Pending, _) => "Offen",
            (Self::Agree, Lang::En) => "Agreed",
            (Self::Agree, _) => "Einig",
            (Self::Partial, Lang::En) => "Partial",
            (Self::Partial, _) => "Teilweise",
            (Self::Disagree, Lang::En) => "Disagrees",
            (Self::Disagree, _) => "Widerspruch",
        }
    }

    pub const fn icon(self) -> &'static str {
        match self {
            Self::Pending => "circle-dashed",
            Self::Agree => "check-circle-2",
            Self::Partial => "circle-alert",
            Self::Disagree => "circle-x",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub enum ConversationStatus {
    #[default]
    Draft,
    Running,
    Paused,
    Synthesizing,
    GeneratingImage,
    Completed,
    Error,
}

impl ConversationStatus {
    pub const fn label(self, lang: Lang) -> &'static str {
        match (self, lang) {
            (Self::Draft, Lang::En) => "Draft",
            (Self::Draft, _) => "Entwurf",
            (Self::Running, Lang::En) => "Discussing",
            (Self::Running, _) => "Diskutiert",
            (Self::Paused, Lang::En) => "Paused",
            (Self::Paused, _) => "Pausiert",
            (Self::Synthesizing, Lang::En) => "Synthesizing",
            (Self::Synthesizing, _) => "Erstellt Ergebnis",
            (Self::GeneratingImage, Lang::En) => "Generating image",
            (Self::GeneratingImage, _) => "Erstellt Bild",
            (Self::Completed, Lang::En) => "Completed",
            (Self::Completed, _) => "Abgeschlossen",
            (Self::Error, Lang::En) => "Error",
            (Self::Error, _) => "Fehler",
        }
    }

    pub const fn is_active(self) -> bool {
        matches!(
            self,
            Self::Running | Self::Synthesizing | Self::GeneratingImage
        )
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationParticipant {
    pub id: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default)]
    pub effort: Option<String>,
    #[serde(default)]
    pub role: String,
    #[serde(default = "default_participant_color")]
    pub color_hex: u32,
}

fn default_participant_color() -> u32 {
    PARTICIPANT_PALETTE[0]
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationTurn {
    pub id: String,
    #[serde(default)]
    pub round: u32,
    #[serde(default)]
    pub participant_id: Option<String>,
    #[serde(default)]
    pub speaker_name: String,
    #[serde(default)]
    pub speaker_role: String,
    #[serde(default)]
    pub provider: String,
    #[serde(default)]
    pub model: String,
    #[serde(default = "default_participant_color")]
    pub color_hex: u32,
    #[serde(default)]
    pub text: String,
    #[serde(default)]
    pub thinking: String,
    #[serde(default)]
    pub stance: ParticipantStance,
    #[serde(default)]
    pub consensus_ready: bool,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
    #[serde(default)]
    pub error: Option<String>,
}

impl ConversationTurn {
    pub fn is_moderator(&self) -> bool {
        self.participant_id.is_none()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationImage {
    pub id: String,
    #[serde(default)]
    pub version: u32,
    #[serde(default)]
    pub path: String,
    #[serde(default)]
    pub engine: String,
    #[serde(default)]
    pub prompt: String,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub after_turn_count: usize,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub error: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationResult {
    #[serde(default)]
    pub markdown: String,
    #[serde(default)]
    pub synthesizer_name: String,
    #[serde(default)]
    pub synthesizer_provider: String,
    #[serde(default)]
    pub synthesizer_model: String,
    #[serde(default)]
    pub consensus_reached: bool,
    #[serde(default)]
    pub reason: String,
    #[serde(default)]
    pub generated_at: u64,
    #[serde(default)]
    pub duration_ms: u64,
    #[serde(default)]
    pub input_tokens: u64,
    #[serde(default)]
    pub output_tokens: u64,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct ConversationSession {
    pub id: String,
    #[serde(default)]
    pub title: String,
    #[serde(default)]
    pub topic: String,
    #[serde(default)]
    pub cwd: Option<String>,
    #[serde(default)]
    pub include_project_context: bool,
    #[serde(default)]
    pub style: ConversationStyle,
    #[serde(default)]
    pub duration_preset: DurationPreset,
    #[serde(default = "default_duration_limit")]
    pub duration_limit_secs: Option<u64>,
    #[serde(default = "default_max_rounds")]
    pub max_rounds: u32,
    #[serde(default = "default_true")]
    pub early_consensus: bool,
    #[serde(default)]
    pub image_gen_enabled: bool,
    #[serde(default)]
    pub image_engine: Option<String>,
    #[serde(default)]
    pub auto_generate_image: bool,
    #[serde(default)]
    pub images: Vec<ConversationImage>,
    #[serde(default)]
    pub participants: Vec<ConversationParticipant>,
    #[serde(default)]
    pub synthesizer_participant_id: Option<String>,
    #[serde(default)]
    pub status: ConversationStatus,
    #[serde(default)]
    pub current_round: u32,
    #[serde(default)]
    pub active_participant_index: Option<usize>,
    #[serde(default)]
    pub elapsed_secs: u64,
    #[serde(default)]
    pub turns: Vec<ConversationTurn>,
    /// Turn index where the current consensus phase began (advanced on moderator interjections
    /// or manual continuation so prior agreements never bypass a new group discussion).
    #[serde(default)]
    pub consensus_epoch_turn: usize,
    #[serde(default)]
    pub result: Option<ConversationResult>,
    #[serde(default)]
    pub last_error: Option<String>,
    #[serde(default)]
    pub created_at: u64,
    #[serde(default)]
    pub updated_at: u64,
}

fn default_duration_limit() -> Option<u64> {
    DurationPreset::Standard.duration_secs()
}

fn default_max_rounds() -> u32 {
    DEFAULT_MAX_ROUNDS
}

fn default_true() -> bool {
    true
}

impl Default for ConversationSession {
    fn default() -> Self {
        Self {
            id: Uuid::new_v4().to_string(),
            title: String::new(),
            topic: String::new(),
            cwd: None,
            include_project_context: false,
            style: ConversationStyle::Balanced,
            duration_preset: DurationPreset::Standard,
            duration_limit_secs: DurationPreset::Standard.duration_secs(),
            max_rounds: DurationPreset::Standard.default_max_rounds(),
            early_consensus: true,
            image_gen_enabled: false,
            image_engine: None,
            auto_generate_image: true,
            images: Vec::new(),
            participants: Vec::new(),
            synthesizer_participant_id: None,
            status: ConversationStatus::Draft,
            current_round: 0,
            active_participant_index: None,
            elapsed_secs: 0,
            turns: Vec::new(),
            consensus_epoch_turn: 0,
            result: None,
            last_error: None,
            created_at: 0,
            updated_at: 0,
        }
    }
}

impl ConversationSession {
    pub fn synthesizer(&self) -> Option<&ConversationParticipant> {
        if let Some(ref target_id) = self.synthesizer_participant_id
            && let Some(found) = self.participants.iter().find(|p| &p.id == target_id)
        {
            return Some(found);
        }
        self.participants.first()
    }

    pub fn model_turn_count(&self) -> usize {
        self.turns.iter().filter(|t| !t.is_moderator()).count()
    }

    pub fn completed_rounds(&self) -> u32 {
        let n = self.participants.len();
        if n == 0 {
            return 0;
        }
        (self.model_turn_count() / n) as u32
    }

    pub fn total_tokens(&self) -> (u64, u64) {
        let mut inp = 0u64;
        let mut out = 0u64;
        for t in &self.turns {
            inp = inp.saturating_add(t.input_tokens);
            out = out.saturating_add(t.output_tokens);
        }
        if let Some(ref res) = self.result {
            inp = inp.saturating_add(res.input_tokens);
            out = out.saturating_add(res.output_tokens);
        }
        (inp, out)
    }

    pub fn apply_preset(&mut self, preset: DurationPreset) {
        self.duration_preset = preset;
        if preset != DurationPreset::Custom {
            self.duration_limit_secs = preset.duration_secs();
            self.max_rounds = preset.default_max_rounds();
        }
    }

    pub fn latest_image(&self) -> Option<&ConversationImage> {
        self.images
            .iter()
            .rev()
            .find(|img| !img.path.trim().is_empty() && img.error.is_none())
    }

    pub fn next_image_version(&self) -> u32 {
        self.images.iter().map(|img| img.version).max().unwrap_or(0) + 1
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ParsedTurnResponse {
    pub clean_text: String,
    pub stance: ParticipantStance,
    pub consensus_ready: bool,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ConsensusSnapshot {
    pub stances: Vec<(String, ParticipantStance, bool)>,
    pub participants_spoken: usize,
    pub agreed_count: usize,
    pub partial_count: usize,
    pub disagree_count: usize,
    pub ready_count: usize,
    pub consensus_pct: u8,
    pub reached: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum NextConversationStep {
    Speak {
        round: u32,
        participant_index: usize,
    },
    Synthesize {
        consensus_reached: bool,
        reason: String,
    },
}

/// Parses trailing `[[STANCE: ...]]` and `[[CONSENSUS_READY]]` markers and strips them from
/// display text so the discussion transcript remains clean prose.
pub fn parse_turn_response(raw: &str) -> ParsedTurnResponse {
    let mut stance = ParticipantStance::Pending;
    let mut consensus_ready = false;
    let mut kept_lines: Vec<String> = Vec::new();

    for line in raw.lines() {
        let (cleaned, line_stance, line_ready) = strip_markers_from_line(line);
        if let Some(found) = line_stance {
            stance = found;
        }
        if line_ready {
            consensus_ready = true;
        }
        let had_marker = line_stance.is_some() || line_ready;
        if had_marker && cleaned.trim().is_empty() {
            continue;
        }
        kept_lines.push(cleaned);
    }

    let clean_text = kept_lines.join("\n").trim().to_owned();
    ParsedTurnResponse {
        clean_text,
        stance,
        consensus_ready,
    }
}

/// Strips protocol tags during live streaming, including an incomplete trailing `[[...` token,
/// so users never see internal control tags flicker while a model is still typing.
pub fn strip_live_markers(raw: &str) -> String {
    let mut parsed = parse_turn_response(raw).clean_text;
    if let Some(open) = parsed.rfind("[[")
        && !parsed[open..].contains("]]")
    {
        let tail = &parsed[open..];
        let lower = tail.to_ascii_lowercase();
        let looks_like_protocol = tail.len() <= 32
            && (tail == "[["
                || "[[stance".starts_with(&lower)
                || lower.starts_with("[[stance")
                || "[[consensus_ready]]".starts_with(&lower));
        if looks_like_protocol {
            parsed.truncate(open);
            parsed = parsed.trim_end().to_owned();
        }
    }
    parsed
}

fn strip_markers_from_line(line: &str) -> (String, Option<ParticipantStance>, bool) {
    let mut out = String::with_capacity(line.len());
    let mut stance: Option<ParticipantStance> = None;
    let mut ready = false;
    let mut rest = line;

    while let Some(open) = rest.find("[[") {
        out.push_str(&rest[..open]);
        let after_open = &rest[open + 2..];
        let Some(close) = after_open.find("]]") else {
            out.push_str(&rest[open..]);
            rest = "";
            break;
        };
        let inside = after_open[..close].trim();
        let upper = inside.to_ascii_uppercase();
        if let Some(val) = upper.strip_prefix("STANCE:") {
            let token = val.trim();
            if token.starts_with("AGREE") || token.starts_with("EINIG") {
                stance = Some(ParticipantStance::Agree);
            } else if token.starts_with("DISAGREE") || token.starts_with("WIDERSPRUCH") {
                stance = Some(ParticipantStance::Disagree);
            } else if token.starts_with("PARTIAL") || token.starts_with("TEILWEISE") {
                stance = Some(ParticipantStance::Partial);
            }
        } else if upper == "CONSENSUS_READY"
            || upper == "CONSENSUS"
            || upper == "KONSENS"
            || upper == "EINIGUNG"
        {
            ready = true;
        } else {
            out.push_str(&rest[open..open + 2 + close + 2]);
        }
        rest = &after_open[close + 2..];
    }
    out.push_str(rest);
    (out.trim_end().to_owned(), stance, ready)
}

pub fn consensus_epoch_start(conv: &ConversationSession) -> usize {
    let after_moderator = conv
        .turns
        .iter()
        .rposition(ConversationTurn::is_moderator)
        .map_or(0, |idx| idx + 1);
    conv.consensus_epoch_turn
        .max(after_moderator)
        .min(conv.turns.len())
}

pub fn evaluate_consensus(conv: &ConversationSession) -> ConsensusSnapshot {
    let epoch_start = consensus_epoch_start(conv);
    let mut latest: HashMap<&str, (ParticipantStance, bool)> = HashMap::new();
    let mut epoch_model_turns = 0usize;
    for turn in &conv.turns[epoch_start..] {
        if turn.error.is_some() {
            continue;
        }
        let Some(ref pid) = turn.participant_id else {
            continue;
        };
        epoch_model_turns += 1;
        latest.insert(pid.as_str(), (turn.stance, turn.consensus_ready));
    }

    let mut stances = Vec::with_capacity(conv.participants.len());
    let mut participants_spoken = 0usize;
    let mut agreed_count = 0usize;
    let mut partial_count = 0usize;
    let mut disagree_count = 0usize;
    let mut ready_count = 0usize;
    let mut score_sum = 0u32;

    for p in &conv.participants {
        if let Some(&(stance, ready)) = latest.get(p.id.as_str()) {
            participants_spoken += 1;
            if ready {
                ready_count += 1;
            }
            match stance {
                ParticipantStance::Agree => {
                    agreed_count += 1;
                    score_sum += 100;
                }
                ParticipantStance::Partial => {
                    partial_count += 1;
                    score_sum += 55;
                }
                ParticipantStance::Disagree => {
                    disagree_count += 1;
                }
                ParticipantStance::Pending => {
                    score_sum += 25;
                }
            }
            stances.push((p.id.clone(), stance, ready));
        } else {
            stances.push((p.id.clone(), ParticipantStance::Pending, false));
        }
    }

    let total = conv.participants.len();
    let consensus_pct = if total == 0 {
        0
    } else {
        (score_sum / total as u32).min(100) as u8
    };
    let completed_rounds_in_epoch = epoch_model_turns.checked_div(total).unwrap_or(0) as u32;
    let all_spoken = total >= MIN_PARTICIPANTS && participants_spoken == total;
    let all_agreed = total >= MIN_PARTICIPANTS && agreed_count == total;
    let reached =
        all_spoken && all_agreed && (completed_rounds_in_epoch >= 2 || ready_count == total);

    ConsensusSnapshot {
        stances,
        participants_spoken,
        agreed_count,
        partial_count,
        disagree_count,
        ready_count,
        consensus_pct,
        reached,
    }
}

pub fn next_conversation_step(
    conv: &ConversationSession,
    elapsed_secs: u64,
    lang: Lang,
) -> NextConversationStep {
    let n = conv.participants.len();
    if n == 0 {
        return NextConversationStep::Synthesize {
            consensus_reached: false,
            reason: if lang == Lang::En {
                "No participants configured".to_owned()
            } else {
                "Keine Teilnehmer konfiguriert".to_owned()
            },
        };
    }

    let attempts = conv.model_turn_count();
    let epoch_start = consensus_epoch_start(conv);
    let epoch_attempts = conv.turns[epoch_start..]
        .iter()
        .filter(|t| !t.is_moderator())
        .count();
    let consensus = evaluate_consensus(conv);
    let completed_rounds = (attempts / n) as u32;

    if conv.early_consensus && consensus.reached {
        let rounds = completed_rounds.max(1);
        let reason = if lang == Lang::En {
            format!("Consensus reached after round {rounds}")
        } else {
            format!("Einigung nach Runde {rounds}")
        };
        return NextConversationStep::Synthesize {
            consensus_reached: true,
            reason,
        };
    }

    // Require every participant to respond at least once in the current phase before a timer or
    // round boundary terminates the group discussion into synthesis.
    let full_group_responded = epoch_attempts >= n;

    if let Some(limit) = conv.duration_limit_secs
        && elapsed_secs >= limit
        && full_group_responded
    {
        let formatted = format_elapsed(limit);
        let reason = if consensus.reached {
            if lang == Lang::En {
                format!("Consensus reached within time limit ({formatted})")
            } else {
                format!("Einigung im Zeitlimit ({formatted})")
            }
        } else if lang == Lang::En {
            format!("Time limit reached ({formatted})")
        } else {
            format!("Zeitlimit erreicht ({formatted})")
        };
        return NextConversationStep::Synthesize {
            consensus_reached: consensus.reached,
            reason,
        };
    }

    let next_round = (attempts / n) as u32 + 1;
    let max_rounds = conv.max_rounds.max(1);
    if next_round > max_rounds && full_group_responded {
        let reason = if consensus.reached {
            if lang == Lang::En {
                format!("Consensus reached after {max_rounds} rounds")
            } else {
                format!("Einigung nach {max_rounds} Runden")
            }
        } else if lang == Lang::En {
            format!("Maximum rounds reached ({max_rounds})")
        } else {
            format!("Maximale Rundenzahl erreicht ({max_rounds})")
        };
        return NextConversationStep::Synthesize {
            consensus_reached: consensus.reached,
            reason,
        };
    }

    NextConversationStep::Speak {
        round: next_round,
        participant_index: attempts % n,
    }
}

pub fn build_turn_prompt(
    conv: &ConversationSession,
    participant: &ConversationParticipant,
    round: u32,
    elapsed_secs: u64,
    lang: Lang,
) -> String {
    let other_roster: Vec<String> = conv
        .participants
        .iter()
        .map(|p| {
            let role_suffix = if p.role.trim().is_empty() {
                String::new()
            } else {
                format!(" ({})", p.role.trim())
            };
            let me_mark = if p.id == participant.id {
                if lang == Lang::En { " [YOU]" } else { " [DU]" }
            } else {
                ""
            };
            format!("- {}{role_suffix}{me_mark}", p.name)
        })
        .collect();

    let time_hint = match conv.duration_limit_secs {
        Some(limit) => {
            let rem = limit.saturating_sub(elapsed_secs);
            if lang == Lang::En {
                format!(
                    "Round {round}/{} · Time remaining: {}",
                    conv.max_rounds.max(1),
                    format_elapsed(rem)
                )
            } else {
                format!(
                    "Runde {round}/{} · Verbleibende Zeit: {}",
                    conv.max_rounds.max(1),
                    format_elapsed(rem)
                )
            }
        }
        None => {
            if lang == Lang::En {
                format!(
                    "Round {round}/{} · Open duration until consensus",
                    conv.max_rounds.max(1)
                )
            } else {
                format!(
                    "Runde {round}/{} · Offene Dauer bis zur Einigung",
                    conv.max_rounds.max(1)
                )
            }
        }
    };

    let transcript = format_transcript_for_prompt(conv, lang);
    let epoch_start = consensus_epoch_start(conv);
    let epoch_model_turns = conv.turns[epoch_start..]
        .iter()
        .filter(|t| !t.is_moderator() && t.error.is_none())
        .count();
    let has_recent_moderator = epoch_start > 0
        && conv
            .turns
            .get(epoch_start.saturating_sub(1))
            .is_some_and(ConversationTurn::is_moderator);
    let is_opening = conv.turns.is_empty();
    let image_note = conv.latest_image().map_or_default(|img| {
        if lang == Lang::En {
            format!(
                "\nCurrent generated image (v{}) is attached. Visually inspect it carefully, share your honest opinion on what works and what should be improved, and suggest concrete visual adjustments (composition, style, colors, lighting, text, details) if helpful.\n",
                img.version
            )
        } else {
            format!(
                "\nDas aktuell generierte Bild (v{}) ist angehängt. Bewerte es visuell aus deiner Perspektive: Was funktioniert gut, was sollte verbessert werden, und welche konkreten Anpassungen (Komposition, Stil, Farben, Licht, Text, Details) schlägst du vor?\n",
                img.version
            )
        }
    });
    let role_line = if participant.role.trim().is_empty() {
        String::new()
    } else if lang == Lang::En {
        format!("Your perspective / role: {}\n", participant.role.trim())
    } else {
        format!("Deine Perspektive / Rolle: {}\n", participant.role.trim())
    };

    if lang == Lang::En {
        let opening_note = if is_opening {
            "You are opening the discussion. Lay out a sharp, well-structured initial position and end with [[STANCE: PARTIAL]] so the other models can respond before consensus is declared."
        } else if epoch_model_turns == 0 && has_recent_moderator {
            "The moderator just added a new interjection or follow-up. Respond directly to it from your perspective and end with [[STANCE: PARTIAL]] so the other models in the group can weigh in and decide together before a new consensus is declared."
        } else if epoch_model_turns == 0 && epoch_start > 0 {
            "The discussion is continuing for another round. Re-examine open trade-offs or improvements and end with [[STANCE: PARTIAL]] so the group can evaluate them together."
        } else if has_recent_moderator {
            "Respond directly to both the moderator's latest interjection and the other participants' reactions by name, working together as a group toward an updated consensus."
        } else {
            "Respond directly to the other participants by name, refine or challenge specific points, and actively move toward an actionable shared conclusion."
        };
        format!(
            "You are participating in a multi-model AI roundtable discussion in Quorum.\n\
             Your name: {name}\n\
             {role_line}\
             Status: {time_hint}\n\
             Discussion style: {style_dir}\n\n\
             Participants:\n{roster}\n\n\
             Topic:\n{topic}\n\n\
             {image_note}\
             Transcript so far:\n{transcript}\n\n\
             Guidelines:\n\
             - Keep your contribution focused and substantive (about 120-260 words, clear Markdown).\n\
             - {opening_note}\n\
             - Do not write the final report yet — stay in the live discussion.\n\
             - End your message with ONE stance tag on its own final line:\n\
               [[STANCE: AGREE]] if you agree with the emerging shared solution,\n\
               [[STANCE: PARTIAL]] if you mostly agree but still see open details/trade-offs,\n\
               [[STANCE: DISAGREE]] if you maintain a clear counter-position.\n\
             - Only if you believe the group has reached a solid shared conclusion ready for the final Markdown document, add [[CONSENSUS_READY]] on the last line.",
            name = participant.name,
            style_dir = conv.style.prompt_directive(lang),
            roster = other_roster.join("\n"),
            topic = conv.topic.trim(),
        )
    } else {
        let opening_note = if is_opening {
            "Du eröffnest die Diskussion. Formuliere eine klare, strukturierte Ausgangsposition und beende deinen Beitrag mit [[STANCE: PARTIAL]], damit die anderen Modelle erst reagieren können."
        } else if epoch_model_turns == 0 && has_recent_moderator {
            "Der Moderator hat gerade einen neuen Einwurf bzw. eine Rückfrage eingebracht. Geh gezielt darauf ein, teile deine Einschätzung und beende diesen ersten Reaktions-Beitrag mit [[STANCE: PARTIAL]], damit die anderen Modelle der Gruppe zuerst darauf antworten und gemeinsam entscheiden können."
        } else if epoch_model_turns == 0 && epoch_start > 0 {
            "Die Diskussion wird fortgesetzt. Prüfe offene Punkte oder mögliche Verbesserungen und beende diesen Beitrag mit [[STANCE: PARTIAL]], damit die Gruppe gemeinsam darauf reagieren kann."
        } else if has_recent_moderator {
            "Geh gezielt sowohl auf den neuesten Einwurf des Moderators als auch namentlich auf die Reaktionen der anderen Teilnehmer ein und arbeitet gemeinsam in der Gruppe auf eine aktualisierte Einigung hin."
        } else {
            "Geh gezielt und namentlich auf die bisherigen Beiträge ein, schärfe oder hinterfrage konkrete Punkte und arbeite aktiv auf eine tragfähige gemeinsame Lösung hin."
        };
        format!(
            "Du nimmst an einer Multi-Modell-KI-Diskussionsrunde in Quorum teil.\n\
             Dein Name: {name}\n\
             {role_line}\
             Stand: {time_hint}\n\
             Diskussionsstil: {style_dir}\n\n\
             Teilnehmer:\n{roster}\n\n\
             Thema:\n{topic}\n\n\
             {image_note}\
             Bisheriger Diskussionsverlauf:\n{transcript}\n\n\
             Regeln für deinen Beitrag:\n\
             - Antworte fokussiert und gehaltvoll (ca. 120–260 Wörter, klares Markdown).\n\
             - {opening_note}\n\
             - Schreibe noch nicht das Abschlussdokument – bleib im lebendigen Dialog.\n\
             - Beende deine Antwort zwingend mit EINEM Status-Tag in der letzten Zeile:\n\
               [[STANCE: AGREE]] wenn du dem sich abzeichnenden gemeinsamen Ergebnis zustimmst,\n\
               [[STANCE: PARTIAL]] wenn du teilweise zustimmst, aber noch offene Punkte siehst,\n\
               [[STANCE: DISAGREE]] wenn du eine klare Gegenposition vertrittst.\n\
             - Nur wenn die Gruppe deiner Meinung nach reif für das gemeinsame Markdown-Ergebnis ist, ergänze zusätzlich [[CONSENSUS_READY]] in der letzten Zeile.",
            name = participant.name,
            style_dir = conv.style.prompt_directive(lang),
            roster = other_roster.join("\n"),
            topic = conv.topic.trim(),
        )
    }
}

pub fn parse_image_prompt_response(raw: &str) -> (String, String) {
    let mut reason = String::new();
    let mut kept_lines: Vec<String> = Vec::new();
    for line in raw.lines() {
        let trimmed = line.trim();
        if let Some(open) = trimmed.find("[[")
            && let Some(close_rel) = trimmed[open + 2..].find("]]")
        {
            let inside = trimmed[open + 2..open + 2 + close_rel].trim();
            let upper = inside.to_ascii_uppercase();
            if upper.starts_with("IMAGE_REASON:") || upper.starts_with("REASON:") {
                let colon = inside.find(':').unwrap_or(0);
                let val = inside[colon + 1..].trim();
                if !val.is_empty() {
                    reason = val.to_owned();
                }
                let before = trimmed[..open].trim();
                let after = trimmed[open + 2 + close_rel + 2..].trim();
                let rest = format!("{before} {after}").trim().to_owned();
                if !rest.is_empty() {
                    kept_lines.push(rest);
                }
                continue;
            }
        }
        kept_lines.push(line.to_owned());
    }
    let prompt = kept_lines
        .join("\n")
        .trim()
        .trim_matches('`')
        .trim()
        .to_owned();
    (prompt, reason)
}

pub fn build_image_prompt_synthesis_prompt(
    conv: &ConversationSession,
    previous_image: Option<&ConversationImage>,
    lang: Lang,
) -> String {
    let transcript = format_transcript_for_prompt(conv, lang);
    let prev_block = if let Some(prev) = previous_image {
        if lang == Lang::En {
            format!(
                "\nPrevious image version (v{}) prompt:\n{}\n\
                 Task: ADJUST and refine the image based on the latest model opinions, critiques, and moderator feedback in the transcript. Keep what the models praised and fix what they criticized.\n",
                prev.version,
                prev.prompt.trim()
            )
        } else {
            format!(
                "\nPrompt der vorherigen Bildversion (v{}):\n{}\n\
                 Aufgabe: PASSE das Bild gezielt anhand der neuesten Modell-Meinungen, Kritikpunkte und Moderator-Wünsche aus dem Verlauf an. Behalte, was gelobt wurde, und verbessere konkret, was kritisiert wurde.\n",
                prev.version,
                prev.prompt.trim()
            )
        }
    } else if lang == Lang::En {
        "\nTask: Create the initial image generation prompt that reflects the group's discussion, shared aesthetic direction, and concrete details.\n".to_owned()
    } else {
        "\nAufgabe: Erstelle den initialen Bildgenerierungs-Prompt, der die Diskussion der Modelle, die gemeinsame Stilrichtung und alle wichtigen Details vereint.\n".to_owned()
    };

    if lang == Lang::En {
        format!(
            "You are a visual prompt director for a multi-model AI discussion in Quorum.\n\
             Topic: {topic}\n\
             {prev_block}\n\
             Discussion Transcript:\n{transcript}\n\n\
             Output format:\n\
             1. On the FIRST line, write `[[IMAGE_REASON: <short 1-sentence summary of what this image shows or what was adjusted based on the models' opinions>]]`\n\
             2. Starting on the next line, output ONLY the final, rich, concrete image generation prompt in English (subject, composition, style, lighting, colors, mood, details, and exact text in quotes if requested).\n\
             3. Do NOT output code fences, bullet commentary, or `[[STANCE:...]]` tags.",
            topic = conv.topic.trim(),
        )
    } else {
        format!(
            "Du bist der visuelle Prompt-Regisseur einer Multi-Modell-KI-Diskussion in Quorum.\n\
             Thema: {topic}\n\
             {prev_block}\n\
             Diskussionsverlauf:\n{transcript}\n\n\
             Ausgabeformat:\n\
             1. Schreibe in der ERSTEN Zeile: `[[IMAGE_REASON: <kurzer 1-Satz-Überblick auf Deutsch, was das Bild zeigt bzw. welche Anpassungen aus den Modell-Meinungen übernommen wurden>]]`\n\
             2. Gib ab der nächsten Zeile AUSSCHLIESSLICH den fertigen, detailreichen Bildgenerierungs-Prompt auf Englisch aus (Motiv, Komposition, Stil, Licht, Farben, Stimmung, Details sowie exakte Beschriftungen in Anführungszeichen falls gewünscht).\n\
             3. Keine Code-Fences, keine Erklärtexte und keine `[[STANCE:...]]`-Tags.",
            topic = conv.topic.trim(),
        )
    }
}

pub fn build_synthesis_prompt(
    conv: &ConversationSession,
    consensus_reached: bool,
    reason: &str,
    lang: Lang,
) -> String {
    let roster: Vec<String> = conv
        .participants
        .iter()
        .map(|p| {
            let role = if p.role.trim().is_empty() {
                String::new()
            } else {
                format!(" – {}", p.role.trim())
            };
            format!("- {} ({}{role})", p.name, provider_meta(&p.provider).name)
        })
        .collect();
    let transcript = format_transcript_for_prompt(conv, lang);
    let outcome = if consensus_reached {
        if lang == Lang::En {
            "Full consensus was reached"
        } else {
            "Vollständige Einigung erreicht"
        }
    } else if lang == Lang::En {
        "Synthesized at discussion boundary (highlight both consensus points and remaining minority views)"
    } else {
        "Zusammenfassung am Diskussionsende (Konsenspunkte und eventuelle Minderheitspositionen transparent ausweisen)"
    };

    if lang == Lang::En {
        format!(
            "You are the synthesis editor for a completed multi-model AI discussion in Quorum.\n\
             Write the definitive, visually rich Markdown result document based strictly on the discussion below.\n\n\
             Topic: {topic}\n\
             Outcome: {outcome} ({reason})\n\
             Participants:\n{roster}\n\n\
             Full Discussion Transcript:\n{transcript}\n\n\
             Formatting requirements (use these rich Markdown features naturally where they add clarity):\n\
             1. Start with a concise `# Title` reflecting the decision/topic.\n\
             2. Immediately follow with a `> [!SUMMARY]` callout capturing the core verdict in 2-4 crisp sentences, highlighting key terms with `==important term==`.\n\
             3. Organize into clean `##` sections: Shared Recommendation, Comparison & Trade-offs (use a GFM Markdown table with column alignments like `:---|:---:|---:`), Concrete Action Plan (use `- [ ]` task checklists), and Risks / Open Questions.\n\
             4. Use `> [!PRO]`, `> [!CON]`, `> [!TIP]`, `> [!IMPORTANT]`, or `> [!WARNING]` callouts to spotlight decisive arguments and caveats.\n\
             5. Put optional deep-dives, technical details, or dissenting nuances inside collapsible `<details><summary>Title</summary>...</details>` blocks.\n\
             6. Include code blocks or ASCII/structured snippets if relevant to the topic, and add short footnotes (`[^1]` + `[^1]: ...`) attributing key insights to participating models/rounds.\n\
             7. If the moderator introduced follow-up questions or new constraints later in the transcript, make sure the document reflects the group's latest updated consensus on them.\n\
             8. Do NOT output any `[[STANCE:...]]` or `[[CONSENSUS_READY]]` tags. Output pure Markdown only.",
            topic = conv.topic.trim(),
            roster = roster.join("\n"),
        )
    } else {
        format!(
            "Du bist der Abschluss-Redakteur einer Multi-Modell-KI-Diskussion in Quorum.\n\
             Erstelle das finale, anschauliche und reich strukturierte Markdown-Ergebnisdokument auf Basis der folgenden Diskussion.\n\n\
             Thema: {topic}\n\
             Status: {outcome} ({reason})\n\
             Teilnehmende Modelle:\n{roster}\n\n\
             Vollständiger Diskussionsverlauf:\n{transcript}\n\n\
             Formatierungs-Vorgaben (nutze diese Markdown-Features sinnvoll und übersichtlich):\n\
             1. Beginne mit einer prägnanten `# Überschrift` zum Ergebnis.\n\
             2. Direkt darunter ein `> [!SUMMARY]` Callout mit dem Kern-Fazit in 2–4 klaren Sätzen und `==Kernaussagen==` hervorgehoben.\n\
             3. Gliedere mit klaren `##`-Abschnitten: Gemeinsame Empfehlung, Vergleich & Abwägung (als GFM-Tabelle mit Spaltenausrichtung wie `:---|:---:|---:`), Konkreter Umsetzungsplan (als Checkliste mit `- [ ]`), sowie Risiken & offene Punkte.\n\
             4. Nutze passende Callouts (`> [!PRO]`, `> [!CON]`, `> [!TIP]`, `> [!IMPORTANT]`, `> [!WARNING]`) für zentrale Argumente, Vorteile und Warnungen.\n\
             5. Lagere vertiefende Details, technische Beispiele oder Minderheitsmeinungen in aufklappbare `<details><summary>Titel</summary>...</details>`-Blöcke aus.\n\
             6. Nutze Codeblöcke falls thematisch passend sowie kurze Fußnoten (`[^1]` + `[^1]: ...`), um wichtige Impulse den Modellen/Runden zuzuordnen.\n\
             7. Falls der Moderator im Verlauf Einwürfe, Rückfragen oder neue Rahmenbedingungen eingebracht hat, bilde den neuesten gemeinsamen Gruppen-Konsens dazu vollständig im Ergebnis ab.\n\
             8. Gib KEINE `[[STANCE:...]]`- oder `[[CONSENSUS_READY]]`-Tags aus – ausschließlich das fertige Markdown-Dokument auf Deutsch.",
            topic = conv.topic.trim(),
            roster = roster.join("\n"),
        )
    }
}

fn format_transcript_for_prompt(conv: &ConversationSession, lang: Lang) -> String {
    if conv.turns.is_empty() {
        return if lang == Lang::En {
            "(No contributions yet.)".to_owned()
        } else {
            "(Noch keine Beiträge.)".to_owned()
        };
    }

    let mut entries: Vec<String> = Vec::with_capacity(conv.turns.len());
    for turn in &conv.turns {
        if turn.error.is_some() || turn.text.trim().is_empty() {
            continue;
        }
        let header = if turn.is_moderator() {
            if lang == Lang::En {
                "[Moderator / User]".to_owned()
            } else {
                "[Moderator / Nutzer]".to_owned()
            }
        } else {
            let role_part = if turn.speaker_role.trim().is_empty() {
                String::new()
            } else {
                format!(" · {}", turn.speaker_role.trim())
            };
            format!(
                "[R{} · {}{} · {}]",
                turn.round.max(1),
                turn.speaker_name,
                role_part,
                turn.stance.label(lang)
            )
        };
        entries.push(format!("{header}\n{}", turn.text.trim()));
    }

    let joined = entries.join("\n\n---\n\n");
    if joined.len() <= MAX_TRANSCRIPT_PROMPT_CHARS {
        return joined;
    }

    // Keep the opening context and the newest turns when long discussions exceed prompt budget.
    let mut kept_tail: Vec<String> = Vec::new();
    let mut used = 0usize;
    let tail_budget = MAX_TRANSCRIPT_PROMPT_CHARS.saturating_sub(2400);
    for entry in entries.iter().rev() {
        if used + entry.len() > tail_budget && !kept_tail.is_empty() {
            break;
        }
        used += entry.len() + 7;
        kept_tail.push(entry.clone());
    }
    kept_tail.reverse();
    let notice = if lang == Lang::En {
        "[... earlier turns shortened for context budget ...]\n\n"
    } else {
        "[... frühere Beiträge wegen Kontext-Budget gekürzt ...]\n\n"
    };
    format!("{notice}{}", kept_tail.join("\n\n---\n\n"))
}

pub fn default_participants(
    statuses: &HashMap<String, ProviderStatus>,
    settings: &Settings,
    lang: Lang,
) -> Vec<ConversationParticipant> {
    let enabled: Vec<String> =
        enabled_providers(&settings.provider_order, &settings.disabled_providers)
            .into_iter()
            .map(ToOwned::to_owned)
            .collect();
    let mut installed: Vec<String> = enabled
        .iter()
        .filter(|prov| {
            statuses
                .get(prov.as_str())
                .is_some_and(|st| st.installed && !st.models.is_empty())
                || statuses.get(prov.as_str()).is_some_and(|st| st.installed)
        })
        .cloned()
        .collect();
    if installed.is_empty() {
        installed = enabled;
    }

    let mut chosen: Vec<(String, String, String)> = Vec::new();
    let mut seen_pairs: HashSet<(String, String)> = HashSet::new();

    for prov in &installed {
        if chosen.len() >= 3 {
            break;
        }
        let custom = settings.custom_models.get(prov).map(Vec::as_slice);
        let model = default_visible_model(
            prov,
            statuses,
            custom,
            &settings.hidden_models,
            settings.show_older_models.unwrap_or(false),
        )
        .unwrap_or_default();
        if model.is_empty() {
            continue;
        }
        let models = all_models_for_provider(prov, statuses, custom);
        let label = models
            .iter()
            .find(|m| m.id == model)
            .map_or_else(|| model.clone(), model_display_label);
        if seen_pairs.insert((prov.clone(), model.clone())) {
            chosen.push((prov.clone(), model, label));
        }
    }

    // Ensure at least two participants even when only a single provider is installed.
    if chosen.len() < MIN_PARTICIPANTS
        && let Some(first_prov) = installed.first()
    {
        let custom = settings.custom_models.get(first_prov).map(Vec::as_slice);
        let candidates = all_models_for_provider(first_prov, statuses, custom);
        for info in candidates {
            if chosen.len() >= MIN_PARTICIPANTS {
                break;
            }
            if info.image.unwrap_or(false)
                || is_model_hidden(first_prov, &info.id, &settings.hidden_models)
            {
                continue;
            }
            if seen_pairs.insert((first_prov.clone(), info.id.clone())) {
                chosen.push((
                    first_prov.clone(),
                    info.id.clone(),
                    model_display_label(&info),
                ));
            }
        }
        if chosen.len() < MIN_PARTICIPANTS
            && let Some((prov, model, label)) = chosen.first().cloned()
        {
            chosen.push((prov, model, label));
        }
    }

    if chosen.is_empty() {
        chosen.push((
            "claude".to_owned(),
            "claude-sonnet-5-5".to_owned(),
            "Claude Sonnet 5.5".to_owned(),
        ));
        chosen.push((
            "codex".to_owned(),
            "gpt-5.4".to_owned(),
            "GPT-5.4".to_owned(),
        ));
    }

    let default_roles: &[(&str, &str)] = &[
        ("Architekt", "Architect"),
        ("Kritiker", "Critic"),
        ("Pragmatiker", "Pragmatist"),
    ];
    chosen
        .into_iter()
        .enumerate()
        .map(|(idx, (provider, model, label))| {
            let (de_role, en_role) = default_roles
                .get(idx)
                .copied()
                .unwrap_or(("Experte", "Expert"));
            let role = if lang == Lang::En { en_role } else { de_role }.to_owned();
            ConversationParticipant {
                id: Uuid::new_v4().to_string(),
                name: label,
                provider,
                model,
                effort: None,
                role,
                color_hex: PARTICIPANT_PALETTE[idx % PARTICIPANT_PALETTE.len()],
            }
        })
        .collect()
}

pub fn next_participant_color(participants: &[ConversationParticipant]) -> u32 {
    for &swatch in PARTICIPANT_PALETTE {
        if !participants.iter().any(|p| p.color_hex == swatch) {
            return swatch;
        }
    }
    PARTICIPANT_PALETTE[participants.len() % PARTICIPANT_PALETTE.len()]
}

pub fn conversation_title_from_topic(topic: &str, lang: Lang) -> String {
    let flat = topic.split_whitespace().collect::<Vec<_>>().join(" ");
    if flat.is_empty() {
        return if lang == Lang::En {
            "New Discussion".to_owned()
        } else {
            "Neue Diskussion".to_owned()
        };
    }
    let clipped: String = flat.chars().take(54).collect();
    if flat.chars().count() > 54 {
        format!("{clipped}…")
    } else {
        clipped
    }
}

pub fn format_elapsed(secs: u64) -> String {
    let mins = secs / 60;
    let rem = secs % 60;
    format!("{mins:02}:{rem:02}")
}

pub fn slugify_filename(title: &str) -> String {
    let mut out = String::with_capacity(title.len().min(48));
    let mut prev_dash = false;
    for ch in title.chars() {
        let mapped = match ch {
            'ä' | 'Ä' => "ae",
            'ö' | 'Ö' => "oe",
            'ü' | 'Ü' => "ue",
            'ß' => "ss",
            c if c.is_ascii_alphanumeric() => {
                let lower = c.to_ascii_lowercase();
                out.push(lower);
                prev_dash = false;
                if out.len() >= 44 {
                    break;
                }
                continue;
            }
            _ => {
                if !prev_dash && !out.is_empty() {
                    out.push('-');
                    prev_dash = true;
                }
                continue;
            }
        };
        out.push_str(mapped);
        prev_dash = false;
        if out.len() >= 44 {
            break;
        }
    }
    let trimmed = out.trim_matches('-');
    if trimmed.is_empty() {
        "diskussion-ergebnis".to_owned()
    } else {
        trimmed.to_owned()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_conv() -> ConversationSession {
        ConversationSession {
            id: "conv-1".to_owned(),
            title: "Datenbank-Wahl".to_owned(),
            topic: "SQLite vs Postgres für lokale Desktop-App".to_owned(),
            participants: vec![
                ConversationParticipant {
                    id: "p1".to_owned(),
                    name: "Claude Sonnet".to_owned(),
                    provider: "claude".to_owned(),
                    model: "claude-sonnet-5-5".to_owned(),
                    role: "Architekt".to_owned(),
                    color_hex: PARTICIPANT_PALETTE[0],
                    effort: None,
                },
                ConversationParticipant {
                    id: "p2".to_owned(),
                    name: "GPT-5.4".to_owned(),
                    provider: "codex".to_owned(),
                    model: "gpt-5.4".to_owned(),
                    role: "Kritiker".to_owned(),
                    color_hex: PARTICIPANT_PALETTE[1],
                    effort: None,
                },
            ],
            duration_preset: DurationPreset::Standard,
            duration_limit_secs: Some(300),
            max_rounds: 4,
            early_consensus: true,
            ..Default::default()
        }
    }

    #[test]
    fn parses_and_strips_stance_and_consensus_markers() {
        let raw = "SQLite im WAL-Modus ist ideal.\n\n[[STANCE: AGREE]]\n[[CONSENSUS_READY]]";
        let parsed = parse_turn_response(raw);
        assert_eq!(parsed.clean_text, "SQLite im WAL-Modus ist ideal.");
        assert_eq!(parsed.stance, ParticipantStance::Agree);
        assert!(parsed.consensus_ready);

        let streaming = "Zwischenstand [[STANCE: PART";
        assert_eq!(strip_live_markers(streaming), "Zwischenstand");
    }

    #[test]
    fn evaluates_consensus_and_respects_early_stop_and_duration() {
        let mut conv = sample_conv();
        assert_eq!(
            next_conversation_step(&conv, 0, Lang::De),
            NextConversationStep::Speak {
                round: 1,
                participant_index: 0,
            }
        );

        conv.turns.push(ConversationTurn {
            id: "t1".to_owned(),
            round: 1,
            participant_id: Some("p1".to_owned()),
            speaker_name: "Claude Sonnet".to_owned(),
            text: "Vorschlag: SQLite".to_owned(),
            stance: ParticipantStance::Partial,
            ..Default::default()
        });
        assert!(!evaluate_consensus(&conv).reached);

        conv.turns.push(ConversationTurn {
            id: "t2".to_owned(),
            round: 1,
            participant_id: Some("p2".to_owned()),
            speaker_name: "GPT-5.4".to_owned(),
            text: "Einverstanden mit WAL + Backup".to_owned(),
            stance: ParticipantStance::Agree,
            consensus_ready: true,
            ..Default::default()
        });
        // P1 was still PARTIAL -> Round 2 starts for P1 to confirm.
        assert_eq!(
            next_conversation_step(&conv, 45, Lang::De),
            NextConversationStep::Speak {
                round: 2,
                participant_index: 0,
            }
        );

        // If time limit expires after >= 2 turns, synthesize automatically.
        assert!(matches!(
            next_conversation_step(&conv, 305, Lang::De),
            NextConversationStep::Synthesize {
                consensus_reached: false,
                ..
            }
        ));

        // Once P1 confirms Agree in Round 2, early consensus triggers synthesis.
        conv.turns.push(ConversationTurn {
            id: "t3".to_owned(),
            round: 2,
            participant_id: Some("p1".to_owned()),
            speaker_name: "Claude Sonnet".to_owned(),
            text: "Top, WAL + Backup ist der gemeinsame Plan.".to_owned(),
            stance: ParticipantStance::Agree,
            consensus_ready: true,
            ..Default::default()
        });
        conv.turns.push(ConversationTurn {
            id: "t4".to_owned(),
            round: 2,
            participant_id: Some("p2".to_owned()),
            speaker_name: "GPT-5.4".to_owned(),
            text: "Perfekt.".to_owned(),
            stance: ParticipantStance::Agree,
            consensus_ready: true,
            ..Default::default()
        });
        let snap = evaluate_consensus(&conv);
        assert!(snap.reached);
        assert_eq!(snap.consensus_pct, 100);
        assert!(matches!(
            next_conversation_step(&conv, 90, Lang::De),
            NextConversationStep::Synthesize {
                consensus_reached: true,
                ..
            }
        ));
    }

    #[test]
    fn builds_prompts_and_filename_slugs() {
        let conv = sample_conv();
        let prompt = build_turn_prompt(&conv, &conv.participants[0], 1, 0, Lang::De);
        assert!(prompt.contains("SQLite vs Postgres"));
        assert!(prompt.contains("[[STANCE: AGREE]]"));

        let synth = build_synthesis_prompt(&conv, true, "Einigung nach Runde 2", Lang::De);
        assert!(synth.contains("> [!SUMMARY]"));
        assert!(synth.contains("<details>"));

        assert_eq!(
            slugify_filename("Überblick: Rust & GPUI!"),
            "ueberblick-rust-gpui"
        );
        assert_eq!(format_elapsed(125), "02:05");
    }

    #[test]
    fn moderator_interjection_resets_consensus_and_requires_full_group_response() {
        let mut conv = sample_conv();
        // Initial discussion reaches 100% consensus after 2 rounds.
        for (idx, (pid, name, round)) in [
            ("p1", "Claude Sonnet", 1),
            ("p2", "GPT-5.4", 1),
            ("p1", "Claude Sonnet", 2),
            ("p2", "GPT-5.4", 2),
        ]
        .into_iter()
        .enumerate()
        {
            conv.turns.push(ConversationTurn {
                id: format!("t-{idx}"),
                round,
                participant_id: Some(pid.to_owned()),
                speaker_name: name.to_owned(),
                text: "Einverstanden.".to_owned(),
                stance: ParticipantStance::Agree,
                consensus_ready: true,
                ..Default::default()
            });
        }
        assert!(evaluate_consensus(&conv).reached);

        // Moderator adds a follow-up question after completion (even with expired timer & round cap).
        conv.max_rounds = 2;
        conv.turns.push(ConversationTurn {
            id: "mod-1".to_owned(),
            round: 2,
            participant_id: None,
            speaker_name: "Moderator (Du)".to_owned(),
            text: "Was ist mit Offline-Synchronisation?".to_owned(),
            ..Default::default()
        });

        let after_mod = evaluate_consensus(&conv);
        assert!(!after_mod.reached);
        assert_eq!(after_mod.participants_spoken, 0);
        assert_eq!(after_mod.consensus_pct, 0);

        // Must NOT jump straight to synthesis (Architekt only): participant 0 speaks first.
        assert_eq!(
            next_conversation_step(&conv, 360, Lang::De),
            NextConversationStep::Speak {
                round: 3,
                participant_index: 0,
            }
        );

        // First prompt after moderator asks participant to keep consensus open for the group.
        let p0_prompt = build_turn_prompt(&conv, &conv.participants[0], 3, 120, Lang::De);
        assert!(p0_prompt.contains("neuen Einwurf"));
        assert!(p0_prompt.contains("[[STANCE: PARTIAL]]"));

        // Even if participant 0 responds with AGREE + CONSENSUS_READY, participant 1 MUST still speak!
        conv.turns.push(ConversationTurn {
            id: "t-after-0".to_owned(),
            round: 3,
            participant_id: Some("p1".to_owned()),
            speaker_name: "Claude Sonnet".to_owned(),
            text: "CRDTs wären sinnvoll.".to_owned(),
            stance: ParticipantStance::Agree,
            consensus_ready: true,
            ..Default::default()
        });
        assert!(!evaluate_consensus(&conv).reached);
        assert_eq!(
            next_conversation_step(&conv, 360, Lang::De),
            NextConversationStep::Speak {
                round: 3,
                participant_index: 1,
            }
        );

        // Once participant 1 also speaks and agrees, the group consensus is reached again.
        conv.turns.push(ConversationTurn {
            id: "t-after-1".to_owned(),
            round: 3,
            participant_id: Some("p2".to_owned()),
            speaker_name: "GPT-5.4".to_owned(),
            text: "Zustimmung zu CRDT + Sync-Queue.".to_owned(),
            stance: ParticipantStance::Agree,
            consensus_ready: true,
            ..Default::default()
        });
        assert!(evaluate_consensus(&conv).reached);
        assert!(matches!(
            next_conversation_step(&conv, 150, Lang::De),
            NextConversationStep::Synthesize {
                consensus_reached: true,
                ..
            }
        ));
    }

    #[test]
    fn manual_continuation_epoch_reopens_group_discussion() {
        let mut conv = sample_conv();
        conv.turns.push(ConversationTurn {
            id: "t1".to_owned(),
            round: 1,
            participant_id: Some("p1".to_owned()),
            speaker_name: "Claude Sonnet".to_owned(),
            text: "Vorschlag A".to_owned(),
            stance: ParticipantStance::Agree,
            consensus_ready: true,
            ..Default::default()
        });
        conv.turns.push(ConversationTurn {
            id: "t2".to_owned(),
            round: 1,
            participant_id: Some("p2".to_owned()),
            speaker_name: "GPT-5.4".to_owned(),
            text: "Einverstanden".to_owned(),
            stance: ParticipantStance::Agree,
            consensus_ready: true,
            ..Default::default()
        });
        assert!(evaluate_consensus(&conv).reached);

        // Advancing consensus_epoch_turn (e.g. clicking "Weiterdiskutieren") forces a fresh group pass.
        conv.consensus_epoch_turn = conv.turns.len();
        assert!(!evaluate_consensus(&conv).reached);
        assert_eq!(
            next_conversation_step(&conv, 40, Lang::De),
            NextConversationStep::Speak {
                round: 2,
                participant_index: 0,
            }
        );
    }

    #[test]
    fn parses_image_reason_and_prompt() {
        let raw = "[[IMAGE_REASON: Kontrast erhöht und wärmeres Licht ergänzt]]\nA cozy minimalist studio desk, warm sunset light, high contrast";
        let (prompt, reason) = parse_image_prompt_response(raw);
        assert_eq!(reason, "Kontrast erhöht und wärmeres Licht ergänzt");
        assert_eq!(
            prompt,
            "A cozy minimalist studio desk, warm sunset light, high contrast"
        );
    }

    #[test]
    fn image_versioning_and_latest_skip_errors() {
        let mut conv = sample_conv();
        assert_eq!(conv.next_image_version(), 1);
        assert!(conv.latest_image().is_none());

        conv.images.push(ConversationImage {
            id: "i1".to_owned(),
            version: 1,
            path: "/tmp/v1.png".to_owned(),
            prompt: "initial prompt".to_owned(),
            ..Default::default()
        });
        conv.images.push(ConversationImage {
            id: "i2".to_owned(),
            version: 2,
            path: String::new(),
            error: Some("engine error".to_owned()),
            ..Default::default()
        });

        assert_eq!(conv.next_image_version(), 3);
        assert_eq!(conv.latest_image().map(|i| i.version), Some(1));
        let refine_prompt =
            build_image_prompt_synthesis_prompt(&conv, conv.latest_image(), Lang::De);
        assert!(refine_prompt.contains("v1"));
        assert!(refine_prompt.contains("initial prompt"));
    }
}
