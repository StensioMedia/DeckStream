use super::permissions::{Completion, PermissionRequest, decision_response, hook_agent_id};
use crate::model::PermissionDecision;
use serde::Serialize;
use serde_json::Value;
use std::collections::{HashMap, VecDeque};

const SESSION_LIFETIME_MS: u64 = 120 * 60 * 1000;

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum SessionState {
    Idle,
    Working,
    AwaitingPermission,
    AwaitingInput,
    Done,
}

#[derive(Debug, Clone, Serialize)]
pub struct Session {
    pub id: String,
    pub name: String,
    pub pane: Option<String>,
    pub state: SessionState,
    pub last_activity: u64,
    #[serde(skip)]
    ask_order: u64,
}

#[derive(Default, Debug)]
pub struct Agents {
    sessions: Vec<Session>,
    hidden_activity: HashMap<String, u64>,
    queue: VecDeque<PermissionRequest>,
    chosen_session: Option<String>,
    chosen_request: Option<u64>,
    sequence: u64,
}

#[derive(Default, Debug)]
pub struct HookEffect {
    pub update_route: bool,
    pub request: Option<u64>,
    pub completed: Vec<Completion>,
}

impl Agents {
    pub fn sessions(&self) -> &[Session] {
        &self.sessions
    }
    pub fn queue(&self) -> &VecDeque<PermissionRequest> {
        &self.queue
    }

    pub fn selected(&self) -> Option<&Session> {
        self.sessions
            .iter()
            .find(|s| self.chosen_session.as_ref() == Some(&s.id))
            .or_else(|| {
                self.sessions
                    .iter()
                    .filter(|s| s.ask_order != 0)
                    .max_by_key(|s| s.ask_order)
            })
    }

    pub fn select_slot(&mut self, slot: u8) -> Option<&Session> {
        let session = self.sessions.get(usize::from(slot.checked_sub(1)?))?;
        self.chosen_session = Some(session.id.clone());
        Some(session)
    }

    pub fn select_request(&mut self, id: u64) -> bool {
        if self.queue.iter().any(|request| request.id == id) {
            self.chosen_request = Some(id);
            true
        } else {
            false
        }
    }

    pub fn target_request(&self) -> Option<&PermissionRequest> {
        self.queue
            .iter()
            .find(|r| Some(r.id) == self.chosen_request)
            .or_else(|| self.queue.front())
    }

    /// Flytta köns markering framåt. Slotval för att skicka agentkommandon hålls separat.
    pub fn cycle_request(&mut self) -> Option<&PermissionRequest> {
        let current = self.target_request()?.id;
        let index = self.queue.iter().position(|r| r.id == current)?;
        let next = self.queue.get((index + 1) % self.queue.len())?;
        self.chosen_request = Some(next.id);
        Some(next)
    }

    pub fn apply_hook(
        &mut self,
        event: &str,
        input: &Value,
        pane: Option<&str>,
        now: u64,
        timeout_ms: u64,
        patterns: &[String],
    ) -> Result<HookEffect, String> {
        let id = hook_session_id(event, input)?;
        let agent_id = hook_agent_id(input);
        let owns_request = |r: &PermissionRequest| r.belongs_to(id, agent_id);
        let mut result = HookEffect {
            completed: self.expire(now),
            ..Default::default()
        };
        if event == "SessionEnd" {
            self.end_session(id, agent_id, &mut result);
            return Ok(result);
        }
        let Some(state) = event_state(event, input) else {
            return Ok(result);
        };
        let hidden = agent_id.is_some()
            || self.update_slot_visibility(id, input.get("_deckstream_teammate"), now);
        if event == "Notification"
            && state == SessionState::AwaitingPermission
            && self.queue.iter().any(owns_request)
            && (hidden || self.sessions.iter().any(|s| s.id == id))
        {
            return Ok(result);
        }
        if state == SessionState::Working || event == "Stop" {
            result.completed.extend(self.cancel_where(owns_request));
        }
        self.sequence = self
            .sequence
            .checked_add(1)
            .ok_or("Sekvensnumren är slut")?;
        if event == "PermissionRequest" {
            self.queue.push_back(PermissionRequest::from_hook(
                self.sequence,
                id,
                input,
                now.saturating_add(timeout_ms),
                patterns,
            ));
            result.request = Some(self.sequence);
        }
        if !hidden {
            self.record_state(id, input["cwd"].as_str(), pane, now, state);
            result.update_route = true;
        }
        Ok(result)
    }

    fn end_session(&mut self, id: &str, agent_id: Option<&str>, result: &mut HookEffect) {
        if agent_id.is_none() {
            self.remove_slot(id);
            self.hidden_activity.remove(id);
            result.update_route = true;
        }
        result.completed.extend(self.cancel_where(|r| {
            r.session_id == id && (agent_id.is_none() || r.agent_id.as_deref() == agent_id)
        }));
    }

    fn update_slot_visibility(&mut self, id: &str, role: Option<&Value>, now: u64) -> bool {
        let hidden = match role {
            Some(Value::Bool(teammate)) => *teammate,
            // En äldre hook saknar fältet. En ny hook utan säker roll skickar null.
            None => self.hidden_activity.contains_key(id),
            Some(_) => !self.sessions.iter().any(|s| s.id == id),
        };
        if hidden {
            if let Some(last) = self.hidden_activity.get_mut(id) {
                *last = now;
                return true;
            }
            self.remove_slot(id);
            self.hidden_activity.insert(id.to_owned(), now);
        } else {
            self.hidden_activity.remove(id);
        }
        hidden
    }

    fn remove_slot(&mut self, id: &str) {
        self.sessions.retain(|s| s.id != id);
        if self.chosen_session.as_deref() == Some(id) {
            self.chosen_session = None;
        }
    }

    fn record_state(
        &mut self,
        id: &str,
        cwd: Option<&str>,
        pane: Option<&str>,
        now: u64,
        state: SessionState,
    ) {
        let order = self.sequence;
        let session = self.upsert(id, cwd, pane, now);
        session.state = state;
        if matches!(
            state,
            SessionState::AwaitingInput | SessionState::AwaitingPermission
        ) {
            session.ask_order = order;
        }
    }

    pub fn decide(
        &mut self,
        id: u64,
        decision: PermissionDecision,
        now: u64,
    ) -> Option<Completion> {
        let at = self.queue.iter().position(|r| r.id == id)?;
        let request = &self.queue[at];
        if now >= request.deadline {
            return self.cancel(id);
        }
        let response = decision_response(request, decision)?;
        let request = self.queue.remove(at)?;
        if self.chosen_request == Some(id) {
            self.chosen_request = None;
        }
        if request.agent_id.is_none()
            && !self
                .queue
                .iter()
                .any(|r| r.belongs_to(&request.session_id, None))
            && let Some(session) = self
                .sessions
                .iter_mut()
                .find(|s| s.id == request.session_id)
        {
            session.state = SessionState::Working;
            session.last_activity = now;
        }
        Some(Completion { id, response })
    }

    /// Anropas också när en väntande HTTP-klient kopplar ned.
    pub fn cancel(&mut self, id: u64) -> Option<Completion> {
        let at = self.queue.iter().position(|r| r.id == id)?;
        self.queue.remove(at)?;
        if self.chosen_request == Some(id) {
            self.chosen_request = None;
        }
        Some(Completion::unanswered(id))
    }

    pub fn expire(&mut self, now: u64) -> Vec<Completion> {
        self.sessions
            .retain(|s| now.saturating_sub(s.last_activity) < SESSION_LIFETIME_MS);
        self.hidden_activity
            .retain(|_, last| now.saturating_sub(*last) < SESSION_LIFETIME_MS);
        if !self
            .sessions
            .iter()
            .any(|s| Some(&s.id) == self.chosen_session.as_ref())
        {
            self.chosen_session = None;
        }
        self.cancel_where(|r| now >= r.deadline)
    }

    fn cancel_where(&mut self, predicate: impl Fn(&PermissionRequest) -> bool) -> Vec<Completion> {
        let mut closed = Vec::new();
        self.queue.retain(|r| {
            if predicate(r) {
                closed.push(Completion::unanswered(r.id));
                false
            } else {
                true
            }
        });
        if closed.iter().any(|c| Some(c.id) == self.chosen_request) {
            self.chosen_request = None;
        }
        closed
    }

    fn upsert(
        &mut self,
        id: &str,
        cwd: Option<&str>,
        pane: Option<&str>,
        now: u64,
    ) -> &mut Session {
        let index = self
            .sessions
            .iter()
            .position(|s| s.id == id)
            .unwrap_or_else(|| {
                self.sessions.push(Session {
                    id: id.to_owned(),
                    name: id.to_owned(),
                    pane: None,
                    state: SessionState::Idle,
                    last_activity: now,
                    ask_order: 0,
                });
                self.sessions.len() - 1
            });
        let session = &mut self.sessions[index];
        if let Some(name) =
            cwd.and_then(|path| path.rsplit(['/', '\\']).find(|part| !part.is_empty()))
        {
            session.name = name.to_owned();
        }
        if let Some(pane) = pane.filter(|v| !v.is_empty()) {
            session.pane = Some(pane.to_owned());
        }
        session.last_activity = now;
        session
    }
}

fn hook_session_id<'a>(event: &str, input: &'a Value) -> Result<&'a str, String> {
    if event == "PermissionRequest"
        && (input["tool_name"].as_str().is_none_or(str::is_empty)
            || !input["tool_input"].is_object())
    {
        return Err("Verktygsnamn eller indata saknas i behörighetsfrågan".into());
    }
    input["session_id"]
        .as_str()
        .filter(|id| !id.is_empty())
        .ok_or_else(|| "Session-id saknas".into())
}

fn event_state(event: &str, input: &Value) -> Option<SessionState> {
    use SessionState::*;
    match event {
        "SessionStart" => Some(Idle),
        "UserPromptSubmit" | "PreToolUse" | "PostToolUse" => Some(Working),
        "PermissionRequest" => Some(AwaitingPermission),
        "Elicitation" => Some(AwaitingInput),
        "Notification" => match input["notification_type"].as_str()? {
            "permission_prompt" => Some(AwaitingPermission),
            "idle_prompt" => Some(Idle),
            "elicitation_dialog" => Some(AwaitingInput),
            _ => None,
        },
        "Stop" => Some(Done),
        _ => None,
    }
}
