use std::sync::Arc;

/// What a language server is busy with, or `None` once it has finished.
pub type Activity = Option<String>;

/// Takes the activity of a server whenever it changes, from any thread.
pub type ActivityReceiver = Arc<dyn Fn(Activity) + Send + Sync>;

pub struct ServerActivity {
    /// The position among the registered servers.
    pub server: usize,
    pub activity: Activity,
}
