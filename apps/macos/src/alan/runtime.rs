//! One in-process Alan turn with no native mounts, tools, or persistent rollout.
//! Connection resolution is delegated to Alan. The app never reads a credential.
use alan_os_host::embed::{
    EmbedEvent, EmbeddedAlan, EmbeddedConfig, HookDecision, LlmSource, SystemPromptMode,
    ToolPolicyHook, UiInputStatus,
};
use serde_json::Value;
use std::time::Duration;

struct NoActions;
impl ToolPolicyHook for NoActions {
    fn evaluate(&self, _: &str, _: &Value, _: alan_agent_protocol::ToolCapability) -> HookDecision {
        HookDecision::Deny("This reading request only permits a text answer.".into())
    }
}

pub(super) fn recall(query: &str) -> Vec<String> {
    let Ok(root) = alan_os_host::SystemStorePaths::detect().and_then(|store| store.memory_stores())
    else {
        return vec![];
    };
    recall_in(&root, query)
}

pub(super) fn recall_in(root: &std::path::Path, query: &str) -> Vec<String> {
    use alan_agent_engine::{
        list_existing_memory_domains, search_memory_domains, DomainRecallScope, MemoryDomain,
    };
    let mut domains = vec![
        MemoryDomain::Personal,
        MemoryDomain::Default,
        MemoryDomain::Continuity,
    ];
    if let Ok(available) = list_existing_memory_domains(root) {
        domains.extend(
            available
                .into_iter()
                .filter(|d| matches!(d, MemoryDomain::App(_))),
        );
    }
    search_memory_domains(root, &DomainRecallScope::Explicit(domains), query, None, 4)
        .unwrap_or_default()
        .into_iter()
        .map(|hit| hit.snippet.chars().take(360).collect())
        .collect()
}

pub(super) fn ask(system: &str, text: String, schema: Option<Value>) -> Result<String, ()> {
    run(LlmSource::SharedProductCredentials, system, text, schema)
}

fn run(source: LlmSource, system: &str, text: String, schema: Option<Value>) -> Result<String, ()> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .map_err(|_| ())?;
    let config = EmbeddedConfig::ephemeral(source)
        .with_builtin_skills(false)
        .with_tool_policy_hook(std::sync::Arc::new(NoActions))
        .with_system_prompt_mode(SystemPromptMode::Replace {
            prompt: system.to_string(),
        });
    let result = runtime.block_on(async move {
        let instance = tokio::time::timeout(Duration::from_secs(12), EmbeddedAlan::boot(config))
            .await
            .map_err(|_| ())?
            .map_err(|_| ())?;
        let root = instance.root_agent();
        let reply = tokio::time::timeout(Duration::from_secs(75), async {
            let mut events = root.event_stream().await.map_err(|_| ())?;
            let id = match schema {
                Some(schema) => root.submit_text_with_schema(text, schema).await,
                None => root.submit_text(text).await,
            }
            .map_err(|_| ())?;
            let mut answer = String::new();
            loop {
                match events.next_event().await.map_err(|_| ())? {
                    EmbedEvent::TextDelta {
                        submission_id,
                        chunk,
                        ..
                    } if submission_id.as_ref().is_none_or(|s| s == &id) => {
                        if answer.len() + chunk.len() > 32_768 {
                            return Err(());
                        }
                        answer.push_str(&chunk);
                    }
                    EmbedEvent::TurnFinished {
                        submission_id,
                        status,
                        error,
                    } if submission_id == id => {
                        return if status == UiInputStatus::Completed
                            && error.is_none()
                            && !answer.trim().is_empty()
                        {
                            Ok(answer)
                        } else {
                            Err(())
                        };
                    }
                    EmbedEvent::PendingRequest { .. }
                    | EmbedEvent::ToolStarted { .. }
                    | EmbedEvent::Error {
                        recoverable: false, ..
                    } => return Err(()),
                    _ => {}
                }
            }
        })
        .await;
        if reply.is_err() {
            let _ = tokio::time::timeout(Duration::from_secs(2), root.interrupt(None)).await;
        }
        let _ = tokio::time::timeout(Duration::from_secs(5), instance.shutdown()).await;
        reply.map_err(|_| ())?
    });
    runtime.shutdown_timeout(Duration::from_secs(2));
    result
}

#[cfg(test)]
pub(super) fn mock_turn(
    content: String,
    system: &str,
    text: String,
    schema: Option<Value>,
) -> Result<String, ()> {
    let provider = alan_llm::MockLlmProvider::new().with_response(alan_llm::GenerationResponse {
        content,
        thinking: None,
        thinking_signature: None,
        redacted_thinking: vec![],
        tool_calls: vec![],
        usage: None,
        finish_reason: Some("stop".into()),
        provider_response_id: None,
        provider_response_status: None,
        warnings: vec![],
    });
    let source = LlmSource::Client(alan_os_host::embed::LlmClient::new(provider));
    run(source, system, text, schema)
}

#[test]
fn embedded_turn_reassembles_only_the_answer() {
    assert_eq!(
        mock_turn(
            "read this".into(),
            "Answer briefly.",
            "What should I read?".into(),
            None
        )
        .expect("host"),
        "read this"
    );
}
