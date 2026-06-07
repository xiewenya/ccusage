use serde::Serialize;
use serde_json::json;

use crate::{total_usage_tokens, CodexTokenUsageEvent, LoadedEntry};

const RAW_SCHEMA_VERSION: u8 = 1;

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
struct RawReport {
    schema_version: u8,
    entries: Vec<RawEntry>,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub(crate) struct RawEntry {
    agent: &'static str,
    pub(crate) timestamp: i64,
    date: Option<String>,
    session_id: String,
    project: Option<String>,
    project_path: Option<String>,
    model: Option<String>,
    input_tokens: u64,
    cached_input_tokens: u64,
    output_tokens: u64,
    reasoning_output_tokens: u64,
    cache_creation_tokens: u64,
    cache_read_tokens: u64,
    total_tokens: u64,
}

pub(crate) fn raw_report_json(
    entries: impl IntoIterator<Item = RawEntry>,
) -> serde_json::Value {
    json!(RawReport {
        schema_version: RAW_SCHEMA_VERSION,
        entries: entries.into_iter().collect(),
    })
}

pub(crate) fn loaded_entry_to_raw(agent: &'static str, entry: &LoadedEntry) -> RawEntry {
    let usage = entry.data.message.usage;
    RawEntry {
        agent,
        timestamp: entry.timestamp.as_millis(),
        date: Some(entry.date.clone()),
        session_id: entry.session_id.to_string(),
        project: non_empty(entry.project.as_ref()),
        project_path: non_empty(entry.project_path.as_ref()),
        model: entry
            .model
            .clone()
            .or_else(|| entry.data.message.model.clone()),
        input_tokens: usage.input_tokens,
        cached_input_tokens: 0,
        output_tokens: usage.output_tokens,
        reasoning_output_tokens: 0,
        cache_creation_tokens: usage.cache_creation_input_tokens,
        cache_read_tokens: usage.cache_read_input_tokens,
        total_tokens: total_usage_tokens(usage) + entry.extra_total_tokens,
    }
}

pub(crate) fn codex_event_to_raw(event: &CodexTokenUsageEvent) -> Option<RawEntry> {
    let timestamp = crate::parse_ts_timestamp(&event.timestamp)?;
    Some(RawEntry {
        agent: "codex",
        timestamp: timestamp.as_millis(),
        date: Some(crate::format_date_tz(timestamp, None)),
        session_id: event.session_id.clone(),
        project: None,
        project_path: None,
        model: event.model.clone(),
        input_tokens: event.input_tokens.saturating_sub(event.cached_input_tokens),
        cached_input_tokens: event.cached_input_tokens,
        output_tokens: event.output_tokens,
        reasoning_output_tokens: event.reasoning_output_tokens,
        cache_creation_tokens: 0,
        cache_read_tokens: event.cached_input_tokens,
        total_tokens: event.total_tokens,
    })
}

fn non_empty(value: &str) -> Option<String> {
    (!value.is_empty() && value != "unknown").then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use std::sync::Arc;

    use serde_json::json;

    use super::*;
    use crate::{TimestampMs, TokenUsageRaw, UsageEntry, UsageMessage};

    fn loaded_entry_fixture() -> LoadedEntry {
        LoadedEntry {
            data: UsageEntry {
                session_id: Some("session-a".to_string()),
                timestamp: "2026-01-02T03:04:05.006Z".to_string(),
                version: None,
                message: UsageMessage {
                    usage: TokenUsageRaw {
                        input_tokens: 100,
                        output_tokens: 50,
                        cache_creation_input_tokens: 20,
                        cache_read_input_tokens: 10,
                        speed: None,
                    },
                    model: Some("claude-sonnet-4-5".to_string()),
                    id: Some("message-a".to_string()),
                },
                cost_usd: Some(0.0123),
                request_id: Some("request-a".to_string()),
                is_api_error_message: None,
                is_sidechain: None,
            },
            timestamp: TimestampMs::from_millis(1_767_323_045_006),
            date: "2026-01-02".to_string(),
            project: Arc::from("tokey"),
            session_id: Arc::from("session-a"),
            project_path: Arc::from("/repo/tokey"),
            cost: 0.0123,
            extra_total_tokens: 5,
            credits: None,
            message_count: None,
            model: None,
            usage_limit_reset_time: None,
            missing_pricing_model: None,
        }
    }

    #[test]
    fn loaded_entries_become_schema_versioned_raw_json() {
        let value = raw_report_json([loaded_entry_to_raw("claude", &loaded_entry_fixture())]);

        assert_eq!(
            value,
            json!({
                "schemaVersion": 1,
                "entries": [{
                    "agent": "claude",
                    "timestamp": 1767323045006_i64,
                    "date": "2026-01-02",
                    "sessionId": "session-a",
                    "project": "tokey",
                    "projectPath": "/repo/tokey",
                    "model": "claude-sonnet-4-5",
                    "inputTokens": 100,
                    "cachedInputTokens": 0,
                    "outputTokens": 50,
                    "reasoningOutputTokens": 0,
                    "cacheCreationTokens": 20,
                    "cacheReadTokens": 10,
                    "totalTokens": 185
                }]
            })
        );
    }

    #[test]
    fn codex_events_use_numeric_timestamps_and_cached_input_fields() {
        let event = CodexTokenUsageEvent {
            session_id: "codex-session".to_string(),
            timestamp: "2026-01-02T03:04:05.006Z".to_string(),
            model: Some("gpt-5.1-codex".to_string()),
            input_tokens: 100,
            cached_input_tokens: 30,
            output_tokens: 50,
            reasoning_output_tokens: 10,
            total_tokens: 160,
            is_fallback_model: false,
        };

        let value = raw_report_json([codex_event_to_raw(&event).expect("valid timestamp")]);

        assert_eq!(
            value["entries"][0],
            json!({
                "agent": "codex",
                "timestamp": 1767323045006_i64,
                "date": "2026-01-02",
                "sessionId": "codex-session",
                "project": null,
                "projectPath": null,
                "model": "gpt-5.1-codex",
                "inputTokens": 70,
                "cachedInputTokens": 30,
                "outputTokens": 50,
                "reasoningOutputTokens": 10,
                "cacheCreationTokens": 0,
                "cacheReadTokens": 30,
                "totalTokens": 160
            })
        );
    }
}
