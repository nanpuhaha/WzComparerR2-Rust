//! `wz-mcp` — `wz-app` 연산을 MCP 도구로 내보내는 stdio 서버 (ADR-0007, 이슈 #59).
//!
//! 도구는 손으로 쓰지 않는다. [`Registry`] 에서 MCP 표면이 켜진 연산마다 도구 하나를 만든다.
//! 연산 `node.list` 는 도구 `wz_node_list` 가 된다(MCP 도구 이름에는 `.` 를 쓰지 않는다).
//!
//! * stdout 은 프로토콜 전용이다. 진단은 stderr 로만 쓴다.
//! * 연산은 동기 함수라 `spawn_blocking` 에서 돌리고, 비용 등급마다 동시 실행 수를 제한한다.
//! * 클라이언트의 취소 알림은 연산의 취소 토큰으로 이어진다(협조적 취소).
//! * 결과는 `structuredContent` 와, 호환을 위해 같은 JSON 텍스트를 함께 보낸다(MCP 사양 권고).
//!   PNG 같은 산출물은 작으면 이미지 콘텐츠, 크면 `wz://artifact/{sha256}` 리소스 링크로 붙인다.

#![cfg_attr(test, allow(clippy::unwrap_used, clippy::expect_used, clippy::panic))]

use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use rmcp::model::{
    CallToolRequestParams, CallToolResponse, CallToolResult, ContentBlock, Implementation,
    InitializeResult, JsonObject, ListResourceTemplatesResult, ListResourcesResult,
    ListToolsResult, PaginatedRequestParams, ReadResourceRequestParams, ReadResourceResponse,
    ReadResourceResult, Resource, ResourceContents, ResourceTemplate, ServerCapabilities, Tool,
    ToolAnnotations,
};
use rmcp::service::RequestContext;
use rmcp::{ErrorData as McpError, RoleServer, ServerHandler, ServiceExt as _};
use serde_json::{json, Map, Value};
use tokio::sync::Semaphore;
use wz_app::{AppError, ArtifactPolicy, Cost, Effect, Engine, OpContext, OpDescription, Registry};

/// 서버 설정.
#[derive(Debug, Clone)]
pub struct Config {
    /// 기본 데이터 루트. 주면 `root` 입력을 생략할 수 있고 `wz://node/{path}` 를 읽을 수 있다.
    pub data_root: Option<PathBuf>,
    /// 산출물 디렉터리.
    pub artifact_dir: PathBuf,
}

/// 서버 실행 오류.
#[derive(Debug)]
pub struct ServeError(String);

impl std::fmt::Display for ServeError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for ServeError {}

/// stdio 로 MCP 서버를 돌린다. 클라이언트가 연결을 닫을 때까지 돌아오지 않는다.
///
/// # Errors
///
/// 런타임을 만들지 못하거나 초기화(핸드셰이크)에 실패하면 [`ServeError`].
pub fn run_stdio(config: Config) -> Result<(), ServeError> {
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|err| ServeError(format!("tokio 런타임을 만들지 못했다: {err}")))?;
    runtime.block_on(async move {
        let server = WzServer::new(config, Registry::builtin());
        let running = server
            .serve(rmcp::transport::stdio())
            .await
            .map_err(|err| ServeError(format!("MCP 초기화 실패: {err}")))?;
        running
            .waiting()
            .await
            .map_err(|err| ServeError(format!("MCP 서버가 멈췄다: {err}")))?;
        Ok(())
    })
}

/// MCP 도구 이름.
#[must_use]
pub fn tool_name(op: &str) -> String {
    format!("wz_{}", op.replace('.', "_"))
}

/// 레지스트리를 MCP 로 내보내는 핸들러.
#[derive(Debug, Clone)]
pub struct WzServer {
    inner: Arc<Inner>,
}

#[derive(Debug)]
struct Inner {
    config: Config,
    registry: Registry,
    engine: Engine,
    tools: Vec<(Tool, OpDescription)>,
    instant: Semaphore,
    seconds: Semaphore,
    heavy: Semaphore,
}

impl WzServer {
    /// 설정과 레지스트리로 만든다.
    #[must_use]
    pub fn new(config: Config, registry: Registry) -> Self {
        let has_root = config.data_root.is_some();
        // 스키마를 못 만드는 연산은 레지스트리가 오류로 알린다. 그 연산은 도구로 내보내지 않는다.
        let tools = registry
            .describe()
            .unwrap_or_default()
            .into_iter()
            .filter(|op| op.meta.surfaces.mcp)
            .map(|op| (tool_for(&op, has_root), op))
            .collect();
        Self {
            inner: Arc::new(Inner {
                config,
                registry,
                engine: Engine::default(),
                tools,
                instant: Semaphore::new(16),
                seconds: Semaphore::new(4),
                heavy: Semaphore::new(1),
            }),
        }
    }

    /// 내보내는 도구 목록.
    #[must_use]
    pub fn tools(&self) -> Vec<Tool> {
        self.inner
            .tools
            .iter()
            .map(|(tool, _)| tool.clone())
            .collect()
    }

    /// 도구 하나를 부른다. 연산 오류는 `isError` 결과로 돌려준다(프로토콜 오류가 아니다).
    pub async fn call(
        &self,
        name: &str,
        arguments: Option<JsonObject>,
        cancel: Arc<AtomicBool>,
    ) -> CallToolResult {
        let Some((_, op)) = self.inner.tools.iter().find(|(tool, _)| tool.name == name) else {
            return error_result(&AppError::new(
                wz_app::ErrorCode::UnknownOperation,
                format!("알 수 없는 도구: {name}"),
            ));
        };
        let mut input = arguments.unwrap_or_default();
        if let Some(root) = &self.inner.config.data_root {
            if takes_root(&op.input_schema) && !input.contains_key("root") {
                input.insert("root".into(), Value::String(root.display().to_string()));
            }
        }
        let semaphore = match op.meta.cost {
            Cost::Instant => &self.inner.instant,
            Cost::Seconds => &self.inner.seconds,
            Cost::Heavy => &self.inner.heavy,
        };
        let Ok(_permit) = semaphore.acquire().await else {
            return error_result(&AppError::internal("서버가 닫히는 중이다"));
        };
        let inner = Arc::clone(&self.inner);
        let op_name = op.name;
        let joined = tokio::task::spawn_blocking(move || {
            let cx = OpContext::new(
                cancel,
                ArtifactPolicy::new(inner.config.artifact_dir.clone()),
            );
            inner
                .registry
                .dispatch(&inner.engine, op_name, Value::Object(input), &cx)
        })
        .await;
        match joined {
            Ok(Ok(output)) => success_result(output),
            Ok(Err(err)) => error_result(&err),
            Err(err) => error_result(&AppError::internal(format!("작업이 끝나지 않았다: {err}"))),
        }
    }

    fn read(&self, uri: &str) -> Result<ResourceContents, McpError> {
        if uri == "wz://engine/stats" {
            let stats = serde_json::to_string_pretty(&self.inner.engine.stats())
                .map_err(|err| McpError::internal_error(err.to_string(), None))?;
            return Ok(json_contents(stats, uri));
        }
        if let Some(sha) = uri.strip_prefix("wz://artifact/") {
            return self.read_artifact(sha, uri);
        }
        if let Some(path) = uri.strip_prefix("wz://node/") {
            let Some(root) = &self.inner.config.data_root else {
                return Err(McpError::resource_not_found(
                    "wz://node 는 --data-root 를 준 서버에서만 읽을 수 있다",
                    None,
                ));
            };
            let cx = OpContext::new(
                Arc::new(AtomicBool::new(false)),
                ArtifactPolicy::new(self.inner.config.artifact_dir.clone()),
            );
            let out = self
                .inner
                .registry
                .dispatch(
                    &self.inner.engine,
                    "node.get",
                    json!({ "root": root, "path": percent_decode(path), "depth": 1 }),
                    &cx,
                )
                .map_err(|err| McpError::resource_not_found(err.message, None))?;
            let text = serde_json::to_string_pretty(&out)
                .map_err(|err| McpError::internal_error(err.to_string(), None))?;
            return Ok(json_contents(text, uri));
        }
        Err(McpError::resource_not_found(
            format!("알 수 없는 리소스: {uri}"),
            None,
        ))
    }

    fn read_artifact(&self, sha: &str, uri: &str) -> Result<ResourceContents, McpError> {
        if sha.len() != 64 || !sha.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err(McpError::invalid_params(
                format!("잘못된 산출물 이름: {sha}"),
                None,
            ));
        }
        let dir = &self.inner.config.artifact_dir;
        let found = std::fs::read_dir(dir).ok().and_then(|entries| {
            entries
                .flatten()
                .map(|e| e.path())
                .find(|p| p.file_stem().and_then(|s| s.to_str()) == Some(sha) && p.is_file())
        });
        let Some(path) = found else {
            return Err(McpError::resource_not_found(
                format!("산출물이 없다: {sha}"),
                None,
            ));
        };
        let bytes = std::fs::read(&path)
            .map_err(|err| McpError::internal_error(format!("{}: {err}", path.display()), None))?;
        Ok(ResourceContents::blob(base64(&bytes), uri).with_mime_type(mime_of(&path)))
    }
}

impl ServerHandler for WzServer {
    fn get_info(&self) -> InitializeResult {
        let mut info = InitializeResult::new(
            ServerCapabilities::builder()
                .enable_tools()
                .enable_resources()
                .build(),
        );
        info.server_info = Implementation::new("wz", env!("CARGO_PKG_VERSION"));
        info.instructions = Some(
            "WzComparerR2-Rust: MapleStory WZ 파일 읽기 도구. 경로는 `Character/Weapon/01302000.img/info/icon` 같은 가상 경로다. \
             목록 도구는 limit/cursor 로 나눠 받는다."
                .into(),
        );
        info
    }

    async fn list_tools(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListToolsResult, McpError> {
        Ok(ListToolsResult::with_all_items(self.tools()))
    }

    fn get_tool(&self, name: &str) -> Option<Tool> {
        self.inner
            .tools
            .iter()
            .find(|(tool, _)| tool.name == name)
            .map(|(tool, _)| tool.clone())
    }

    async fn call_tool(
        &self,
        request: CallToolRequestParams,
        context: RequestContext<RoleServer>,
    ) -> Result<CallToolResponse, McpError> {
        let cancel = Arc::new(AtomicBool::new(false));
        let flag = Arc::clone(&cancel);
        let ct = context.ct.clone();
        let watcher = tokio::spawn(async move {
            ct.cancelled().await;
            flag.store(true, Ordering::Relaxed);
        });
        let result = self.call(&request.name, request.arguments, cancel).await;
        watcher.abort();
        Ok(CallToolResponse::Complete(result))
    }

    async fn list_resources(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourcesResult, McpError> {
        Ok(ListResourcesResult::with_all_items(vec![Resource::new(
            "wz://engine/stats",
            "engine-stats",
        )
        .with_description("열린 아카이브 수와 캐시 적중 통계")
        .with_mime_type("application/json")]))
    }

    async fn list_resource_templates(
        &self,
        _request: Option<PaginatedRequestParams>,
        _context: RequestContext<RoleServer>,
    ) -> Result<ListResourceTemplatesResult, McpError> {
        let mut templates = vec![ResourceTemplate::new("wz://artifact/{sha256}", "artifact")
            .with_description("도구가 파일로 남긴 산출물(PNG 등)")];
        if self.inner.config.data_root.is_some() {
            templates.push(
                ResourceTemplate::new("wz://node/{path}", "node")
                    .with_description("데이터 루트의 가상 경로 노드와 그 자식(node.get depth 1)")
                    .with_mime_type("application/json"),
            );
        }
        Ok(ListResourceTemplatesResult::with_all_items(templates))
    }

    async fn read_resource(
        &self,
        request: ReadResourceRequestParams,
        _context: RequestContext<RoleServer>,
    ) -> Result<ReadResourceResponse, McpError> {
        let contents = self.read(&request.uri)?;
        Ok(ReadResourceResponse::Complete(ReadResourceResult::new(
            vec![contents],
        )))
    }
}

/// 연산 설명 → MCP 도구.
fn tool_for(op: &OpDescription, has_root: bool) -> Tool {
    let mut input = as_object(&op.input_schema);
    input.remove("$schema");
    if has_root && takes_root(&op.input_schema) {
        // `--data-root` 가 있으면 root 를 생략해도 된다.
        if let Some(Value::Array(required)) = input.get_mut("required") {
            required.retain(|r| r != "root");
        }
    }
    let mut output = as_object(&op.output_schema);
    output.remove("$schema");
    let read_only = op.meta.effect == Effect::ReadOnly;
    Tool::new(tool_name(op.name), op.meta.summary, Arc::new(input))
        .with_raw_output_schema(Arc::new(output))
        .with_annotations(
            ToolAnnotations::with_title(op.name)
                .read_only(read_only)
                .destructive(false)
                .idempotent(read_only)
                .open_world(op.meta.effect == Effect::Network),
        )
}

fn as_object(value: &Value) -> JsonObject {
    match value {
        Value::Object(map) => map.clone(),
        _ => Map::new(),
    }
}

fn takes_root(schema: &Value) -> bool {
    schema
        .get("properties")
        .and_then(|p| p.get("root"))
        .is_some()
}

fn success_result(output: Value) -> CallToolResult {
    let mut extra = Vec::new();
    collect_artifacts(&output, &mut extra);
    let mut result = CallToolResult::structured(output);
    result.content.extend(extra);
    result
}

/// 오류는 `structuredContent` 없이 텍스트로만 보낸다. `outputSchema` 는 성공 결과의 모양이라
/// 오류를 구조화해 넣으면 스키마 검사를 하는 클라이언트가 거부한다.
fn error_result(err: &AppError) -> CallToolResult {
    let text =
        serde_json::to_string(&json!({ "error": err })).unwrap_or_else(|_| err.message.clone());
    CallToolResult::error(vec![ContentBlock::text(text)])
}

/// 출력 안의 산출물(`mime`·`sha256`·`location`)을 콘텐츠로 붙인다.
fn collect_artifacts(value: &Value, out: &mut Vec<ContentBlock>) {
    match value {
        Value::Object(map) => {
            if let (Some(Value::String(mime)), Some(Value::String(sha)), Some(location)) =
                (map.get("mime"), map.get("sha256"), map.get("location"))
            {
                match location.get("kind").and_then(Value::as_str) {
                    Some("inline") if mime.starts_with("image/") => {
                        if let Some(Value::String(b64)) = location.get("base64") {
                            out.push(ContentBlock::image(b64.clone(), mime.clone()));
                        }
                    }
                    Some("file") => {
                        let mut resource =
                            Resource::new(format!("wz://artifact/{sha}"), sha.clone())
                                .with_mime_type(mime.clone());
                        if let Some(Value::String(path)) = location.get("path") {
                            resource = resource.with_description(format!("파일: {path}"));
                        }
                        out.push(ContentBlock::resource_link(resource));
                    }
                    _ => {}
                }
                return;
            }
            for v in map.values() {
                collect_artifacts(v, out);
            }
        }
        Value::Array(items) => {
            for v in items {
                collect_artifacts(v, out);
            }
        }
        _ => {}
    }
}

fn json_contents(text: String, uri: &str) -> ResourceContents {
    ResourceContents::text(text, uri).with_mime_type("application/json")
}

fn mime_of(path: &Path) -> &'static str {
    match path.extension().and_then(|e| e.to_str()) {
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("json") => "application/json",
        _ => "application/octet-stream",
    }
}

/// `%2F` 같은 퍼센트 인코딩을 푼다(URI 템플릿 클라이언트가 `/` 를 인코딩해 보낼 수 있다).
fn percent_decode(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(h), Some(l)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(h * 16 + l);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn hex(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

fn base64(bytes: &[u8]) -> String {
    const TABLE: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(bytes.len().div_ceil(3) * 4);
    for chunk in bytes.chunks(3) {
        let b = [
            chunk[0],
            *chunk.get(1).unwrap_or(&0),
            *chunk.get(2).unwrap_or(&0),
        ];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for (i, shift) in [18, 12, 6, 0].into_iter().enumerate() {
            if i <= chunk.len() {
                out.push(char::from(TABLE[((n >> shift) & 63) as usize]));
            } else {
                out.push('=');
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tool_names_have_no_dots() {
        assert_eq!(tool_name("node.list"), "wz_node_list");
    }

    #[test]
    fn percent_decoding() {
        assert_eq!(percent_decode("Item%2Fa.img/info"), "Item/a.img/info");
        assert_eq!(percent_decode("100%"), "100%");
        assert_eq!(percent_decode("%zz"), "%zz");
    }

    #[test]
    fn base64_matches_rfc4648() {
        assert_eq!(base64(b""), "");
        assert_eq!(base64(b"f"), "Zg==");
        assert_eq!(base64(b"fo"), "Zm8=");
        assert_eq!(base64(b"foo"), "Zm9v");
        assert_eq!(base64(b"foobar"), "Zm9vYmFy");
    }

    #[test]
    fn every_mcp_op_becomes_a_read_only_tool_with_object_schemas() {
        let server = WzServer::new(
            Config {
                data_root: Some(PathBuf::from("/data")),
                artifact_dir: std::env::temp_dir(),
            },
            Registry::builtin(),
        );
        let tools = server.tools();
        assert!(tools.iter().any(|t| t.name == "wz_node_list"));
        for tool in &tools {
            assert_eq!(
                tool.input_schema.get("type"),
                Some(&json!("object")),
                "{}",
                tool.name
            );
            let required = tool
                .input_schema
                .get("required")
                .cloned()
                .unwrap_or(json!([]));
            assert!(
                !required.as_array().unwrap().contains(&json!("root")),
                "{}",
                tool.name
            );
            let ann = tool.annotations.as_ref().unwrap();
            assert_eq!(ann.read_only_hint, Some(true), "{}", tool.name);
        }
    }

    #[test]
    fn small_images_become_image_content() {
        let out = json!({ "png": { "mime": "image/png", "bytes_len": 3, "sha256": "ab",
            "location": { "kind": "inline", "base64": "AAA=" } } });
        let result = success_result(out);
        assert_eq!(result.content.len(), 2);
        let big = json!({ "png": { "mime": "image/png", "bytes_len": 3, "sha256": "ab",
            "location": { "kind": "file", "path": "/tmp/ab.png" } } });
        assert_eq!(success_result(big).content.len(), 2);
    }
}
