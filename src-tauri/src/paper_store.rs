use std::{
    collections::HashSet,
    fmt, fs,
    fs::File,
    io::Read,
    path::{Path, PathBuf},
    sync::Mutex,
    time::{SystemTime, UNIX_EPOCH},
};

use rusqlite::{Connection, OptionalExtension, params};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use uuid::Uuid;

const FULL_CONTEXT_CHAR_LIMIT: usize = 120_000;
const CHUNK_CHAR_LIMIT: usize = 1_800;
const CHUNK_OVERLAP_CHARS: usize = 180;

#[derive(Debug, Clone, Serialize)]
pub struct PaperError {
    pub code: String,
    pub message: String,
}

impl PaperError {
    fn new(code: impl Into<String>, message: impl Into<String>) -> Self {
        Self {
            code: code.into(),
            message: message.into(),
        }
    }
}

impl fmt::Display for PaperError {
    fn fmt(&self, formatter: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(formatter, "{}: {}", self.code, self.message)
    }
}

impl std::error::Error for PaperError {}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperPageInput {
    pub page_no: usize,
    pub width: f32,
    pub height: f32,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct OutlineInput {
    pub title: String,
    pub page_no: usize,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct FigureInput {
    pub id: String,
    pub page_no: usize,
    pub label: String,
    pub caption: String,
    pub bbox: Option<[f32; 4]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperPage {
    pub page_no: usize,
    pub width: f32,
    pub height: f32,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperDocument {
    pub id: String,
    pub title: String,
    pub source_path: String,
    pub page_count: usize,
    pub char_count: usize,
    pub indexed: bool,
    pub text_layer: bool,
    pub thread_id: Option<String>,
    pub pages: Vec<PaperPage>,
    pub outline: Vec<OutlineInput>,
    pub figures: Vec<FigureInput>,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RegisterPaperContent {
    pub paper_id: String,
    pub title: String,
    pub text_layer: bool,
    pub pages: Vec<PaperPageInput>,
    #[serde(default)]
    pub outline: Vec<OutlineInput>,
    #[serde(default)]
    pub figures: Vec<FigureInput>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SearchHit {
    pub chunk_id: i64,
    pub page_start: usize,
    pub page_end: usize,
    pub section: String,
    pub text: String,
    pub rank: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct PaperContext {
    pub paper_id: String,
    pub title: String,
    pub page_count: usize,
    pub char_count: usize,
    pub full_text_included: bool,
    pub coverage_label: String,
    pub context: String,
    pub context_file_content: String,
    pub context_file_name: String,
}

#[derive(Debug, Clone, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct NewAnnotation {
    pub paper_id: String,
    pub page_no: usize,
    pub rects: Vec<[f32; 4]>,
    pub text: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct AnnotationRecord {
    pub id: String,
    pub paper_id: String,
    pub page_no: usize,
    pub rects: Vec<[f32; 4]>,
    pub text: String,
    pub created_at: i64,
}

#[derive(Debug, Clone, Serialize, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct CachedTranslation {
    pub text: String,
    pub provider: String,
}

#[derive(Debug, Default, Serialize, Deserialize)]
struct PaperMetadata {
    #[serde(default)]
    outline: Vec<OutlineInput>,
    #[serde(default)]
    figures: Vec<FigureInput>,
}

pub struct PaperStore {
    root: PathBuf,
    connection: Mutex<Connection>,
}

impl PaperStore {
    pub fn open(root: &Path) -> Result<Self, PaperError> {
        fs::create_dir_all(root.join("papers")).map_err(io_error)?;
        let connection = Connection::open(root.join("scibento.db")).map_err(sql_error)?;
        connection
            .busy_timeout(std::time::Duration::from_secs(5))
            .map_err(sql_error)?;
        connection
            .pragma_update(None, "journal_mode", "WAL")
            .map_err(sql_error)?;
        connection
            .pragma_update(None, "foreign_keys", "ON")
            .map_err(sql_error)?;
        initialize_schema(&connection)?;
        Ok(Self {
            root: root.to_path_buf(),
            connection: Mutex::new(connection),
        })
    }

    pub fn import_paper(&self, source: &Path) -> Result<PaperDocument, PaperError> {
        let extension = source
            .extension()
            .and_then(|value| value.to_str())
            .unwrap_or_default();
        if !extension.eq_ignore_ascii_case("pdf") {
            return Err(PaperError::new("invalid_pdf", "请选择 PDF 文件"));
        }

        let mut source_file = File::open(source).map_err(|error| {
            PaperError::new(
                "pdf_open_failed",
                format!("无法打开 PDF：{}（{error}）", source.display()),
            )
        })?;
        let mut header = [0u8; 5];
        source_file
            .read_exact(&mut header)
            .map_err(|_| PaperError::new("invalid_pdf", "文件为空或不是有效的 PDF"))?;
        if &header != b"%PDF-" {
            return Err(PaperError::new("invalid_pdf", "文件头不是 PDF 格式"));
        }

        let id = sha256_file(source).map_err(io_error)?;
        let paper_directory = self.root.join("papers").join(&id);
        fs::create_dir_all(&paper_directory).map_err(io_error)?;
        let destination = paper_directory.join("source.pdf");
        if !destination.exists() {
            fs::copy(source, &destination).map_err(io_error)?;
        }
        let destination = fs::canonicalize(&destination).map_err(io_error)?;

        let title = source
            .file_stem()
            .and_then(|value| value.to_str())
            .unwrap_or("Untitled paper")
            .trim()
            .to_owned();
        let now = unix_timestamp();
        let connection = self.connection.lock().map_err(lock_error)?;
        connection
            .execute(
                "INSERT INTO papers (
                    id, title, source_path, page_count, char_count, text_layer,
                    metadata_json, created_at
                 ) VALUES (?1, ?2, ?3, 0, 0, 0, '{}', ?4)
                 ON CONFLICT(id) DO UPDATE SET source_path = excluded.source_path",
                params![id, title, destination.to_string_lossy().to_string(), now],
            )
            .map_err(sql_error)?;
        drop(connection);
        self.get_paper(&id)?
            .ok_or_else(|| PaperError::new("paper_not_found", "导入后无法读取论文"))
    }

    pub fn register_content(
        &self,
        input: RegisterPaperContent,
    ) -> Result<PaperDocument, PaperError> {
        let mut pages = input.pages;
        pages.sort_by_key(|page| page.page_no);
        let char_count = pages
            .iter()
            .map(|page| page.text.chars().count())
            .sum::<usize>();
        let page_count = pages.len();
        let markdown = build_paper_markdown(&input.title, &pages);
        let paper_directory = self.root.join("papers").join(&input.paper_id);
        fs::create_dir_all(&paper_directory).map_err(io_error)?;
        fs::write(paper_directory.join("paper.md"), &markdown).map_err(io_error)?;
        let metadata = PaperMetadata {
            outline: input.outline,
            figures: input.figures,
        };
        let metadata_json = serde_json::to_string(&metadata)
            .map_err(|error| PaperError::new("metadata_encode", error.to_string()))?;

        let mut connection = self.connection.lock().map_err(lock_error)?;
        let transaction = connection.transaction().map_err(sql_error)?;
        let changed = transaction
            .execute(
                "UPDATE papers
                 SET title = ?2, page_count = ?3, char_count = ?4,
                     text_layer = ?5, metadata_json = ?6, indexed_at = ?7
                 WHERE id = ?1",
                params![
                    input.paper_id,
                    input.title,
                    page_count as i64,
                    char_count as i64,
                    input.text_layer as i64,
                    metadata_json,
                    unix_timestamp()
                ],
            )
            .map_err(sql_error)?;
        if changed == 0 {
            return Err(PaperError::new("paper_not_found", "论文记录不存在"));
        }

        transaction
            .execute(
                "DELETE FROM chunks WHERE paper_id = ?1",
                params![input.paper_id],
            )
            .map_err(sql_error)?;
        transaction
            .execute(
                "DELETE FROM chunks_fts WHERE paper_id = ?1",
                params![input.paper_id],
            )
            .map_err(sql_error)?;
        transaction
            .execute(
                "DELETE FROM pages WHERE paper_id = ?1",
                params![input.paper_id],
            )
            .map_err(sql_error)?;

        for page in &pages {
            transaction
                .execute(
                    "INSERT INTO pages (paper_id, page_no, width, height, text)
                     VALUES (?1, ?2, ?3, ?4, ?5)",
                    params![
                        input.paper_id,
                        page.page_no as i64,
                        page.width as f64,
                        page.height as f64,
                        page.text
                    ],
                )
                .map_err(sql_error)?;

            for (char_start, char_end, text) in chunk_page_text(&page.text) {
                transaction
                    .execute(
                        "INSERT INTO chunks (
                            paper_id, page_start, page_end, section, text,
                            char_start, char_end
                         ) VALUES (?1, ?2, ?2, ?3, ?4, ?5, ?6)",
                        params![
                            input.paper_id,
                            page.page_no as i64,
                            format!("Page {}", page.page_no),
                            text,
                            char_start as i64,
                            char_end as i64
                        ],
                    )
                    .map_err(sql_error)?;
                let chunk_id = transaction.last_insert_rowid();
                let searchable = searchable_text(&text);
                transaction
                    .execute(
                        "INSERT INTO chunks_fts (paper_id, chunk_id, text)
                         VALUES (?1, ?2, ?3)",
                        params![input.paper_id, chunk_id.to_string(), searchable],
                    )
                    .map_err(sql_error)?;
            }
        }
        transaction.commit().map_err(sql_error)?;
        drop(connection);
        self.get_paper(&input.paper_id)?
            .ok_or_else(|| PaperError::new("paper_not_found", "注册后无法读取论文"))
    }

    pub fn get_paper(&self, paper_id: &str) -> Result<Option<PaperDocument>, PaperError> {
        let connection = self.connection.lock().map_err(lock_error)?;
        let row = connection
            .query_row(
                "SELECT title, source_path, page_count, char_count, text_layer,
                        thread_id, metadata_json, indexed_at
                 FROM papers WHERE id = ?1",
                params![paper_id],
                |row| {
                    Ok((
                        row.get::<_, String>(0)?,
                        row.get::<_, String>(1)?,
                        row.get::<_, i64>(2)? as usize,
                        row.get::<_, i64>(3)? as usize,
                        row.get::<_, i64>(4)? != 0,
                        row.get::<_, Option<String>>(5)?,
                        row.get::<_, String>(6)?,
                        row.get::<_, Option<i64>>(7)?,
                    ))
                },
            )
            .optional()
            .map_err(sql_error)?;
        let Some((
            title,
            source_path,
            page_count,
            char_count,
            text_layer,
            thread_id,
            metadata_json,
            indexed_at,
        )) = row
        else {
            return Ok(None);
        };
        let metadata: PaperMetadata = serde_json::from_str(&metadata_json).unwrap_or_default();
        let mut statement = connection
            .prepare(
                "SELECT page_no, width, height, text
                 FROM pages WHERE paper_id = ?1 ORDER BY page_no",
            )
            .map_err(sql_error)?;
        let pages = statement
            .query_map(params![paper_id], |row| {
                Ok(PaperPage {
                    page_no: row.get::<_, i64>(0)? as usize,
                    width: row.get::<_, f64>(1)? as f32,
                    height: row.get::<_, f64>(2)? as f32,
                    text: row.get(3)?,
                })
            })
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;

        Ok(Some(PaperDocument {
            id: paper_id.to_owned(),
            title,
            source_path,
            page_count,
            char_count,
            indexed: indexed_at.is_some(),
            text_layer,
            thread_id,
            pages,
            outline: metadata.outline,
            figures: metadata.figures,
        }))
    }

    pub fn search(
        &self,
        paper_id: &str,
        query: &str,
        limit: usize,
    ) -> Result<Vec<SearchHit>, PaperError> {
        let tokens = search_tokens(query);
        if tokens.is_empty() || limit == 0 {
            return Ok(Vec::new());
        }
        let fts_query = tokens
            .iter()
            .take(24)
            .map(|token| format!("\"{}\"", token.replace('"', "\"\"")))
            .collect::<Vec<_>>()
            .join(" OR ");
        let connection = self.connection.lock().map_err(lock_error)?;
        let mut statement = connection
            .prepare(
                "SELECT c.id, c.page_start, c.page_end, c.section, c.text,
                        bm25(chunks_fts) AS rank
                 FROM chunks_fts
                 JOIN chunks c ON c.id = CAST(chunks_fts.chunk_id AS INTEGER)
                 WHERE chunks_fts MATCH ?1 AND chunks_fts.paper_id = ?2
                 ORDER BY rank
                 LIMIT ?3",
            )
            .map_err(sql_error)?;
        let hits = statement
            .query_map(params![fts_query, paper_id, limit.min(50) as i64], |row| {
                Ok(SearchHit {
                    chunk_id: row.get(0)?,
                    page_start: row.get::<_, i64>(1)? as usize,
                    page_end: row.get::<_, i64>(2)? as usize,
                    section: row.get(3)?,
                    text: row.get(4)?,
                    rank: row.get(5)?,
                })
            })
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        Ok(hits)
    }

    pub fn get_context(&self, paper_id: &str, question: &str) -> Result<PaperContext, PaperError> {
        let paper = self
            .get_paper(paper_id)?
            .ok_or_else(|| PaperError::new("paper_not_found", "论文不存在"))?;
        let full_markdown = if paper.indexed {
            build_stored_paper_markdown(&paper.title, &paper.pages)
        } else {
            format!("# {}\n", paper.title)
        };

        if !paper.text_layer || paper.char_count == 0 {
            return Ok(PaperContext {
                paper_id: paper.id,
                title: paper.title,
                page_count: paper.page_count,
                char_count: paper.char_count,
                full_text_included: false,
                coverage_label: format!("扫描版 · 0/{} 页可检索文本", paper.page_count),
                context: "该 PDF 没有可提取的文本层，当前聊天无法读取正文。".to_owned(),
                context_file_content: full_markdown,
                context_file_name: "paper.md".to_owned(),
            });
        }

        if paper.char_count <= FULL_CONTEXT_CHAR_LIMIT {
            return Ok(PaperContext {
                paper_id: paper.id,
                title: paper.title,
                page_count: paper.page_count,
                char_count: paper.char_count,
                full_text_included: true,
                coverage_label: format!(
                    "全文直注 · {}/{} 页 · {} 字符",
                    paper.page_count, paper.page_count, paper.char_count
                ),
                context: full_markdown.clone(),
                context_file_content: full_markdown,
                context_file_name: "paper.md".to_owned(),
            });
        }

        let mut hits = self.search(&paper.id, question, 8)?;
        if hits.is_empty() {
            hits = self.first_chunks(&paper.id, 6)?;
        }
        let mut context = format!(
            "# 论文全文上下文\n\n标题：{}\n覆盖：全部 {}/{} 页均已建立本地索引，共 {} 字符。\n",
            paper.title, paper.page_count, paper.page_count, paper.char_count
        );
        context.push_str(
            "原文超过单次上下文直注上限；以下包含完整目录、图表信息和相关原文，完整正文保存在工作区 paper.md，可按需读取。\n\n",
        );
        if !paper.outline.is_empty() {
            context.push_str("## 目录\n\n");
            for item in &paper.outline {
                context.push_str(&format!("- {}（第 {} 页）\n", item.title, item.page_no));
            }
            context.push('\n');
        }
        if !paper.figures.is_empty() {
            context.push_str("## 图表\n\n");
            for figure in &paper.figures {
                context.push_str(&format!(
                    "- {}（第 {} 页）：{}\n",
                    figure.label, figure.page_no, figure.caption
                ));
            }
            context.push('\n');
        }
        if !hits.is_empty() {
            context.push_str("## 相关原文\n\n");
            for hit in &hits {
                context.push_str(&format!(
                    "### 第 {}-{} 页 · {}\n\n{}\n\n",
                    hit.page_start, hit.page_end, hit.section, hit.text
                ));
            }
        }
        let coverage_label = format!(
            "全文索引 · {}/{} 页 · {} 字符 · 命中 {} 段",
            paper.page_count,
            paper.page_count,
            paper.char_count,
            hits.len()
        );
        Ok(PaperContext {
            paper_id: paper.id,
            title: paper.title,
            page_count: paper.page_count,
            char_count: paper.char_count,
            full_text_included: false,
            coverage_label,
            context,
            context_file_content: full_markdown,
            context_file_name: "paper.md".to_owned(),
        })
    }

    pub fn set_thread_id(&self, paper_id: &str, thread_id: &str) -> Result<(), PaperError> {
        let connection = self.connection.lock().map_err(lock_error)?;
        connection
            .execute(
                "UPDATE papers SET thread_id = ?2 WHERE id = ?1",
                params![paper_id, thread_id],
            )
            .map_err(sql_error)?;
        Ok(())
    }

    pub fn get_thread_id(&self, paper_id: &str) -> Result<Option<String>, PaperError> {
        let connection = self.connection.lock().map_err(lock_error)?;
        connection
            .query_row(
                "SELECT thread_id FROM papers WHERE id = ?1",
                params![paper_id],
                |row| row.get(0),
            )
            .optional()
            .map_err(sql_error)
            .map(|value| value.flatten())
    }

    pub fn save_annotation(&self, input: NewAnnotation) -> Result<AnnotationRecord, PaperError> {
        let record = AnnotationRecord {
            id: Uuid::new_v4().to_string(),
            paper_id: input.paper_id,
            page_no: input.page_no,
            rects: input.rects,
            text: input.text,
            created_at: unix_timestamp(),
        };
        let rects_json = serde_json::to_string(&record.rects)
            .map_err(|error| PaperError::new("annotation_encode", error.to_string()))?;
        let connection = self.connection.lock().map_err(lock_error)?;
        connection
            .execute(
                "INSERT INTO annotations (
                    id, paper_id, page_no, rects_json, text, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
                params![
                    record.id,
                    record.paper_id,
                    record.page_no as i64,
                    rects_json,
                    record.text,
                    record.created_at
                ],
            )
            .map_err(sql_error)?;
        Ok(record)
    }

    pub fn list_annotations(&self, paper_id: &str) -> Result<Vec<AnnotationRecord>, PaperError> {
        let connection = self.connection.lock().map_err(lock_error)?;
        let mut statement = connection
            .prepare(
                "SELECT id, paper_id, page_no, rects_json, text, created_at
                 FROM annotations WHERE paper_id = ?1 ORDER BY created_at, id",
            )
            .map_err(sql_error)?;
        let records = statement
            .query_map(params![paper_id], |row| {
                let rects_json: String = row.get(3)?;
                let rects = serde_json::from_str::<Vec<[f32; 4]>>(&rects_json).unwrap_or_default();
                Ok(AnnotationRecord {
                    id: row.get(0)?,
                    paper_id: row.get(1)?,
                    page_no: row.get::<_, i64>(2)? as usize,
                    rects,
                    text: row.get(4)?,
                    created_at: row.get(5)?,
                })
            })
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)?;
        Ok(records)
    }

    pub fn put_cached_translation(
        &self,
        cache_key: &str,
        source_text: &str,
        translated_text: &str,
        provider: &str,
    ) -> Result<(), PaperError> {
        let connection = self.connection.lock().map_err(lock_error)?;
        connection
            .execute(
                "INSERT INTO translation_cache (
                    cache_key, source_text, translated_text, provider, created_at
                 ) VALUES (?1, ?2, ?3, ?4, ?5)
                 ON CONFLICT(cache_key) DO UPDATE SET
                    source_text = excluded.source_text,
                    translated_text = excluded.translated_text,
                    provider = excluded.provider,
                    created_at = excluded.created_at",
                params![
                    cache_key,
                    source_text,
                    translated_text,
                    provider,
                    unix_timestamp()
                ],
            )
            .map_err(sql_error)?;
        Ok(())
    }

    pub fn get_cached_translation(
        &self,
        cache_key: &str,
    ) -> Result<Option<CachedTranslation>, PaperError> {
        let connection = self.connection.lock().map_err(lock_error)?;
        connection
            .query_row(
                "SELECT translated_text, provider
                 FROM translation_cache WHERE cache_key = ?1",
                params![cache_key],
                |row| {
                    Ok(CachedTranslation {
                        text: row.get(0)?,
                        provider: row.get(1)?,
                    })
                },
            )
            .optional()
            .map_err(sql_error)
    }

    fn first_chunks(&self, paper_id: &str, limit: usize) -> Result<Vec<SearchHit>, PaperError> {
        let connection = self.connection.lock().map_err(lock_error)?;
        let mut statement = connection
            .prepare(
                "SELECT id, page_start, page_end, section, text
                 FROM chunks WHERE paper_id = ?1
                 ORDER BY page_start, id LIMIT ?2",
            )
            .map_err(sql_error)?;
        statement
            .query_map(params![paper_id, limit as i64], |row| {
                Ok(SearchHit {
                    chunk_id: row.get(0)?,
                    page_start: row.get::<_, i64>(1)? as usize,
                    page_end: row.get::<_, i64>(2)? as usize,
                    section: row.get(3)?,
                    text: row.get(4)?,
                    rank: 0.0,
                })
            })
            .map_err(sql_error)?
            .collect::<Result<Vec<_>, _>>()
            .map_err(sql_error)
    }
}

fn initialize_schema(connection: &Connection) -> Result<(), PaperError> {
    connection
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS papers (
                id TEXT PRIMARY KEY,
                title TEXT NOT NULL,
                source_path TEXT NOT NULL,
                page_count INTEGER NOT NULL DEFAULT 0,
                char_count INTEGER NOT NULL DEFAULT 0,
                text_layer INTEGER NOT NULL DEFAULT 0,
                metadata_json TEXT NOT NULL DEFAULT '{}',
                thread_id TEXT,
                created_at INTEGER NOT NULL,
                indexed_at INTEGER
             );
             CREATE TABLE IF NOT EXISTS pages (
                paper_id TEXT NOT NULL,
                page_no INTEGER NOT NULL,
                width REAL NOT NULL,
                height REAL NOT NULL,
                text TEXT NOT NULL,
                PRIMARY KEY (paper_id, page_no),
                FOREIGN KEY (paper_id) REFERENCES papers(id) ON DELETE CASCADE
             );
             CREATE TABLE IF NOT EXISTS chunks (
                id INTEGER PRIMARY KEY AUTOINCREMENT,
                paper_id TEXT NOT NULL,
                page_start INTEGER NOT NULL,
                page_end INTEGER NOT NULL,
                section TEXT NOT NULL,
                text TEXT NOT NULL,
                char_start INTEGER NOT NULL,
                char_end INTEGER NOT NULL,
                FOREIGN KEY (paper_id) REFERENCES papers(id) ON DELETE CASCADE
             );
             CREATE INDEX IF NOT EXISTS chunks_paper_idx ON chunks(paper_id, page_start);
             CREATE VIRTUAL TABLE IF NOT EXISTS chunks_fts USING fts5(
                paper_id UNINDEXED,
                chunk_id UNINDEXED,
                text
             );
             CREATE TABLE IF NOT EXISTS annotations (
                id TEXT PRIMARY KEY,
                paper_id TEXT NOT NULL,
                page_no INTEGER NOT NULL,
                rects_json TEXT NOT NULL,
                text TEXT NOT NULL,
                created_at INTEGER NOT NULL,
                FOREIGN KEY (paper_id) REFERENCES papers(id) ON DELETE CASCADE
             );
             CREATE TABLE IF NOT EXISTS translation_cache (
                cache_key TEXT PRIMARY KEY,
                source_text TEXT NOT NULL,
                translated_text TEXT NOT NULL,
                provider TEXT NOT NULL,
                created_at INTEGER NOT NULL
             );",
        )
        .map_err(sql_error)
}

fn build_paper_markdown(title: &str, pages: &[PaperPageInput]) -> String {
    let mut markdown = format!("# {}\n\n", title.trim());
    for page in pages {
        markdown.push_str(&format!("## Page {}\n\n", page.page_no));
        markdown.push_str(page.text.trim());
        markdown.push_str("\n\n");
    }
    markdown
}

fn build_stored_paper_markdown(title: &str, pages: &[PaperPage]) -> String {
    let mut markdown = format!("# {}\n\n", title.trim());
    for page in pages {
        markdown.push_str(&format!("## Page {}\n\n", page.page_no));
        markdown.push_str(page.text.trim());
        markdown.push_str("\n\n");
    }
    markdown
}

fn chunk_page_text(text: &str) -> Vec<(usize, usize, String)> {
    let chars = text.chars().collect::<Vec<_>>();
    if chars.is_empty() {
        return Vec::new();
    }
    let mut chunks = Vec::new();
    let mut start = 0usize;
    while start < chars.len() {
        let end = (start + CHUNK_CHAR_LIMIT).min(chars.len());
        let chunk = chars[start..end].iter().collect::<String>();
        if !chunk.trim().is_empty() {
            chunks.push((start, end, chunk));
        }
        if end == chars.len() {
            break;
        }
        start = end.saturating_sub(CHUNK_OVERLAP_CHARS);
    }
    chunks
}

fn searchable_text(text: &str) -> String {
    search_tokens(text).join(" ")
}

fn search_tokens(text: &str) -> Vec<String> {
    const STOP_WORDS: &[&str] = &[
        "a", "an", "and", "are", "as", "at", "be", "by", "for", "from", "in", "is", "it", "of",
        "on", "or", "that", "the", "this", "to", "was", "were", "with", "we", "you",
    ];
    let mut tokens = Vec::new();
    let mut seen = HashSet::new();
    let mut ascii = String::new();
    let mut cjk = Vec::new();

    let flush_ascii = |ascii: &mut String, tokens: &mut Vec<String>, seen: &mut HashSet<String>| {
        if ascii.len() >= 2 && !STOP_WORDS.contains(&ascii.as_str()) {
            let token = std::mem::take(ascii);
            if seen.insert(token.clone()) {
                tokens.push(token);
            }
        } else {
            ascii.clear();
        }
    };
    let flush_cjk = |cjk: &mut Vec<char>, tokens: &mut Vec<String>, seen: &mut HashSet<String>| {
        if cjk.len() == 1 {
            let token = cjk[0].to_string();
            if seen.insert(token.clone()) {
                tokens.push(token);
            }
        } else if cjk.len() > 1 {
            for pair in cjk.windows(2) {
                let token = pair.iter().collect::<String>();
                if seen.insert(token.clone()) {
                    tokens.push(token);
                }
            }
        }
        cjk.clear();
    };

    for character in text.chars() {
        if character.is_ascii_alphanumeric() {
            flush_cjk(&mut cjk, &mut tokens, &mut seen);
            ascii.push(character.to_ascii_lowercase());
        } else if is_cjk(character) {
            flush_ascii(&mut ascii, &mut tokens, &mut seen);
            cjk.push(character);
        } else {
            flush_ascii(&mut ascii, &mut tokens, &mut seen);
            flush_cjk(&mut cjk, &mut tokens, &mut seen);
        }
    }
    flush_ascii(&mut ascii, &mut tokens, &mut seen);
    flush_cjk(&mut cjk, &mut tokens, &mut seen);
    tokens
}

fn is_cjk(character: char) -> bool {
    matches!(
        character as u32,
        0x3400..=0x4DBF
            | 0x4E00..=0x9FFF
            | 0xF900..=0xFAFF
            | 0x20000..=0x2FA1F
    )
}

fn sha256_file(path: &Path) -> Result<String, std::io::Error> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buffer = [0u8; 64 * 1024];
    loop {
        let read = file.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        hasher.update(&buffer[..read]);
    }
    Ok(hex::encode(hasher.finalize()))
}

fn unix_timestamp() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs() as i64
}

fn io_error(error: std::io::Error) -> PaperError {
    PaperError::new("filesystem_error", error.to_string())
}

fn sql_error(error: rusqlite::Error) -> PaperError {
    PaperError::new("database_error", error.to_string())
}

fn lock_error<T>(error: std::sync::PoisonError<T>) -> PaperError {
    PaperError::new("store_lock_error", error.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{
        fs,
        path::PathBuf,
        time::{SystemTime, UNIX_EPOCH},
    };

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!(
                "scibento-paper-store-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn sample_pdf(root: &Path) -> PathBuf {
        let path = root.join("attention-is-all-you-need.pdf");
        fs::write(&path, b"%PDF-1.7\nsample fixture\n").unwrap();
        path
    }

    fn register_sample(store: &PaperStore, paper_id: &str, text: &str) {
        store
            .register_content(RegisterPaperContent {
                paper_id: paper_id.to_owned(),
                title: "Attention Is All You Need".to_owned(),
                text_layer: true,
                pages: vec![
                    PaperPageInput {
                        page_no: 1,
                        width: 612.0,
                        height: 792.0,
                        text: text.to_owned(),
                    },
                    PaperPageInput {
                        page_no: 2,
                        width: 612.0,
                        height: 792.0,
                        text: "The transformer uses multi-head self-attention and residual connections."
                            .to_owned(),
                    },
                ],
                outline: vec![OutlineInput {
                    title: "Method".to_owned(),
                    page_no: 2,
                }],
                figures: vec![FigureInput {
                    id: "figure-1".to_owned(),
                    page_no: 2,
                    label: "Figure 1".to_owned(),
                    caption: "The Transformer architecture.".to_owned(),
                    bbox: Some([72.0, 120.0, 512.0, 420.0]),
                }],
            })
            .unwrap();
    }

    #[test]
    fn import_deduplicates_pdf_by_content_hash() {
        let dir = TestDir::new();
        let store = PaperStore::open(&dir.0).unwrap();
        let source = sample_pdf(&dir.0);

        let first = store.import_paper(&source).unwrap();
        let second = store.import_paper(&source).unwrap();

        assert_eq!(first.id, second.id);
        assert_eq!(first.id.len(), 64);
        assert!(PathBuf::from(&first.source_path).exists());
        assert!(
            PathBuf::from(&first.source_path)
                .starts_with(fs::canonicalize(dir.0.join("papers")).unwrap())
        );
    }

    #[test]
    fn registration_builds_fts_index_and_retrieves_page_anchors() {
        let dir = TestDir::new();
        let store = PaperStore::open(&dir.0).unwrap();
        let paper = store.import_paper(&sample_pdf(&dir.0)).unwrap();
        register_sample(
            &store,
            &paper.id,
            "Transformer 模型通过自注意力理解长距离依赖。",
        );

        let hits = store
            .search(&paper.id, "self-attention 自注意力", 5)
            .unwrap();
        let document = store.get_paper(&paper.id).unwrap().unwrap();

        assert!(!hits.is_empty());
        assert!(hits.iter().any(|hit| hit.page_start == 1));
        assert_eq!(document.page_count, 2);
        assert_eq!(document.figures.len(), 1);
        assert!(document.indexed);
    }

    #[test]
    fn short_paper_context_includes_complete_document() {
        let dir = TestDir::new();
        let store = PaperStore::open(&dir.0).unwrap();
        let paper = store.import_paper(&sample_pdf(&dir.0)).unwrap();
        register_sample(&store, &paper.id, "First page full text about attention.");

        let context = store
            .get_context(&paper.id, "解释 transformer 的方法")
            .unwrap();

        assert!(context.full_text_included);
        assert!(
            context
                .context
                .contains("First page full text about attention.")
        );
        assert!(context.context.contains("multi-head self-attention"));
        assert!(context.coverage_label.contains("2/2"));
        assert!(context.context_file_content.contains("## Page 2"));
    }

    #[test]
    fn long_paper_context_is_fully_indexed_without_silent_truncation() {
        let dir = TestDir::new();
        let store = PaperStore::open(&dir.0).unwrap();
        let paper = store.import_paper(&sample_pdf(&dir.0)).unwrap();
        let mut long_text = "Transformer context filler sentence. ".repeat(5_000);
        long_text.push_str("The exact target passage explains sparse attention routing.");
        register_sample(&store, &paper.id, &long_text);

        let context = store
            .get_context(&paper.id, "sparse attention routing")
            .unwrap();

        assert!(!context.full_text_included);
        assert!(context.coverage_label.contains("2/2"));
        assert!(context.context.contains("sparse attention routing"));
        assert!(context.context.contains("Method"));
        assert!(
            context
                .context_file_content
                .contains("sparse attention routing")
        );
        assert!(context.context_file_content.len() > 100_000);
    }

    #[test]
    fn annotations_threads_and_translation_cache_persist() {
        let dir = TestDir::new();
        let store = PaperStore::open(&dir.0).unwrap();
        let paper = store.import_paper(&sample_pdf(&dir.0)).unwrap();
        register_sample(&store, &paper.id, "Text for persistence.");

        let annotation = store
            .save_annotation(NewAnnotation {
                paper_id: paper.id.clone(),
                page_no: 1,
                rects: vec![[0.1, 0.2, 0.3, 0.4]],
                text: "Text for persistence.".to_owned(),
            })
            .unwrap();
        store.set_thread_id(&paper.id, "thread-paper-1").unwrap();
        store
            .put_cached_translation("cache-key", "attention", "注意力", "codex")
            .unwrap();

        assert!(!annotation.id.is_empty());
        assert_eq!(store.list_annotations(&paper.id).unwrap().len(), 1);
        assert_eq!(
            store.get_thread_id(&paper.id).unwrap().as_deref(),
            Some("thread-paper-1")
        );
        assert_eq!(
            store
                .get_cached_translation("cache-key")
                .unwrap()
                .unwrap()
                .text,
            "注意力"
        );
    }
}
