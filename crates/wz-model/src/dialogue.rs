//! MapleStory NPC and Quest dialogue script parser, AST representation, and state machine simulator.
//!
//! Handles MapleStory rich text formatting tags (`#b`, `#r`, `#d`, `#g`, `#k`, `#e`, `#n`),
//! dynamic entity tags (`#h 0#`, `#m`, `#o`, `#t`, `#c`, `#i`), and interactive branch tags
//! (`#L<id># ... #l`), operating 100% headless across CLI, server, and WebAssembly targets.

use std::collections::{HashMap, HashSet};

/// Maximum allowed nesting or page navigation depth to prevent DoS recursion.
pub const MAX_DIALOGUE_DEPTH: usize = 32;

/// Maximum number of choices allowed per page to prevent unbounded allocation.
pub const MAX_CHOICES_PER_PAGE: usize = 64;

/// Text visual styling parameters.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct TextStyle {
    /// Text color in RGB format [R, G, B].
    pub color_rgb: [u8; 3],
    /// Whether text is styled bold.
    pub bold: bool,
}

impl Default for TextStyle {
    fn default() -> Self {
        Self {
            color_rgb: [240, 240, 240], // Light default text
            bold: false,
        }
    }
}

/// Rich text segment or dynamic entity placeholder within dialogue.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ScriptSegment {
    /// Formatted plaintext segment.
    Text { text: String, style: TextStyle },
    /// Inline representative item icon.
    ItemIcon { item_id: u32 },
    /// Player character nickname placeholder (`#h 0#`).
    PlayerName,
    /// Localized map name placeholder (`#m <map_id>#`).
    MapName { map_id: u32 },
    /// Localized monster name placeholder (`#o <mob_id>#`).
    MobName { mob_id: u32 },
    /// Localized item name placeholder (`#t <item_id>#`).
    ItemName { item_id: u32 },
    /// Inventory item quantity placeholder (`#c <item_id>#`).
    ItemCount { item_id: u32 },
}

/// Prerequisites required to activate or view a choice branch.
#[derive(Debug, Clone, PartialEq, Eq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub enum ScriptCondition {
    /// Minimum required player level.
    MinLevel(u32),
    /// Maximum permitted player level.
    MaxLevel(u32),
    /// Required item count in inventory (itemId, count).
    RequiredItem { item_id: u32, count: u32 },
    /// Permitted Job Category or ID.
    JobCategory(u32),
    /// Prerequisite completed quest ID.
    CompletedQuest(u32),
}

/// Interactive choice branch within a dialogue page (`#L<id># ... #l`).
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DialogueChoice {
    /// Selection ID passed back to the script engine.
    pub id: i32,
    /// Extracted plain text label for button display.
    pub label: String,
    /// Rich formatted segments representing choice contents.
    pub segments: Vec<ScriptSegment>,
    /// Target page index if explicit page routing is configured.
    pub target_page: Option<usize>,
    /// Optional prerequisite condition required to pick this choice.
    pub condition: Option<ScriptCondition>,
}

/// A single display page or turn in an NPC conversation.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DialoguePage {
    /// Zero-based page sequence index.
    pub page_index: usize,
    /// Optional NPC ID speaking on this page.
    pub speaker_npc_id: Option<u32>,
    /// Rich formatted message body segments.
    pub segments: Vec<ScriptSegment>,
    /// Clickable interactive menu or branch choices.
    pub choices: Vec<DialogueChoice>,
}

/// Complete parsed NPC / Quest dialogue script AST.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DialogueScript {
    /// Unique script or quest identifier.
    pub id: String,
    /// Ordered sequence of dialogue conversation pages.
    pub pages: Vec<DialoguePage>,
}

impl DialogueScript {
    /// Create a new empty dialogue script with the given identifier.
    pub fn new(id: impl Into<String>) -> Self {
        Self {
            id: id.into(),
            pages: Vec::new(),
        }
    }

    /// Parse a single raw MapleStory script string into a single-page `DialogueScript`.
    pub fn parse_raw(raw: &str) -> Self {
        let mut script = Self::new("script");
        let page = parse_page_internal(0, raw, None);
        script.pages.push(page);
        script
    }

    /// Parse a multi-page dialogue sequence (e.g. from `Quest.wz/Say.img`).
    pub fn parse_multipage(pages_raw: &[&str], speaker_npc_id: Option<u32>) -> Self {
        let mut script = Self::new("multipage_script");
        for (idx, &raw) in pages_raw.iter().enumerate() {
            let page = parse_page_internal(idx, raw, speaker_npc_id);
            script.pages.push(page);
        }
        script
    }

    /// Check if the script's explicit page links contain circular loops.
    ///
    /// Returns `true` if free of cycles (acyclic DAG), or `false` if a circular cycle is detected.
    pub fn validate_cycle_free(&self) -> bool {
        let page_count = self.pages.len();
        if page_count <= 1 {
            return true;
        }

        // Build adjacency graph from target_page links
        let mut visited = vec![false; page_count];
        let mut rec_stack = vec![false; page_count];

        for i in 0..page_count {
            if !visited[i] && self.has_cycle_util(i, &mut visited, &mut rec_stack) {
                return false;
            }
        }

        true
    }

    fn has_cycle_util(&self, v: usize, visited: &mut [bool], rec_stack: &mut [bool]) -> bool {
        visited[v] = true;
        rec_stack[v] = true;

        if let Some(page) = self.pages.get(v) {
            for choice in &page.choices {
                if let Some(target) = choice.target_page {
                    if target < visited.len() {
                        if !visited[target] && self.has_cycle_util(target, visited, rec_stack) {
                            return true;
                        } else if rec_stack[target] {
                            return true;
                        }
                    }
                }
            }
        }

        rec_stack[v] = false;
        false
    }
}

/// Parse a single dialogue string into a structured `DialoguePage`.
fn parse_page_internal(page_idx: usize, raw: &str, speaker_npc_id: Option<u32>) -> DialoguePage {
    let mut current_page = DialoguePage {
        page_index: page_idx,
        speaker_npc_id,
        segments: Vec::new(),
        choices: Vec::new(),
    };

    let mut current_style = TextStyle::default();
    let mut chars = raw.chars().peekable();
    let mut text_buf = String::new();

    while let Some(ch) = chars.next() {
        if ch == '#' {
            // Flush buffered text before processing tag
            if !text_buf.is_empty() {
                current_page.segments.push(ScriptSegment::Text {
                    text: std::mem::take(&mut text_buf),
                    style: current_style.clone(),
                });
            }

            if let Some(tag) = chars.next() {
                match tag {
                    // Color formatting tags
                    'b' => current_style.color_rgb = [80, 140, 255], // Blue
                    'r' => current_style.color_rgb = [255, 80, 80],  // Red
                    'd' => current_style.color_rgb = [180, 100, 255], // Purple
                    'g' => current_style.color_rgb = [80, 220, 80],  // Green
                    'k' => current_style.color_rgb = [240, 240, 240], // Default white/light
                    // Weight formatting tags
                    'e' => current_style.bold = true,
                    'n' => current_style.bold = false,
                    // Player nickname placeholder: #h 0# or #h#
                    'h' => {
                        let _ = chars.by_ref().take_while(|&c| c != '#').count();
                        current_page.segments.push(ScriptSegment::PlayerName);
                    }
                    // Map name: #m 100000000#
                    'm' => {
                        let id_str: String = chars.by_ref().take_while(|&c| c != '#').collect();
                        if let Ok(id) = id_str.trim().parse::<u32>() {
                            current_page
                                .segments
                                .push(ScriptSegment::MapName { map_id: id });
                        }
                    }
                    // Mob name: #o 100100#
                    'o' => {
                        let id_str: String = chars.by_ref().take_while(|&c| c != '#').collect();
                        if let Ok(id) = id_str.trim().parse::<u32>() {
                            current_page
                                .segments
                                .push(ScriptSegment::MobName { mob_id: id });
                        }
                    }
                    // Item name: #t 1002000#
                    't' => {
                        let id_str: String = chars.by_ref().take_while(|&c| c != '#').collect();
                        if let Ok(id) = id_str.trim().parse::<u32>() {
                            current_page
                                .segments
                                .push(ScriptSegment::ItemName { item_id: id });
                        }
                    }
                    // Item count: #c 1002000#
                    'c' => {
                        let id_str: String = chars.by_ref().take_while(|&c| c != '#').collect();
                        if let Ok(id) = id_str.trim().parse::<u32>() {
                            current_page
                                .segments
                                .push(ScriptSegment::ItemCount { item_id: id });
                        }
                    }
                    // Item icon: #i 1002000#
                    'i' => {
                        let id_str: String = chars.by_ref().take_while(|&c| c != '#').collect();
                        if let Ok(id) = id_str.trim().parse::<u32>() {
                            current_page
                                .segments
                                .push(ScriptSegment::ItemIcon { item_id: id });
                        }
                    }
                    // Interactive choice branch start: #L<id># ... #l
                    'L' => {
                        if current_page.choices.len() >= MAX_CHOICES_PER_PAGE {
                            // Enforce upper bound on choices to avoid DoS allocation
                            continue;
                        }

                        let id_str: String = chars.by_ref().take_while(|&c| c != '#').collect();
                        let sel_id = id_str.trim().parse::<i32>().unwrap_or(0);

                        // Collect choice inner content until closing #l
                        let mut choice_raw = String::new();
                        while let Some(c) = chars.next() {
                            if c == '#' {
                                if chars.peek() == Some(&'l') {
                                    chars.next(); // consume 'l'
                                    break;
                                }
                                choice_raw.push('#');
                            } else {
                                choice_raw.push(c);
                            }
                        }

                        // Recursively parse choice inner segments
                        let choice_page = parse_page_internal(0, &choice_raw, None);
                        let label: String = choice_page
                            .segments
                            .iter()
                            .filter_map(|s| match s {
                                ScriptSegment::Text { text, .. } => Some(text.as_str()),
                                _ => None,
                            })
                            .collect::<Vec<_>>()
                            .join(" ");

                        current_page.choices.push(DialogueChoice {
                            id: sel_id,
                            label: label.trim().to_string(),
                            segments: choice_page.segments,
                            target_page: None,
                            condition: None,
                        });
                    }
                    _ => {
                        // Unrecognized tag, preserve as literal
                        text_buf.push('#');
                        text_buf.push(tag);
                    }
                }
            }
        } else {
            text_buf.push(ch);
        }
    }

    if !text_buf.is_empty() {
        current_page.segments.push(ScriptSegment::Text {
            text: text_buf,
            style: current_style,
        });
    }

    current_page
}

/// Simulated player context used to evaluate script conditional prerequisites.
#[derive(Debug, Clone, PartialEq, Default)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct PlayerContext {
    /// Character level.
    pub level: u32,
    /// Character Job ID.
    pub job: u32,
    /// Player inventory item counts keyed by Item ID.
    pub items: HashMap<u32, u32>,
    /// Completed quest IDs.
    pub completed_quests: HashSet<u32>,
}

impl PlayerContext {
    /// Create a new mock player context with level and job.
    pub fn new(level: u32, job: u32) -> Self {
        Self {
            level,
            job,
            items: HashMap::new(),
            completed_quests: HashSet::new(),
        }
    }

    /// Check if this player context satisfies a given `ScriptCondition`.
    pub fn meets_condition(&self, condition: &ScriptCondition) -> bool {
        match condition {
            ScriptCondition::MinLevel(min) => self.level >= *min,
            ScriptCondition::MaxLevel(max) => self.level <= *max,
            ScriptCondition::RequiredItem { item_id, count } => {
                self.items.get(item_id).copied().unwrap_or(0) >= *count
            }
            ScriptCondition::JobCategory(cat) => self.job / 100 == *cat || self.job == *cat,
            ScriptCondition::CompletedQuest(qid) => self.completed_quests.contains(qid),
        }
    }
}

/// Active dialogue interaction runtime session.
///
/// Tracks current conversation page, breadcrumb navigation history, and prevents circular loops.
#[derive(Debug, Clone, PartialEq)]
#[cfg_attr(feature = "serde", derive(serde::Serialize, serde::Deserialize))]
pub struct DialogueSession {
    /// Currently displayed page index.
    pub current_page: usize,
    /// Navigation history stack for "Previous" / Back action.
    pub history: Vec<usize>,
    /// Set of visited pages to detect and halt cycle loops.
    pub visited_pages: HashSet<usize>,
}

impl Default for DialogueSession {
    fn default() -> Self {
        Self::new()
    }
}

impl DialogueSession {
    /// Create a new dialogue session starting at page 0.
    pub fn new() -> Self {
        let mut visited = HashSet::new();
        visited.insert(0);
        Self {
            current_page: 0,
            history: Vec::new(),
            visited_pages: visited,
        }
    }

    /// Reset session back to the initial page.
    pub fn reset(&mut self) {
        self.current_page = 0;
        self.history.clear();
        self.visited_pages.clear();
        self.visited_pages.insert(0);
    }

    /// Check if a given choice is selectable under the current player context.
    pub fn can_select_choice(
        &self,
        choice: &DialogueChoice,
        context: Option<&PlayerContext>,
    ) -> bool {
        if let Some(ref cond) = choice.condition {
            if let Some(ctx) = context {
                return ctx.meets_condition(cond);
            }
            // Without context, default to failing condition
            return false;
        }
        true
    }

    /// Select a choice branch by its ID and advance the dialogue state.
    ///
    /// Returns:
    /// - `Ok(Some(next_page))` if navigated to a valid subsequent page.
    /// - `Ok(None)` if dialogue ended or closed.
    /// - `Err(message)` if the choice does not exist, condition unmet, or depth exceeded.
    pub fn select_choice(
        &mut self,
        script: &DialogueScript,
        choice_id: i32,
        context: Option<&PlayerContext>,
    ) -> Result<Option<usize>, String> {
        let curr_page = self.current_page;
        let page = script
            .pages
            .get(curr_page)
            .ok_or_else(|| format!("Invalid current page index: {curr_page}"))?;

        let choice = page
            .choices
            .iter()
            .find(|c| c.id == choice_id)
            .ok_or_else(|| format!("Choice with ID {choice_id} not found on page {curr_page}"))?;

        if !self.can_select_choice(choice, context) {
            return Err(format!(
                "Player does not satisfy conditions for choice {choice_id}"
            ));
        }

        // Enforce maximum dialogue history depth to prevent DoS recursion
        if self.history.len() >= MAX_DIALOGUE_DEPTH {
            return Err("Maximum dialogue navigation depth exceeded (cycle detected)".into());
        }

        let next_page_idx = choice
            .target_page
            .unwrap_or(self.current_page.saturating_add(1));

        if next_page_idx >= script.pages.len() {
            // Dialogue completed/closed
            return Ok(None);
        }

        // Cycle check: If next page was already visited on this active trail
        if self.visited_pages.contains(&next_page_idx) {
            return Err(format!(
                "Circular navigation loop detected: page {next_page_idx} was already visited"
            ));
        }

        self.history.push(self.current_page);
        self.current_page = next_page_idx;
        self.visited_pages.insert(next_page_idx);

        Ok(Some(next_page_idx))
    }

    /// Step back to the previous page in history.
    pub fn go_back(&mut self) -> Option<usize> {
        let prev = self.history.pop()?;
        self.visited_pages.remove(&self.current_page);
        self.current_page = prev;
        Some(prev)
    }
}
