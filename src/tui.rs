use std::fs;
use std::io::{self, Stdout};
use std::path::PathBuf;
use std::time::Duration;

use crossterm::event::{self, Event, KeyCode, KeyEvent, KeyEventKind, KeyModifiers};
use crossterm::execute;
use crossterm::terminal::{
    EnterAlternateScreen, LeaveAlternateScreen, disable_raw_mode, enable_raw_mode,
};
use ratatui::backend::CrosstermBackend;
use ratatui::layout::{Constraint, Direction, Layout, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, TableState, Wrap};
use ratatui::{Frame, Terminal};

use crate::gvas::{self, SaveMetadata};
use crate::platform::{self, GAME_TITLE, SAVE_FILENAME, STEAM_APP_ID};
use crate::storage::{BackupOutcome, SETTING_SAVE_DIR, SaveRecord, Storage, hash_file};

pub struct Config {
    pub save_dir_override: Option<PathBuf>,
    pub data_dir_override: Option<PathBuf>,
}

enum PendingAction {
    Startup,
    Restore(i64),
    ExecuteRestore(i64),
}

enum InputKind {
    BackupNote,
    EditNote(i64),
    SaveDir { required: bool },
}

enum ConfirmKind {
    Restore(i64),
    Delete(i64),
    UpdateExistingNote { id: i64, note: String },
}

enum Modal {
    GameRunning {
        processes: Vec<String>,
        pending: PendingAction,
    },
    Input {
        title: String,
        prompt: String,
        value: String,
        kind: InputKind,
    },
    Confirm {
        title: String,
        lines: Vec<String>,
        danger: bool,
        kind: ConfirmKind,
    },
}

struct TerminalGuard {
    terminal: Terminal<CrosstermBackend<Stdout>>,
}

impl TerminalGuard {
    fn enter() -> Result<Self, String> {
        enable_raw_mode().map_err(|e| format!("Failed to enable raw mode: {e}"))?;
        let mut stdout = io::stdout();
        if let Err(err) = execute!(stdout, EnterAlternateScreen) {
            let _ = disable_raw_mode();
            return Err(format!("Failed to enter alternate screen: {err}"));
        }
        let backend = CrosstermBackend::new(stdout);
        let terminal = match Terminal::new(backend) {
            Ok(t) => t,
            Err(err) => {
                let _ = disable_raw_mode();
                let mut out = io::stdout();
                let _ = execute!(out, LeaveAlternateScreen);
                return Err(format!("Failed to initialize terminal: {err}"));
            }
        };
        Ok(Self { terminal })
    }
}

impl Drop for TerminalGuard {
    fn drop(&mut self) {
        let _ = disable_raw_mode();
        let _ = execute!(self.terminal.backend_mut(), LeaveAlternateScreen);
        let _ = self.terminal.show_cursor();
    }
}

struct App {
    storage: Storage,
    save_dir: Option<PathBuf>,
    saves: Vec<SaveRecord>,
    table_state: TableState,
    live_exists: bool,
    live_hash: Option<String>,
    live_meta: Option<SaveMetadata>,
    status_msg: String,
    status_is_error: bool,
    modal: Option<Modal>,
    should_quit: bool,
}

impl App {
    fn new(config: Config) -> Result<Self, String> {
        let data_dir = config
            .data_dir_override
            .unwrap_or_else(platform::executable_dir);
        let storage = Storage::open(&data_dir)?;

        let save_dir = resolve_initial_save_dir(&storage, config.save_dir_override)?;

        let mut app = Self {
            storage,
            save_dir,
            saves: Vec::new(),
            table_state: TableState::default(),
            live_exists: false,
            live_hash: None,
            live_meta: None,
            status_msg: "Ready. Use arrow keys to browse backups.".to_owned(),
            status_is_error: false,
            modal: None,
            should_quit: false,
        };

        app.refresh();

        // Startup check: ensure game is not running right now.
        match platform::find_running_game_processes() {
            Ok(procs) if !procs.is_empty() => {
                app.modal = Some(Modal::GameRunning {
                    processes: procs,
                    pending: PendingAction::Startup,
                });
            }
            Ok(_) => {
                if app.save_dir.is_none() {
                    app.open_save_dir_modal(true);
                }
            }
            Err(err) => {
                app.set_error(err);
                if app.save_dir.is_none() {
                    app.open_save_dir_modal(true);
                }
            }
        }

        Ok(app)
    }

    fn set_info(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        self.status_is_error = false;
    }

    fn set_error(&mut self, msg: impl Into<String>) {
        self.status_msg = msg.into();
        self.status_is_error = true;
    }

    fn live_save_path(&self) -> Option<PathBuf> {
        self.save_dir.as_ref().map(|d| d.join(SAVE_FILENAME))
    }

    fn refresh(&mut self) {
        let prev_selected_id = self.selected_save().map(|r| r.id);

        match self.storage.list_saves() {
            Ok(list) => self.saves = list,
            Err(err) => self.set_error(err),
        }

        if self.saves.is_empty() {
            self.table_state.select(None);
        } else if let Some(prev_id) = prev_selected_id
            && let Some(idx) = self.saves.iter().position(|r| r.id == prev_id)
        {
            self.table_state.select(Some(idx));
        } else {
            let clamped = self
                .table_state
                .selected()
                .map_or(0, |i| i.min(self.saves.len().saturating_sub(1)));
            self.table_state.select(Some(clamped));
        }

        if let Some(live_path) = self.live_save_path() {
            self.live_exists = live_path.is_file();
            if self.live_exists {
                self.live_hash = hash_file(&live_path).ok().flatten();
                self.live_meta = fs::read(&live_path)
                    .ok()
                    .and_then(|bytes| gvas::parse_game_save(&bytes).ok());
            } else {
                self.live_hash = None;
                self.live_meta = None;
            }
        } else {
            self.live_exists = false;
            self.live_hash = None;
            self.live_meta = None;
        }
    }

    fn selected_save(&self) -> Option<&SaveRecord> {
        self.table_state
            .selected()
            .and_then(|idx| self.saves.get(idx))
    }

    fn move_selection(&mut self, delta: isize) {
        if self.saves.is_empty() {
            self.table_state.select(None);
            return;
        }
        let len = self.saves.len();
        let current = self.table_state.selected().unwrap_or(0);
        let next = if delta < 0 {
            current.saturating_sub(delta.unsigned_abs())
        } else {
            current
                .saturating_add(delta.unsigned_abs())
                .min(len.saturating_sub(1))
        };
        self.table_state.select(Some(next));
    }

    fn select_first(&mut self) {
        if !self.saves.is_empty() {
            self.table_state.select(Some(0));
        }
    }

    fn select_last(&mut self) {
        if !self.saves.is_empty() {
            self.table_state.select(Some(self.saves.len().saturating_sub(1)));
        }
    }

    fn open_save_dir_modal(&mut self, required: bool) {
        let initial = self
            .save_dir
            .as_ref()
            .map(|p| p.to_string_lossy().into_owned())
            .unwrap_or_default();
        let prompt = if cfg!(target_os = "windows") {
            "Path to folder containing GameData.sav (e.g. C:\\Users\\...\\AppData\\LocalLow\\AllianceArts\\PUKEY_GODDESS_SHOT_TRICK):"
        } else {
            "Path to folder containing GameData.sav (e.g. ~/.local/share/Steam/steamapps/compatdata/4150720/pfx/.../PUKEY_GODDESS_SHOT_TRICK):"
        };
        self.modal = Some(Modal::Input {
            title: "Set Game Save Directory".to_owned(),
            prompt: prompt.to_owned(),
            value: initial,
            kind: InputKind::SaveDir { required },
        });
    }

    fn check_game_closed_then(&mut self, pending: PendingAction) {
        match platform::find_running_game_processes() {
            Ok(procs) if !procs.is_empty() => {
                self.modal = Some(Modal::GameRunning {
                    processes: procs,
                    pending,
                });
            }
            Ok(_) => self.proceed_after_game_closed(pending),
            Err(err) => self.set_error(err),
        }
    }

    fn proceed_after_game_closed(&mut self, pending: PendingAction) {
        match pending {
            PendingAction::Startup => {
                self.set_info("Game is closed. Ready.");
                if self.save_dir.is_none() {
                    self.open_save_dir_modal(true);
                }
            }
            PendingAction::Restore(id) => {
                let Some(target) = self.saves.iter().find(|r| r.id == id).cloned() else {
                    self.set_error(format!("Backup #{id} not found."));
                    return;
                };
                if self.live_hash.as_deref() == Some(target.sha256.as_str()) {
                    self.set_info(format!("Backup #{id} is already the active live save."));
                    return;
                }
                let lines = vec![
                    format!("Overwrite live {SAVE_FILENAME} with Backup #{}?", target.id),
                    format!(
                        "Stats: Diff {} | Round {} | Lv {} | Coins {} | Saved {}",
                        target.difficulty.as_deref().unwrap_or("?"),
                        opt_i32(target.clear_round_index),
                        opt_i32(target.player_level),
                        opt_i32(target.coins),
                        target.last_saved_time.as_deref().unwrap_or("?"),
                    ),
                    String::new(),
                    "Your current live save will be auto-backed up if not already stored."
                        .to_owned(),
                    "Steam Cloud: if prompted about a conflict, choose LOCAL FILES.".to_owned(),
                ];
                self.modal = Some(Modal::Confirm {
                    title: format!("Confirm Load / Restore (#{})", target.id),
                    lines,
                    danger: false,
                    kind: ConfirmKind::Restore(target.id),
                });
            }
            PendingAction::ExecuteRestore(id) => {
                let Some(live_path) = self.live_save_path() else {
                    self.set_error("Game save directory is not set.");
                    return;
                };
                match self.storage.restore_save(id, &live_path) {
                    Ok(outcome) => {
                        self.refresh();
                        if let Some(auto) = outcome.auto_backup {
                            self.set_info(format!(
                                "Restored backup #{} (auto-backed up previous save as #{}). Steam Cloud: choose LOCAL FILES.",
                                outcome.restored.id, auto.id
                            ));
                        } else {
                            self.set_info(format!(
                                "Restored backup #{}. Steam Cloud: choose LOCAL FILES.",
                                outcome.restored.id
                            ));
                        }
                    }
                    Err(err) => self.set_error(err),
                }
            }
        }
    }

    fn handle_key(&mut self, key: KeyEvent) {
        if key.kind != KeyEventKind::Press {
            return;
        }
        if key.modifiers.contains(KeyModifiers::CONTROL) && key.code == KeyCode::Char('c') {
            self.should_quit = true;
            return;
        }

        if self.modal.is_some() {
            self.handle_modal_key(key);
            return;
        }

        match key.code {
            KeyCode::Char('q') | KeyCode::Esc => self.should_quit = true,
            KeyCode::Up | KeyCode::Char('k') => self.move_selection(-1),
            KeyCode::Down | KeyCode::Char('j') => self.move_selection(1),
            KeyCode::Home | KeyCode::Char('g') => self.select_first(),
            KeyCode::End | KeyCode::Char('G') => self.select_last(),
            KeyCode::Char('r') => {
                self.refresh();
                self.set_info("Refreshed live save status and backup list.");
            }
            KeyCode::Char('b') => {
                self.refresh();
                if !self.live_exists {
                    self.set_error(format!(
                        "Live {SAVE_FILENAME} not found. Check your save directory with [p]."
                    ));
                } else {
                    self.modal = Some(Modal::Input {
                        title: "Create Backup".to_owned(),
                        prompt:
                            "Optional note for this backup (press Enter to save, Esc to cancel):"
                                .to_owned(),
                        value: String::new(),
                        kind: InputKind::BackupNote,
                    });
                }
            }
            KeyCode::Enter | KeyCode::Char('l') => {
                self.refresh();
                if let Some(sel) = self.selected_save() {
                    let id = sel.id;
                    self.check_game_closed_then(PendingAction::Restore(id));
                } else {
                    self.set_info("No backup selected to load.");
                }
            }
            KeyCode::Char('e') => {
                if let Some(sel) = self.selected_save().cloned() {
                    self.modal = Some(Modal::Input {
                        title: format!("Edit Note for Backup #{}", sel.id),
                        prompt: "Enter new note (leave blank to clear):".to_owned(),
                        value: sel.note,
                        kind: InputKind::EditNote(sel.id),
                    });
                } else {
                    self.set_info("No backup selected.");
                }
            }
            KeyCode::Char('d') | KeyCode::Delete => {
                if let Some(sel) = self.selected_save().cloned() {
                    let lines = vec![
                        format!(
                            "Permanently delete Backup #{} ({})?",
                            sel.id, sel.filename
                        ),
                        format!(
                            "Saved: {} | Note: {}",
                            sel.last_saved_time.as_deref().unwrap_or(&sel.created_at),
                            if sel.note.is_empty() {
                                "(none)"
                            } else {
                                &sel.note
                            }
                        ),
                    ];
                    self.modal = Some(Modal::Confirm {
                        title: format!("Confirm Delete (#{})", sel.id),
                        lines,
                        danger: true,
                        kind: ConfirmKind::Delete(sel.id),
                    });
                } else {
                    self.set_info("No backup selected.");
                }
            }
            KeyCode::Char('p') => self.open_save_dir_modal(false),
            _ => {}
        }
    }

    fn handle_modal_key(&mut self, key: KeyEvent) {
        let Some(modal) = self.modal.take() else {
            return;
        };

        match modal {
            Modal::GameRunning { processes, pending } => match key.code {
                KeyCode::Enter => {
                    self.check_game_closed_then(pending);
                }
                KeyCode::Char('c') | KeyCode::Char('C')
                    if matches!(pending, PendingAction::Startup) =>
                {
                    self.set_info(
                        "Warning: game is running — backups allowed, restore disabled until closed.",
                    );
                    if self.save_dir.is_none() {
                        self.open_save_dir_modal(true);
                    }
                }
                KeyCode::Esc | KeyCode::Char('q') => match pending {
                    PendingAction::Startup => self.should_quit = true,
                    _ => self.set_info("Action cancelled while game is running."),
                },
                _ => {
                    self.modal = Some(Modal::GameRunning { processes, pending });
                }
            },
            Modal::Input {
                title,
                prompt,
                mut value,
                kind,
            } => match key.code {
                KeyCode::Esc => {
                    if let InputKind::SaveDir { required: true } = kind {
                        self.should_quit = true;
                    } else {
                        self.set_info("Cancelled.");
                    }
                }
                KeyCode::Enter => {
                    self.submit_input(value, kind);
                }
                KeyCode::Backspace => {
                    value.pop();
                    self.modal = Some(Modal::Input {
                        title,
                        prompt,
                        value,
                        kind,
                    });
                }
                KeyCode::Char(c) => {
                    if !key.modifiers.contains(KeyModifiers::CONTROL) {
                        value.push(c);
                    }
                    self.modal = Some(Modal::Input {
                        title,
                        prompt,
                        value,
                        kind,
                    });
                }
                _ => {
                    self.modal = Some(Modal::Input {
                        title,
                        prompt,
                        value,
                        kind,
                    });
                }
            },
            Modal::Confirm {
                title,
                lines,
                danger,
                kind,
            } => match key.code {
                KeyCode::Char('y') | KeyCode::Char('Y') | KeyCode::Enter => {
                    self.submit_confirm(kind);
                }
                KeyCode::Char('n') | KeyCode::Char('N') | KeyCode::Esc => {
                    self.set_info("Cancelled.");
                }
                _ => {
                    self.modal = Some(Modal::Confirm {
                        title,
                        lines,
                        danger,
                        kind,
                    });
                }
            },
        }
    }

    fn submit_input(&mut self, value: String, kind: InputKind) {
        match kind {
            InputKind::BackupNote => {
                let Some(live_path) = self.live_save_path() else {
                    self.set_error("Game save directory is not set.");
                    return;
                };
                match self.storage.backup_from_live(&live_path, &value, false) {
                    Ok(BackupOutcome::Created {
                        record,
                        parse_warning,
                    }) => {
                        self.refresh();
                        if let Some(idx) = self.saves.iter().position(|r| r.id == record.id) {
                            self.table_state.select(Some(idx));
                        }
                        if let Some(warn) = parse_warning {
                            self.set_info(format!("Backup #{} created ({warn}).", record.id));
                        } else {
                            self.set_info(format!(
                                "Backup #{} created ({}).",
                                record.id, record.filename
                            ));
                        }
                    }
                    Ok(BackupOutcome::AlreadyExists(existing)) => {
                        let trimmed = value.trim().to_owned();
                        if !trimmed.is_empty() && trimmed != existing.note {
                            self.modal = Some(Modal::Confirm {
                                title: format!("Duplicate Save (Backup #{})", existing.id),
                                lines: vec![
                                    format!(
                                        "Identical save already exists as Backup #{}.",
                                        existing.id
                                    ),
                                    format!("Update its note to \"{trimmed}\"?"),
                                ],
                                danger: false,
                                kind: ConfirmKind::UpdateExistingNote {
                                    id: existing.id,
                                    note: trimmed,
                                },
                            });
                        } else {
                            self.set_info(format!(
                                "Identical save already exists as Backup #{}. No duplicate created.",
                                existing.id
                            ));
                        }
                    }
                    Err(err) => self.set_error(err),
                }
            }
            InputKind::EditNote(id) => match self.storage.update_note(id, &value) {
                Ok(true) => {
                    self.refresh();
                    self.set_info(format!("Updated note on Backup #{id}."));
                }
                Ok(false) => self.set_error(format!("Backup #{id} not found.")),
                Err(err) => self.set_error(err),
            },
            InputKind::SaveDir { required } => {
                let cleaned = value.trim().trim_matches('"').trim_matches('\'');
                let path = PathBuf::from(cleaned);
                if path.is_dir() {
                    if let Err(err) = self
                        .storage
                        .set_setting(SETTING_SAVE_DIR, &path.to_string_lossy())
                    {
                        self.set_error(err);
                        return;
                    }
                    self.save_dir = Some(path.clone());
                    self.refresh();
                    self.set_info(format!("Game save directory set to {}", path.display()));
                } else {
                    self.set_error(format!("Directory does not exist: {}", path.display()));
                    if required {
                        self.open_save_dir_modal(true);
                    }
                }
            }
        }
    }

    fn submit_confirm(&mut self, kind: ConfirmKind) {
        match kind {
            ConfirmKind::Restore(id) => {
                // Re-verify game is closed right before overwriting the live save.
                self.check_game_closed_then(PendingAction::ExecuteRestore(id));
            }
            ConfirmKind::Delete(id) => match self.storage.delete_save(id) {
                Ok(true) => {
                    self.refresh();
                    self.set_info(format!("Deleted Backup #{id}."));
                }
                Ok(false) => self.set_error(format!("Backup #{id} not found.")),
                Err(err) => self.set_error(err),
            },
            ConfirmKind::UpdateExistingNote { id, note } => {
                match self.storage.update_note(id, &note) {
                    Ok(true) => {
                        self.refresh();
                        self.set_info(format!("Updated note on Backup #{id}."));
                    }
                    Ok(false) => self.set_error(format!("Backup #{id} not found.")),
                    Err(err) => self.set_error(err),
                }
            }
        }
    }
}

pub fn run(config: Config) -> Result<(), String> {
    let mut app = App::new(config)?;
    let mut guard = TerminalGuard::enter()?;

    while !app.should_quit {
        guard
            .terminal
            .draw(|frame| draw_ui(frame, &mut app))
            .map_err(|e| format!("Failed to draw UI: {e}"))?;

        if event::poll(Duration::from_millis(200))
            .map_err(|e| format!("Failed to poll terminal events: {e}"))?
            && let Event::Key(key) =
                event::read().map_err(|e| format!("Failed to read terminal event: {e}"))?
        {
            app.handle_key(key);
        }
    }

    Ok(())
}

fn resolve_initial_save_dir(
    storage: &Storage,
    cli_override: Option<PathBuf>,
) -> Result<Option<PathBuf>, String> {
    if let Some(dir) = cli_override {
        return Ok(Some(dir));
    }
    if let Some(saved) = storage.get_setting(SETTING_SAVE_DIR)? {
        let path = PathBuf::from(saved);
        if path.is_dir() {
            return Ok(Some(path));
        }
    }
    Ok(platform::detect_save_dir())
}

fn draw_ui(frame: &mut Frame<'_>, app: &mut App) {
    let area = frame.area();
    let root = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(4),
            Constraint::Min(10),
            Constraint::Length(4),
        ])
        .split(area);

    let Some(&header_area) = root.first() else {
        return;
    };
    let Some(&main_area) = root.get(1) else {
        return;
    };
    let Some(&footer_area) = root.get(2) else {
        return;
    };

    draw_header(frame, header_area, app);

    let body = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
        .split(main_area);

    if let Some(&left_area) = body.first() {
        draw_table(frame, left_area, app);
    }
    if let Some(&right_area) = body.get(1) {
        draw_details(frame, right_area, app);
    }

    draw_footer(frame, footer_area, app);

    if let Some(modal) = &app.modal {
        draw_modal(frame, area, modal);
    }
}

fn draw_header(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let active_match = app
        .live_hash
        .as_deref()
        .and_then(|h| app.saves.iter().find(|r| r.sha256 == h).map(|r| r.id));

    let (badge_text, badge_color) = if !app.live_exists {
        ("NOT FOUND".to_owned(), Color::Red)
    } else if let Some(id) = active_match {
        (format!("ACTIVE #{id}"), Color::Green)
    } else {
        ("UNSAVED".to_owned(), Color::Yellow)
    };

    let live_stats = match &app.live_meta {
        Some(m) => format!(
            "Diff: {} | Round: {} | Lv: {} | Coins: {} | Souls: {} | Saved: {}",
            m.difficulty.as_deref().unwrap_or("?"),
            opt_i32(m.clear_round_index),
            opt_i32(m.player_level),
            opt_i32(m.coins),
            opt_i32(m.unique_souls_count),
            m.last_saved_time.as_deref().unwrap_or("?"),
        ),
        None if app.live_exists => "Unable to parse live GVAS metadata".to_owned(),
        None => format!(
            "Save dir: {}",
            app.save_dir
                .as_ref()
                .map_or_else(|| "(not set)".to_owned(), |p| p.display().to_string())
        ),
    };

    let lines = vec![
        Line::from(vec![
            Span::styled(
                format!(" {GAME_TITLE} — Save Manager "),
                Style::default()
                    .fg(Color::Cyan)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!(
                "| Platform: {} | AppID: {STEAM_APP_ID}",
                platform::platform_name()
            )),
        ]),
        Line::from(vec![
            Span::raw(" Live: "),
            Span::styled(
                format!("[{badge_text}]"),
                Style::default()
                    .fg(badge_color)
                    .add_modifier(Modifier::BOLD),
            ),
            Span::raw(format!("  {live_stats}")),
        ]),
    ];

    let header = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray)),
    );
    frame.render_widget(header, area);
}

fn draw_table(frame: &mut Frame<'_>, area: Rect, app: &mut App) {
    let header = Row::new(vec![
        Cell::from("ID"),
        Cell::from("Status"),
        Cell::from("In-Game Saved"),
        Cell::from("Diff"),
        Cell::from("Rnd"),
        Cell::from("Lv"),
        Cell::from("Coins"),
        Cell::from("Note"),
    ])
    .style(
        Style::default()
            .fg(Color::Yellow)
            .add_modifier(Modifier::BOLD),
    );

    let live_hash = app.live_hash.as_deref();
    let rows: Vec<Row<'_>> = app
        .saves
        .iter()
        .map(|rec| {
            let is_active = live_hash == Some(rec.sha256.as_str());
            let (status, status_style) = if is_active {
                (
                    "ACTIVE",
                    Style::default()
                        .fg(Color::Green)
                        .add_modifier(Modifier::BOLD),
                )
            } else if rec.is_auto_backup {
                ("AUTO", Style::default().fg(Color::Cyan))
            } else {
                ("", Style::default())
            };

            let saved = rec
                .last_saved_time
                .as_deref()
                .unwrap_or(rec.created_at.as_str());
            let diff = rec.difficulty.as_deref().unwrap_or("-");

            Row::new(vec![
                Cell::from(rec.id.to_string()),
                Cell::from(status).style(status_style),
                Cell::from(saved.to_owned()),
                Cell::from(diff.to_owned()),
                Cell::from(opt_i32(rec.clear_round_index)),
                Cell::from(opt_i32(rec.player_level)),
                Cell::from(opt_i32(rec.coins)),
                Cell::from(rec.note.clone()),
            ])
        })
        .collect();

    let widths = [
        Constraint::Length(4),
        Constraint::Length(7),
        Constraint::Length(19),
        Constraint::Length(7),
        Constraint::Length(4),
        Constraint::Length(3),
        Constraint::Length(6),
        Constraint::Min(10),
    ];

    let title = format!(" Backups ({}) ", app.saves.len());
    let table = Table::new(rows, widths)
        .header(header)
        .block(
            Block::default()
                .title(title)
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Blue)),
        )
        .row_highlight_style(
            Style::default()
                .bg(Color::DarkGray)
                .fg(Color::White)
                .add_modifier(Modifier::BOLD),
        )
        .highlight_symbol("> ");

    if app.saves.is_empty() {
        let empty = Paragraph::new(vec![
            Line::from(""),
            Line::from("  No backups stored yet."),
            Line::from("  Press [b] to back up your current GameData.sav."),
        ])
        .block(
            Block::default()
                .title(" Backups (0) ")
                .borders(Borders::ALL)
                .border_style(Style::default().fg(Color::Blue)),
        );
        frame.render_widget(empty, area);
    } else {
        frame.render_stateful_widget(table, area, &mut app.table_state);
    }
}

fn draw_details(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let block = Block::default()
        .title(" Selected Backup Details ")
        .borders(Borders::ALL)
        .border_style(Style::default().fg(Color::Magenta));

    let Some(rec) = app.selected_save() else {
        let p = Paragraph::new("\n  Select a backup to inspect its stats.")
            .block(block)
            .wrap(Wrap { trim: false });
        frame.render_widget(p, area);
        return;
    };

    let is_active = app.live_hash.as_deref() == Some(rec.sha256.as_str());
    let short_sha = rec.sha256.get(..16).unwrap_or(&rec.sha256);

    let mut lines = vec![
        kv_line(
            "Slot",
            &format!("#{}{}", rec.id, if is_active { " [ACTIVE]" } else { "" }),
        ),
        kv_line(
            "Note",
            if rec.note.is_empty() {
                "(none)"
            } else {
                &rec.note
            },
        ),
        kv_line(
            "In-Game Saved",
            rec.last_saved_time.as_deref().unwrap_or("?"),
        ),
        kv_line("Backed Up", &format!("{} UTC", rec.created_at)),
        Line::from(""),
        kv_line("Difficulty", rec.difficulty.as_deref().unwrap_or("?")),
        kv_line(
            "Round / Lv",
            &format!(
                "{} / {} (Wins: {})",
                opt_i32(rec.clear_round_index),
                opt_i32(rec.game_level),
                opt_i32(rec.level_win_count)
            ),
        ),
        kv_line(
            "Player / XP",
            &format!(
                "Lv {} ({} XP)",
                opt_i32(rec.player_level),
                opt_i32(rec.total_xp)
            ),
        ),
        kv_line(
            "Coins / LP",
            &format!("{} / {}", opt_i32(rec.coins), opt_i32(rec.lp)),
        ),
        kv_line("Alcohol Max", &opt_i32(rec.alcohol_max)),
        kv_line(
            "Souls",
            &format!(
                "{} unique ({} total)",
                opt_i32(rec.unique_souls_count),
                opt_i32(rec.total_souls_count)
            ),
        ),
        kv_line(
            "Drinks/Ends",
            &format!(
                "{} drinks, {} endings",
                opt_i32(rec.unlocked_drinks_count),
                opt_i32(rec.achieved_endings_count)
            ),
        ),
        kv_line(
            "Key Items",
            if rec.owned_key_items.is_empty() {
                "(none)"
            } else {
                &rec.owned_key_items
            },
        ),
    ];

    if let Some(in_prog) = rec.search_in_progress {
        lines.push(kv_line(
            "Search State",
            &format!(
                "active={in_prog}, alc={}, rem={}/{}",
                opt_i32(rec.search_player_alcohol),
                opt_i32(rec.search_remaining_count),
                opt_i32(rec.search_max_count),
            ),
        ));
    }

    lines.push(Line::from(""));
    lines.push(kv_line(
        "File",
        &format!("{} ({} B)", rec.filename, rec.file_size),
    ));
    lines.push(kv_line("SHA-256", &format!("{short_sha}...")));
    lines.push(kv_line("Save Ver", &opt_i32(rec.save_data_version)));

    let p = Paragraph::new(lines).block(block).wrap(Wrap { trim: true });
    frame.render_widget(p, area);
}

fn draw_footer(frame: &mut Frame<'_>, area: Rect, app: &App) {
    let status_style = if app.status_is_error {
        Style::default().fg(Color::Red).add_modifier(Modifier::BOLD)
    } else {
        Style::default().fg(Color::Green)
    };

    let keys = Line::from(vec![
        Span::styled(" [b]", Style::default().fg(Color::Yellow)),
        Span::raw(" Backup  "),
        Span::styled("[Enter/l]", Style::default().fg(Color::Yellow)),
        Span::raw(" Load  "),
        Span::styled("[e]", Style::default().fg(Color::Yellow)),
        Span::raw(" Edit note  "),
        Span::styled("[d]", Style::default().fg(Color::Yellow)),
        Span::raw(" Delete  "),
        Span::styled("[r]", Style::default().fg(Color::Yellow)),
        Span::raw(" Refresh  "),
        Span::styled("[p]", Style::default().fg(Color::Yellow)),
        Span::raw(" Save dir  "),
        Span::styled("[q]", Style::default().fg(Color::Yellow)),
        Span::raw(" Quit"),
    ]);

    let lines = vec![
        Line::from(vec![
            Span::raw(" "),
            Span::styled(&app.status_msg, status_style),
        ]),
        keys,
    ];

    let footer = Paragraph::new(lines).block(
        Block::default()
            .borders(Borders::ALL)
            .border_style(Style::default().fg(Color::DarkGray)),
    );
    frame.render_widget(footer, area);
}

fn draw_modal(frame: &mut Frame<'_>, area: Rect, modal: &Modal) {
    match modal {
        Modal::GameRunning { processes, pending } => {
            let popup = centered_rect(76, 14, area);
            frame.render_widget(Clear, popup);

            let is_startup = matches!(pending, PendingAction::Startup);

            let mut lines = vec![
                Line::from(Span::styled(
                    format!("{GAME_TITLE} is currently running!"),
                    Style::default().fg(Color::Red).add_modifier(Modifier::BOLD),
                )),
                Line::from(""),
                Line::from("Detected process(es):"),
            ];
            for proc_info in processes.iter().take(3) {
                lines.push(Line::from(format!("  - {proc_info}")));
            }
            lines.push(Line::from(""));
            if is_startup {
                lines.push(Line::from(
                    "You can continue to browse and create backups, but restoring saves is blocked until the game is closed.",
                ));
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "[Enter] Re-check   [c] Continue (backups only)   [Esc/q] Quit",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )));
            } else {
                lines.push(Line::from(
                    "Restoring saves while the game is running can corrupt or overwrite progress. Please close the game first.",
                ));
                lines.push(Line::from(""));
                lines.push(Line::from(Span::styled(
                    "[Enter] I closed the game (re-check)   [Esc/q] Cancel",
                    Style::default()
                        .fg(Color::Yellow)
                        .add_modifier(Modifier::BOLD),
                )));
            }

            let p = Paragraph::new(lines)
                .block(
                    Block::default()
                        .title(" WARNING: Game Running ")
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Red)),
                )
                .wrap(Wrap { trim: true });
            frame.render_widget(p, popup);
        }
        Modal::Input {
            title,
            prompt,
            value,
            ..
        } => {
            let popup = centered_rect(76, 9, area);
            frame.render_widget(Clear, popup);

            let lines = vec![
                Line::from(prompt.as_str()),
                Line::from(""),
                Line::from(vec![
                    Span::styled("> ", Style::default().fg(Color::Cyan)),
                    Span::styled(
                        format!("{value}_"),
                        Style::default()
                            .fg(Color::White)
                            .add_modifier(Modifier::BOLD),
                    ),
                ]),
                Line::from(""),
                Line::from(Span::styled(
                    "[Enter] Confirm   [Esc] Cancel",
                    Style::default().fg(Color::DarkGray),
                )),
            ];

            let p = Paragraph::new(lines)
                .block(
                    Block::default()
                        .title(format!(" {title} "))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(Color::Cyan)),
                )
                .wrap(Wrap { trim: false });
            frame.render_widget(p, popup);
        }
        Modal::Confirm {
            title,
            lines,
            danger,
            ..
        } => {
            let height = u16::try_from(lines.len().saturating_add(5)).unwrap_or(11);
            let popup = centered_rect(72, height.max(9), area);
            frame.render_widget(Clear, popup);

            let border_color = if *danger { Color::Red } else { Color::Yellow };
            let mut content: Vec<Line<'_>> =
                lines.iter().map(|s| Line::from(s.as_str())).collect();
            content.push(Line::from(""));
            content.push(Line::from(Span::styled(
                "[y/Enter] Confirm   [n/Esc] Cancel",
                Style::default()
                    .fg(border_color)
                    .add_modifier(Modifier::BOLD),
            )));

            let p = Paragraph::new(content)
                .block(
                    Block::default()
                        .title(format!(" {title} "))
                        .borders(Borders::ALL)
                        .border_style(Style::default().fg(border_color)),
                )
                .wrap(Wrap { trim: true });
            frame.render_widget(p, popup);
        }
    }
}

fn kv_line<'a>(label: &'a str, value: &str) -> Line<'a> {
    Line::from(vec![
        Span::styled(format!(" {label:<13}: "), Style::default().fg(Color::Gray)),
        Span::raw(value.to_owned()),
    ])
}

fn opt_i32(val: Option<i32>) -> String {
    val.map_or_else(|| "-".to_owned(), |v| v.to_string())
}

fn centered_rect(percent_x: u16, height: u16, area: Rect) -> Rect {
    let clamped_height = height.min(area.height);
    let vertical_pad = area.height.saturating_sub(clamped_height) / 2;
    let vertical = Layout::default()
        .direction(Direction::Vertical)
        .constraints([
            Constraint::Length(vertical_pad),
            Constraint::Length(clamped_height),
            Constraint::Min(0),
        ])
        .split(area);

    let mid_v = vertical.get(1).copied().unwrap_or(area);
    let horizontal = Layout::default()
        .direction(Direction::Horizontal)
        .constraints([
            Constraint::Percentage((100_u16.saturating_sub(percent_x)) / 2),
            Constraint::Percentage(percent_x),
            Constraint::Percentage((100_u16.saturating_sub(percent_x)) / 2),
        ])
        .split(mid_v);

    horizontal.get(1).copied().unwrap_or(mid_v)
}
