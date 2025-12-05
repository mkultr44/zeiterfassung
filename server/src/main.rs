use std::env;
use std::path::Path;
use std::sync::{Arc, Mutex};

use axum::extract::{Path as AxumPath, Query, State};
use axum::http::StatusCode;
use axum::response::{IntoResponse, Response};
use axum::routing::{get, post, put};
use axum::{Json, Router};
use chrono::Utc;
use rusqlite::{params, Connection, OptionalExtension};
use serde::{Deserialize, Serialize};
use thiserror::Error;
use tokio::signal;
use tower_http::cors::{Any, CorsLayer};
use tower_http::trace::TraceLayer;
use tracing::{error, info};
use tracing_subscriber::EnvFilter;

#[derive(Clone)]
struct AppState {
    db: Arc<Mutex<Connection>>,
}

#[derive(Debug, Deserialize)]
struct SwipeRequest {
    card_id: String,
}

#[derive(Debug, Serialize)]
struct SwipeResponse {
    status: SwipeStatus,
    entry: Entry,
}

#[derive(Debug, Serialize)]
#[serde(rename_all = "lowercase")]
enum SwipeStatus {
    Started,
    Stopped,
}

#[derive(Debug, Serialize, Clone)]
struct Entry {
    id: i64,
    card_id: String,
    label: Option<String>,
    start_time: String,
    end_time: Option<String>,
}

#[derive(Debug, Serialize)]
struct Card {
    card_id: String,
    label: Option<String>,
}

#[derive(Debug, Deserialize)]
struct ListEntriesParams {
    limit: Option<u32>,
}

#[derive(Debug, Deserialize)]
struct UpsertCardPayload {
    label: Option<String>,
}

#[derive(Debug, Error)]
enum AppError {
    #[error("validierungsfehler: {0}")]
    Validation(String),
    #[error("element nicht gefunden")]
    NotFound,
    #[error("datenbanksperre")]
    Poison,
    #[error(transparent)]
    Database(#[from] rusqlite::Error),
    #[error("interner fehler: {0}")]
    Internal(String),
}

type AppResult<T> = Result<T, AppError>;

impl IntoResponse for AppError {
    fn into_response(self) -> Response {
        let status = match self {
            AppError::Validation(_) => StatusCode::BAD_REQUEST,
            AppError::NotFound => StatusCode::NOT_FOUND,
            AppError::Poison | AppError::Database(_) | AppError::Internal(_) => {
                StatusCode::INTERNAL_SERVER_ERROR
            }
        };

        if !matches!(self, AppError::Validation(_) | AppError::NotFound) {
            error!(error = ?self, "request failed");
        }

        (status, self.to_string()).into_response()
    }
}

#[tokio::main]
async fn main() -> anyhow::Result<()> {
    init_tracing();

    let config = AppConfig::from_env();
    let connection = init_db(&config.db_path)?;
    let state = AppState {
        db: Arc::new(Mutex::new(connection)),
    };

    let app = Router::new()
        .route("/health", get(health))
        .route("/api/swipe", post(handle_swipe))
        .route("/api/entries", get(list_entries))
        .route("/api/cards", get(list_cards))
        .route("/api/cards/:card_id", put(upsert_card))
        .with_state(state)
        .layer(
            CorsLayer::new()
                .allow_origin(Any)
                .allow_methods(Any)
                .allow_headers(Any),
        )
        .layer(TraceLayer::new_for_http());

    info!("listening on {}", config.bind_addr);
    let listener = tokio::net::TcpListener::bind(&config.bind_addr).await?;
    axum::serve(listener, app)
        .with_graceful_shutdown(shutdown_signal())
        .await?;

    Ok(())
}

fn init_tracing() {
    tracing_subscriber::fmt()
        .with_env_filter(EnvFilter::from_default_env())
        .with_target(false)
        .compact()
        .init();
}

fn init_db(path: &str) -> anyhow::Result<Connection> {
    if let Some(parent) = Path::new(path).parent() {
        std::fs::create_dir_all(parent)?;
    }

    let conn = Connection::open(path)?;
    conn.execute_batch(
        r#"
        PRAGMA foreign_keys = ON;
        PRAGMA journal_mode = WAL;
        CREATE TABLE IF NOT EXISTS cards (
            card_id TEXT PRIMARY KEY,
            label TEXT
        );
        CREATE TABLE IF NOT EXISTS time_entries (
            id INTEGER PRIMARY KEY AUTOINCREMENT,
            card_id TEXT NOT NULL,
            start_time TEXT NOT NULL,
            end_time TEXT,
            FOREIGN KEY(card_id) REFERENCES cards(card_id)
        );
        CREATE INDEX IF NOT EXISTS idx_time_entries_card_open ON time_entries(card_id, end_time);
        "#,
    )?;

    Ok(conn)
}

async fn shutdown_signal() {
    let ctrl_c = async {
        signal::ctrl_c()
            .await
            .expect("failed to install CTRL+C handler");
    };

    #[cfg(unix)]
    let terminate = async {
        signal::unix::signal(signal::unix::SignalKind::terminate())
            .expect("failed to install signal handler")
            .recv()
            .await;
    };

    #[cfg(not(unix))]
    let terminate = std::future::pending::<()>();

    tokio::select! {
        _ = ctrl_c => {},
        _ = terminate => {},
    }
}

async fn health() -> &'static str {
    "ok"
}

async fn handle_swipe(
    State(state): State<AppState>,
    Json(payload): Json<SwipeRequest>,
) -> AppResult<Json<SwipeResponse>> {
    let card_id = payload.card_id.trim();
    if card_id.is_empty() {
        return Err(AppError::Validation("Kartennummer fehlt".into()));
    }

    let mut conn = state.db.lock().map_err(|_| AppError::Poison)?;
    let response = swipe(&mut conn, card_id)?;
    Ok(Json(response))
}

fn swipe(conn: &mut Connection, card_id: &str) -> AppResult<SwipeResponse> {
    let now = Utc::now().to_rfc3339();

    conn.execute(
        "INSERT OR IGNORE INTO cards (card_id) VALUES (?1)",
        params![card_id],
    )?;

    let mut stmt = conn.prepare(
        "SELECT id, start_time FROM time_entries WHERE card_id = ?1 AND end_time IS NULL ORDER BY start_time DESC LIMIT 1",
    )?;
    let open_entry = stmt
        .query_row(params![card_id], |row| {
            Ok((row.get::<_, i64>(0)?, row.get::<_, String>(1)?))
        })
        .optional()?;

    if let Some((entry_id, start_time)) = open_entry {
        conn.execute(
            "UPDATE time_entries SET end_time = ?1 WHERE id = ?2",
            params![now, entry_id],
        )?;

        let entry = Entry {
            id: entry_id,
            card_id: card_id.to_string(),
            label: get_label(conn, card_id)?,
            start_time,
            end_time: Some(now),
        };

        return Ok(SwipeResponse {
            status: SwipeStatus::Stopped,
            entry,
        });
    }

    conn.execute(
        "INSERT INTO time_entries (card_id, start_time) VALUES (?1, ?2)",
        params![card_id, now],
    )?;
    let entry = Entry {
        id: conn.last_insert_rowid(),
        card_id: card_id.to_string(),
        label: get_label(conn, card_id)?,
        start_time: now,
        end_time: None,
    };

    Ok(SwipeResponse {
        status: SwipeStatus::Started,
        entry,
    })
}

fn get_label(conn: &Connection, card_id: &str) -> AppResult<Option<String>> {
    conn.query_row(
        "SELECT label FROM cards WHERE card_id = ?1",
        params![card_id],
        |row| row.get::<_, Option<String>>(0),
    )
    .optional()
    .map_err(AppError::from)
}

async fn list_entries(
    State(state): State<AppState>,
    Query(params): Query<ListEntriesParams>,
) -> AppResult<Json<Vec<Entry>>> {
    let mut conn = state.db.lock().map_err(|_| AppError::Poison)?;
    let limit = params.limit.unwrap_or(200).min(1000) as i64;

    let mut stmt = conn.prepare(
        "SELECT e.id, e.card_id, c.label, e.start_time, e.end_time
         FROM time_entries e
         LEFT JOIN cards c ON c.card_id = e.card_id
         ORDER BY e.start_time DESC
         LIMIT ?1",
    )?;

    let rows = stmt.query_map(params![limit], |row| {
        Ok(Entry {
            id: row.get(0)?,
            card_id: row.get(1)?,
            label: row.get::<_, Option<String>>(2)?,
            start_time: row.get(3)?,
            end_time: row.get::<_, Option<String>>(4)?,
        })
    })?;

    let mut entries = Vec::new();
    for row in rows {
        entries.push(row?);
    }

    Ok(Json(entries))
}

async fn list_cards(State(state): State<AppState>) -> AppResult<Json<Vec<Card>>> {
    let mut conn = state.db.lock().map_err(|_| AppError::Poison)?;
    let mut stmt = conn.prepare("SELECT card_id, label FROM cards ORDER BY card_id")?;
    let rows = stmt.query_map([], |row| {
        Ok(Card {
            card_id: row.get(0)?,
            label: row.get::<_, Option<String>>(1)?,
        })
    })?;

    let mut cards = Vec::new();
    for row in rows {
        cards.push(row?);
    }

    Ok(Json(cards))
}

async fn upsert_card(
    State(state): State<AppState>,
    AxumPath(card_id): AxumPath<String>,
    Json(payload): Json<UpsertCardPayload>,
) -> AppResult<Json<Card>> {
    let trimmed_id = card_id.trim();
    if trimmed_id.is_empty() {
        return Err(AppError::Validation(
            "Kartennummer darf nicht leer sein".into(),
        ));
    }

    let mut conn = state.db.lock().map_err(|_| AppError::Poison)?;
    let label = payload.label.clone();
    conn.execute(
        "INSERT INTO cards (card_id, label) VALUES (?1, ?2)
         ON CONFLICT(card_id) DO UPDATE SET label = excluded.label",
        params![trimmed_id, label.clone()],
    )?;

    Ok(Json(Card {
        card_id: trimmed_id.to_string(),
        label,
    }))
}

struct AppConfig {
    bind_addr: String,
    db_path: String,
}

impl AppConfig {
    fn from_env() -> Self {
        let bind_addr = env::var("HUTHCARD_BIND").unwrap_or_else(|_| "0.0.0.0:8080".into());
        let db_path =
            env::var("HUTHCARD_DB_PATH").unwrap_or_else(|_| "/opt/huthcard/huthcard.db".into());

        Self { bind_addr, db_path }
    }
}
