use serde_json::{Value, json};

/// Titles come from the server and must leave room for the rest of the status bar.
const MAX_TITLE_LENGTH: usize = 40;

pub fn client_capabilities() -> Value {
    json!({"workDoneProgress": true})
}

/// The tasks that a server has reported and not finished yet.
#[derive(Default)]
pub struct Progress {
    tasks: Vec<Task>,
}

struct Task {
    token: Value,
    title: String,
    percentage: Option<u64>,
}

impl Progress {
    /// Takes the parameters of a `$/progress` notification.
    pub fn update(&mut self, parameters: &Value) {
        let (token, value) = (&parameters["token"], &parameters["value"]);
        let percentage = value["percentage"].as_u64();
        match value["kind"].as_str() {
            Some("begin") => {
                self.finish(token);
                let title = value["title"].as_str().unwrap_or_default().chars().take(MAX_TITLE_LENGTH).collect();
                self.tasks.push(Task { token: token.clone(), title, percentage });
            }
            Some("report") => {
                if let Some(task) = self.tasks.iter_mut().find(|task| task.token == *token) {
                    task.percentage = percentage.or(task.percentage);
                }
            }
            Some("end") => self.finish(token),
            _ => {}
        }
    }

    /// Describes the task that was started last.
    pub fn description(&self) -> Option<String> {
        let task = self.tasks.iter().rfind(|task| !task.title.is_empty())?;
        let title = task.title.trim_end_matches(['.', '…']);
        Some(match task.percentage {
            // Servers can go on for a while after the last step, which would look stuck.
            Some(percentage) if percentage < 100 => format!("{title} {percentage}%"),
            _ => format!("{title}…"),
        })
    }

    fn finish(&mut self, token: &Value) {
        self.tasks.retain(|task| task.token != *token);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_latest_unfinished_task_is_described() {
        let mut progress = Progress::default();
        let mut tell = |token: Value, value: Value| {
            progress.update(&json!({"token": token, "value": value}));
            progress.description()
        };
        assert_eq!(tell(json!(1), json!({"kind": "report", "percentage": 5})), None);
        assert_eq!(tell(json!(1), json!({"kind": "begin", "title": "Loading..."})).unwrap(), "Loading…");
        let begin = json!({"kind": "begin", "title": "Indexing", "percentage": 0});
        assert_eq!(tell(json!("b"), begin).unwrap(), "Indexing 0%");
        assert_eq!(tell(json!("b"), json!({"kind": "report", "percentage": 45})).unwrap(), "Indexing 45%");
        assert_eq!(tell(json!("b"), json!({"kind": "report", "message": "x"})).unwrap(), "Indexing 45%");
        assert_eq!(tell(json!("b"), json!({"kind": "report", "percentage": 100})).unwrap(), "Indexing…");
        assert_eq!(tell(json!("b"), json!({"kind": "end"})).unwrap(), "Loading…");
        assert_eq!(tell(json!(1), json!({"kind": "end"})), None);
    }
}
