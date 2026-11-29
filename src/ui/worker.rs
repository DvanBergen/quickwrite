use std::sync::mpsc;
use std::thread::{self, JoinHandle};

use crate::config::{AppSettings, DEFAULT_GEMINI_MODEL, DEFAULT_OLLAMA_MODEL, ProviderMode};
use crate::models::{RewriteOutput, RewriteRequest};
use crate::providers::{
    GeminiModelOption, HybridRewriteRouter, ProviderError, fetch_gemini_models, fetch_ollama_models,
};

const WORKER_CHANNEL_CAPACITY: usize = 8;
const FALLBACK_GEMINI_PRESETS: [&str; 3] =
    [DEFAULT_GEMINI_MODEL, "gemini-3.8-flash", "gemini-4-hydrogen"];

/// Identifies which provider model setting is controlled by the quick footer selector.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ActiveModelTarget {
    Gemini,
    Ollama,
}

impl ActiveModelTarget {
    pub fn from_mode(mode: ProviderMode, has_gemini_key: bool) -> Self {
        if mode == ProviderMode::OllamaOnly || (mode == ProviderMode::Hybrid && !has_gemini_key) {
            Self::Ollama
        } else {
            Self::Gemini
        }
    }
}

/// Shared UI state for live-discovered cloud Gemini and local Ollama models.
#[derive(Debug, Clone, Default)]
pub struct ModelCatalogState {
    pub gemini_models: Vec<GeminiModelOption>,
    pub ollama_models: Vec<String>,
    pub is_scanning_gemini: bool,
    pub is_scanning_ollama: bool,
    pub has_scanned_gemini: bool,
    pub has_scanned_ollama: bool,
    pub gemini_scan_status: String,
    pub ollama_scan_status: String,
}

impl ModelCatalogState {
    pub fn apply_gemini_result(&mut self, result: Result<Vec<GeminiModelOption>, ProviderError>) {
        self.is_scanning_gemini = false;
        self.has_scanned_gemini = true;
        match result {
            Ok(discovered_models) => {
                let model_count = discovered_models.len();
                self.gemini_models = discovered_models;
                self.gemini_scan_status = if model_count == 0 {
                    "No compatible Gemini generateContent models found.".to_string()
                } else {
                    format!("{model_count} live Gemini model(s) loaded.")
                };
            }
            Err(provider_error) => {
                self.gemini_models.clear();
                self.gemini_scan_status = provider_error.to_string();
            }
        }
    }

    pub fn apply_ollama_result(&mut self, result: Result<Vec<String>, ProviderError>) {
        self.is_scanning_ollama = false;
        self.has_scanned_ollama = true;
        match result {
            Ok(discovered_models) => {
                let model_count = discovered_models.len();
                self.ollama_models = discovered_models;
                self.ollama_scan_status = if model_count == 0 {
                    "Ollama reachable, zero models installed.".to_string()
                } else {
                    format!("{model_count} local Ollama model(s) loaded.")
                };
            }
            Err(provider_error) => {
                self.ollama_models.clear();
                self.ollama_scan_status = provider_error.to_string();
            }
        }
    }

    pub fn gemini_selectable_options(&self, current_model: &str) -> Vec<GeminiModelOption> {
        let mut options = if self.gemini_models.is_empty() {
            FALLBACK_GEMINI_PRESETS
                .iter()
                .map(|preset_id| GeminiModelOption {
                    model_id: (*preset_id).to_string(),
                    display_name: format!("{preset_id} (preset)"),
                })
                .collect()
        } else {
            self.gemini_models.clone()
        };

        let trimmed_current = current_model.trim();
        if !trimmed_current.is_empty()
            && !options.iter().any(|entry| entry.model_id == trimmed_current)
        {
            options.insert(
                0,
                GeminiModelOption {
                    model_id: trimmed_current.to_string(),
                    display_name: format!("{trimmed_current} (saved)"),
                },
            );
        }
        options
    }

    pub fn ollama_selectable_options(&self, current_model: &str) -> Vec<String> {
        let mut options = self.ollama_models.clone();
        let trimmed_current = current_model.trim();
        if !trimmed_current.is_empty() && !options.iter().any(|entry| entry == trimmed_current) {
            options.insert(0, trimmed_current.to_string());
        }
        if options.is_empty() {
            options.push(DEFAULT_OLLAMA_MODEL.to_string());
        }
        options
    }

    pub fn is_scanning_target(&self, target: ActiveModelTarget) -> bool {
        match target {
            ActiveModelTarget::Gemini => self.is_scanning_gemini,
            ActiveModelTarget::Ollama => self.is_scanning_ollama,
        }
    }

    pub fn selectable_ids_for_target(
        &self,
        target: ActiveModelTarget,
        gemini_model: &str,
        ollama_model: &str,
    ) -> Vec<String> {
        match target {
            ActiveModelTarget::Gemini => self
                .gemini_selectable_options(gemini_model)
                .into_iter()
                .map(|option| option.model_id)
                .collect(),
            ActiveModelTarget::Ollama => self.ollama_selectable_options(ollama_model),
        }
    }

    pub fn trigger_gemini_scan(
        &mut self,
        worker: &RewriteWorkerHandle,
        api_key: String,
        ctx: &egui::Context,
    ) {
        if api_key.trim().is_empty() || self.is_scanning_gemini {
            return;
        }
        self.is_scanning_gemini = true;
        if worker.try_send(WorkerCommand::ScanGemini { api_key }) {
            ctx.request_repaint();
        } else {
            self.is_scanning_gemini = false;
        }
    }

    pub fn trigger_ollama_scan(
        &mut self,
        worker: &RewriteWorkerHandle,
        base_url: &str,
        allow_remote: bool,
        ctx: &egui::Context,
    ) {
        if self.is_scanning_ollama {
            return;
        }
        self.is_scanning_ollama = true;
        if worker.try_send(WorkerCommand::ScanOllama {
            base_url: base_url.to_string(),
            allow_remote,
        }) {
            ctx.request_repaint();
        } else {
            self.is_scanning_ollama = false;
        }
    }

    pub fn auto_scan_if_needed(
        &mut self,
        worker: &RewriteWorkerHandle,
        settings: &AppSettings,
        is_settings_open: bool,
        ctx: &egui::Context,
    ) {
        if !self.has_scanned_gemini
            && (is_settings_open || settings.provider_mode != ProviderMode::OllamaOnly)
            && let Some((api_key, _from_env)) = settings.resolved_gemini_api_key()
        {
            self.trigger_gemini_scan(worker, api_key, ctx);
        }
        if !self.has_scanned_ollama
            && (is_settings_open || settings.provider_mode == ProviderMode::OllamaOnly)
        {
            self.trigger_ollama_scan(
                worker,
                &settings.ollama_base_url,
                settings.allow_remote_ollama_url,
                ctx,
            );
        }
    }
}

pub enum WorkerCommand {
    Rewrite {
        request_id: u64,
        settings: AppSettings,
        request: RewriteRequest,
    },
    ScanGemini {
        api_key: String,
    },
    ScanOllama {
        base_url: String,
        allow_remote: bool,
    },
    Shutdown,
}

pub enum WorkerEvent {
    RewriteCompleted {
        request_id: u64,
        result: Result<RewriteOutput, ProviderError>,
    },
    GeminiModelsDiscovered(Result<Vec<GeminiModelOption>, ProviderError>),
    OllamaModelsDiscovered(Result<Vec<String>, ProviderError>),
}

/// Manages a bounded background thread running blocking HTTP provider calls.
pub struct RewriteWorkerHandle {
    tx: mpsc::SyncSender<WorkerCommand>,
    rx: mpsc::Receiver<WorkerEvent>,
    thread_handle: Option<JoinHandle<()>>,
}

impl RewriteWorkerHandle {
    pub fn spawn(repaint_ctx: egui::Context) -> Self {
        let (tx, cmd_rx) = mpsc::sync_channel::<WorkerCommand>(WORKER_CHANNEL_CAPACITY);
        let (event_tx, rx) = mpsc::sync_channel::<WorkerEvent>(WORKER_CHANNEL_CAPACITY);
        let thread_handle = thread::spawn(move || {
            run_loop(cmd_rx, event_tx, repaint_ctx);
        });
        Self {
            tx,
            rx,
            thread_handle: Some(thread_handle),
        }
    }

    pub fn try_send(&self, command: WorkerCommand) -> bool {
        self.tx.try_send(command).is_ok()
    }

    pub fn try_recv(&self) -> Option<WorkerEvent> {
        self.rx.try_recv().ok()
    }
}

impl Drop for RewriteWorkerHandle {
    fn drop(&mut self) {
        let _ = self.tx.try_send(WorkerCommand::Shutdown);
        if let Some(handle) = self.thread_handle.take() {
            let _ = handle.join();
        }
    }
}

fn run_loop(
    cmd_rx: mpsc::Receiver<WorkerCommand>,
    event_tx: mpsc::SyncSender<WorkerEvent>,
    repaint_ctx: egui::Context,
) {
    while let Ok(command) = cmd_rx.recv() {
        match command {
            WorkerCommand::Shutdown => break,
            WorkerCommand::Rewrite {
                request_id,
                settings,
                request,
            } => {
                let router = HybridRewriteRouter::from_settings(&settings);
                let result = router.rewrite(&request);
                let _ = event_tx.send(WorkerEvent::RewriteCompleted { request_id, result });
                repaint_ctx.request_repaint();
            }
            WorkerCommand::ScanGemini { api_key } => {
                let scan_result = fetch_gemini_models(&api_key);
                let _ = event_tx.send(WorkerEvent::GeminiModelsDiscovered(scan_result));
                repaint_ctx.request_repaint();
            }
            WorkerCommand::ScanOllama {
                base_url,
                allow_remote,
            } => {
                let scan_result = fetch_ollama_models(&base_url, allow_remote);
                let _ = event_tx.send(WorkerEvent::OllamaModelsDiscovered(scan_result));
                repaint_ctx.request_repaint();
            }
        }
    }
}
