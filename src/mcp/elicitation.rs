use super::McpRuntime;
use serde_json::{Value, json};
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;
use tokio::sync::oneshot;
use uuid::Uuid;

#[derive(Clone, Debug, PartialEq)]
pub(crate) enum ElicitationOutcome {
    Accepted(Value),
    Declined,
    Cancelled,
    Unavailable,
}

type PendingElicitations = Arc<Mutex<HashMap<String, oneshot::Sender<Result<Value, String>>>>>;

#[derive(Clone)]
pub(crate) struct ElicitationBroker {
    runtime: McpRuntime,
    pending: PendingElicitations,
}

impl ElicitationBroker {
    pub(crate) fn new(runtime: McpRuntime) -> Self {
        Self {
            runtime,
            pending: Arc::new(Mutex::new(HashMap::new())),
        }
    }

    pub(crate) async fn elicit(
        &self,
        message: impl Into<String>,
        requested_schema: Value,
        timeout: Duration,
    ) -> ElicitationOutcome {
        let request_id = format!("elicit-{}", Uuid::new_v4());
        let (sender, receiver) = oneshot::channel();
        let registered = match self.pending.lock() {
            Ok(mut pending) => {
                pending.insert(request_id.clone(), sender);
                true
            }
            Err(_) => false,
        };
        if !registered {
            return ElicitationOutcome::Unavailable;
        }
        self.runtime.send(json!({
            "jsonrpc": "2.0",
            "id": request_id,
            "method": "elicitation/create",
            "params": {
                "message": message.into(),
                "requestedSchema": requested_schema
            }
        }));
        let outcome = match tokio::time::timeout(timeout, receiver).await {
            Ok(Ok(Ok(value))) => parse_response(&value),
            Ok(Ok(Err(_message))) => ElicitationOutcome::Unavailable,
            Ok(Err(_)) | Err(_) => ElicitationOutcome::Unavailable,
        };
        if let Ok(mut pending) = self.pending.lock() {
            pending.remove(&request_id);
        }
        outcome
    }

    pub(crate) fn handle_response(&self, message: &Value) -> bool {
        let Some(id) = message.get("id").and_then(Value::as_str) else {
            return false;
        };
        let sender = match self.pending.lock() {
            Ok(mut pending) => pending.remove(id),
            Err(_) => None,
        };
        let Some(sender) = sender else {
            return false;
        };
        if let Some(error) = message.get("error") {
            let _ = sender.send(Err(error.to_string()));
            return true;
        }
        match message.get("result") {
            Some(result) => {
                let _ = sender.send(Ok(result.clone()));
            }
            None => {
                let _ = sender.send(Err("Elicitation response is missing a result".to_string()));
            }
        }
        true
    }
}

fn parse_response(result: &Value) -> ElicitationOutcome {
    match result.get("action").and_then(Value::as_str) {
        Some("accept") => {
            ElicitationOutcome::Accepted(result.get("content").cloned().unwrap_or(Value::Null))
        }
        Some("decline") => ElicitationOutcome::Declined,
        Some("cancel") => ElicitationOutcome::Cancelled,
        _ => ElicitationOutcome::Unavailable,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use tokio::sync::mpsc;

    fn broker() -> (ElicitationBroker, mpsc::UnboundedReceiver<Value>) {
        let (sender, receiver) = mpsc::unbounded_channel();
        (ElicitationBroker::new(McpRuntime::new(sender)), receiver)
    }

    #[tokio::test]
    async fn accepted_elicitation_round_trips_the_client_content() {
        let (broker, mut receiver) = broker();
        let pending = {
            let broker = broker.clone();
            tokio::spawn(async move {
                broker
                    .elicit(
                        "Approve delete?",
                        json!({"type": "object"}),
                        Duration::from_secs(5),
                    )
                    .await
            })
        };
        let request = receiver.recv().await.expect("elicitation request");
        assert_eq!(request["method"], "elicitation/create");
        assert_eq!(request["params"]["message"], "Approve delete?");
        let id = request["id"].clone();
        assert!(broker.handle_response(&json!({
            "jsonrpc": "2.0",
            "id": id,
            "result": {"action": "accept", "content": {"approve": true}}
        })));

        let outcome = pending.await.unwrap();

        assert_eq!(
            outcome,
            ElicitationOutcome::Accepted(json!({"approve": true}))
        );
    }

    #[tokio::test]
    async fn declined_cancelled_and_timed_out_elicitations_are_distinct() {
        let (broker, mut receiver) = broker();
        let declined = {
            let broker = broker.clone();
            tokio::spawn(async move {
                broker
                    .elicit("Approve?", json!({}), Duration::from_secs(5))
                    .await
            })
        };
        let request = receiver.recv().await.unwrap();
        broker.handle_response(&json!({
            "jsonrpc": "2.0",
            "id": request["id"],
            "result": {"action": "decline"}
        }));
        assert_eq!(declined.await.unwrap(), ElicitationOutcome::Declined);

        let cancelled = {
            let broker = broker.clone();
            tokio::spawn(async move {
                broker
                    .elicit("Approve?", json!({}), Duration::from_secs(5))
                    .await
            })
        };
        let request = receiver.recv().await.unwrap();
        broker.handle_response(&json!({
            "jsonrpc": "2.0",
            "id": request["id"],
            "result": {"action": "cancel"}
        }));
        assert_eq!(cancelled.await.unwrap(), ElicitationOutcome::Cancelled);

        let outcome = broker
            .elicit("Approve?", json!({}), Duration::from_millis(10))
            .await;
        assert_eq!(outcome, ElicitationOutcome::Unavailable);
        assert!(!broker.handle_response(&json!({
            "jsonrpc": "2.0",
            "id": "unknown",
            "result": {"action": "accept"}
        })));
    }
}
