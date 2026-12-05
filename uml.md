# peer의 Rust 구조체

`peer review`는 Git에서 읽은 변경과 리뷰 문맥을 `ReviewInput`으로 묶습니다. 네 단계의 실행 결과는 `PipelineReviewResult`에 모이고, `RenderDocument`로 변환된 뒤 JSON으로 출력됩니다. `peer render`는 이 JSON을 읽어 텍스트를 출력하거나, 게시할 항목을 `PreparedReview`로 준비합니다.

```mermaid
classDiagram
    direction TB
    class ReviewTarget {
        <<enumeration>>
        Commit
        Range
    }
    ReviewInput ..> ReviewTarget : collect 입력
    ReviewInput ..> Extractor : Git 조회
    ReviewInput *-- ReviewContext : context
    ReviewInput *-- "0..*" ReviewCommitInput : commits
    PipelineReviewResult ..> ReviewInput : 파이프라인 실행 입력
    PipelineReviewResult *-- "0..*" PipelineStageResult : stages
    PipelineReviewResult *-- "0..*" PipelineExecutionError : errors
    class PipelineStageResult {
        <<enumeration>>
    }
    RenderDocument ..> PipelineReviewResult : From 변환 입력
    PreparedReview ..> RenderDocument : 게시 준비 입력
```

[리뷰 파이프라인](src/review/pipeline.rs) · [JSON 입출력](src/render/mod.rs) · [게시 준비](src/feedback.rs)

## 읽는 법

- **범위**는 `src/`의 테스트 전용 코드를 제외한 Rust 구조체입니다. 함수 안에서만 쓰는 요청 본문과 역직렬화 보조 구조체도 해당 모듈 그림에 포함했습니다. 필드는 관계를 이해하는 데 필요한 것만 표시했습니다.
- **검은 마름모**(`*--`)는 왼쪽 타입이 오른쪽 값을 소유함을, **실선 화살표**(`-->`)는 필드가 오른쪽 값을 빌림을 뜻합니다. **점선 화살표**(`..>`)는 입력·반환·변환 등의 의존 관계이며, **빈 삼각형 점선**(`..|>`)은 Rust trait 구현입니다.
- `0..1`은 선택 값, `0..*`는 목록입니다. 같은 이름이 여러 모듈에 있으면 소제목과 소스 링크로 구분합니다. 예를 들어 GitHub의 `CommitRef`는 저장소와 SHA를, GitLab의 `CommitRef`는 SHA와 부모 SHA 목록을 담습니다.

[입력과 Git](#입력과-git) · [리뷰 단계](#리뷰-단계) · [Pi와 캐시](#pi와-캐시) · [렌더링과 게시](#렌더링과-게시) · [GitHub](#github) · [GitLab](#gitlab)

## 입력과 Git

### CLI와 설정

`Cli.command`가 초기화, 캐시 정리, 리뷰, 렌더링 중 하나를 선택합니다. `Config`는 저장소의 TOML을 읽은 결과입니다. `StagesConfig`의 네 필드는 같은 `StageConfig` 타입이며 각 단계가 반복 한도를 따로 지정할 수 있습니다. `RemoveRepoExample`은 `init`이 TOML 템플릿 주석을 정리할 때 쓰는 방문자입니다.

```mermaid
classDiagram
    direction TB
    class Cli
    class Command {
        <<enumeration>>
    }
    class Config {
        u32 version
    }
    class ReviewConfig {
        NonZeroU32 max_commits
    }
    class LlmConfig {
        String default_provider
        String default_model
        NonZeroU32 max_iterations
    }
    class StagesConfig
    class StageConfig {
        Option~NonZeroU32~ max_iterations
    }
    class GitHubConfig {
        Option~String~ repo
    }
    class GitLabConfig {
        Option~String~ repo
    }
    class VersionProbe {
        u32 version
    }
    class RemoveRepoExample {
        &str example
    }
    Cli *-- Command : command
    Config *-- ReviewConfig : review
    Config *-- LlmConfig : llm
    Config *-- StagesConfig : stages
    Config *-- GitHubConfig : github
    Config *-- GitLabConfig : gitlab
    StagesConfig *-- "4" StageConfig : review_context / knowledge / quality / security
    Config ..> VersionProbe : 버전 판독
```

[cli.rs](src/cli.rs) · [config.rs](src/config.rs) · [init/mod.rs](src/init/mod.rs)

### 리뷰 대상과 토론 문맥

`ReviewTarget`은 단일 커밋 또는 순서가 정해진 범위입니다. `ReviewInput::collect`는 커밋별 메시지·파일·diff를 읽고, 별도로 전체 범위의 누적 diff를 담습니다. 댓글의 위치는 스레드에 있고 각 답글은 작성자와 본문을 가집니다.

```mermaid
classDiagram
    direction TB
    class ReviewTarget {
        <<enumeration>>
        Commit
        Range
    }
    class ReviewInput {
        Option~CommitHash~ base
        CommitHash head
        String cumulative_diff
    }
    class ReviewCommitInput {
        CommitHash hash
        String message
        String diff
    }
    class ReviewContext {
        Option~String~ title
        Option~String~ body
    }
    class ReviewCommentThread
    class ReviewThreadComment {
        String author
        String body
    }
    class ReviewCommentLocation {
        String path
        Option~NonZeroU32~ line
    }
    class CommitHash {
        String
    }
    class CommitFiles
    ReviewInput ..> ReviewTarget : collect 입력
    ReviewTarget *-- "1..*" CommitHash : 커밋 또는 범위 양 끝과 커밋 목록
    ReviewInput *-- ReviewContext : context
    ReviewInput *-- "0..*" ReviewCommitInput : commits
    ReviewCommitInput *-- CommitFiles : files
    ReviewContext *-- "0..*" ReviewCommentThread : comments
    ReviewCommentThread *-- "0..1" ReviewCommentLocation : location
    ReviewCommentThread *-- "0..*" ReviewThreadComment : comments
```

[review/input.rs](src/review/input.rs) · [context/review.rs](src/context/review.rs) · [review/mod.rs](src/review/mod.rs) · [git/commit_hash.rs](src/git/commit_hash.rs)

### Git 조회 결과

`Extractor`가 보관하는 값은 저장소 경로입니다. 점선 끝의 타입은 각 Git 조회가 반환하는 값입니다. `RawFileEntry`는 이름과 상태를 먼저 읽은 값이며, 바이너리 여부까지 결합하면 `FileEntry`가 됩니다.

```mermaid
classDiagram
    direction LR
    class Extractor {
        PathBuf project_root
    }
    class CommitList {
        String range
        Vec~CommitHash~ commits
    }
    class CommitMessage {
        CommitHash hash
        String message
    }
    class CommitDiff {
        CommitHash hash
        String diff
    }
    class RangeDiff {
        CommitHash from
        CommitHash to
        Vec~String~ files
    }
    class CommitFiles {
        CommitHash hash
    }
    class FileEntry {
        String path
        FileStatus status
        bool is_binary
    }
    class RawFileEntry {
        String path
        FileStatus status
    }
    class FileContent {
        <<enumeration>>
    }
    class FileContentRange {
        u32 start_line
        u32 end_line
    }
    class RawFileContentRange {
        u32 start_line
        u32 end_line
    }
    class FileDiff {
        bool truncated
    }
    class TreeListing {
        bool truncated
    }
    class TreeEntry {
        String path
        TreeEntryKind kind
    }
    class GrepResult {
        Vec~String~ lines
        bool truncated
    }
    Extractor ..> CommitList : commit_list
    Extractor ..> CommitMessage : commit_message
    Extractor ..> CommitDiff : commit_diff
    Extractor ..> RangeDiff : range_diff
    Extractor ..> CommitFiles : commit_files
    CommitFiles *-- "0..*" FileEntry : files
    FileEntry ..> RawFileEntry : 변환 입력
    Extractor ..> FileContent : file_content
    FileContent *-- "0..1" FileContentRange : Text.range
    FileContentRange ..> RawFileContentRange : 역직렬화 입력
    Extractor ..> FileDiff : file_diff
    Extractor ..> TreeListing : list_tree
    TreeListing *-- "0..*" TreeEntry : entries
    Extractor ..> GrepResult : grep
```

[extract/mod.rs](src/extract/mod.rs) · [extract/commit_files.rs](src/extract/commit_files.rs) · [extract/file_content.rs](src/extract/file_content.rs) · [extract/list_tree.rs](src/extract/list_tree.rs)

## 리뷰 단계

### 실행 인터페이스와 단계 간 입력

`ReviewContextStage`와 `KnowledgeStage`는 리뷰 전체에 대해 한 번씩 실행됩니다. 두 보고서가 완성되면 `QualityStage`와 `SecurityStage`가 각각 개별 커밋을 검토합니다. 아래 `Report` 화살표는 `ReviewStage::Report`로 지정한 연관 타입입니다.

```mermaid
classDiagram
    direction TB
    class ReviewStage {
        <<interface>>
        kind() StageKind
        target() StageTarget
        request() StageRequest
        validate_report(report)
    }
    class ReviewContextStage
    class KnowledgeStage
    class QualityStage
    class SecurityStage
    class ReviewInput
    class ReviewCommitInput
    class ReviewContextReport
    class KnowledgeReport
    class QualityReport
    class SecurityReport
    ReviewContextStage ..|> ReviewStage
    KnowledgeStage ..|> ReviewStage
    QualityStage ..|> ReviewStage
    SecurityStage ..|> ReviewStage
    ReviewContextStage --> ReviewInput : input
    KnowledgeStage --> ReviewInput : input
    ReviewContextStage ..> ReviewContextReport : Report
    KnowledgeStage --> ReviewContextReport : context
    KnowledgeStage ..> KnowledgeReport : Report
    QualityStage --> ReviewCommitInput : commit
    SecurityStage --> ReviewCommitInput : commit
    QualityStage --> ReviewContextReport : context
    SecurityStage --> ReviewContextReport : context
    QualityStage --> KnowledgeReport : knowledge
    SecurityStage --> KnowledgeReport : knowledge
    QualityStage ..> QualityReport : Report
    SecurityStage ..> SecurityReport : Report
```

[review/pipeline.rs](src/review/pipeline.rs) · [stage/contract.rs](src/stage/contract.rs) · [stage/review_context.rs](src/stage/review_context.rs) · [stage/knowledge.rs](src/stage/knowledge.rs) · [stage/quality.rs](src/stage/quality.rs) · [stage/security.rs](src/stage/security.rs)

### 단계별 보고서

`ReviewContextReport`는 목표·기대 동작·범위·제약·구현·검증·미해결 사항을 출처와 함께 보관합니다. 지식 단계는 질문과 구조 개선 제안을 구분합니다. 품질과 보안 단계는 위치 표현을 공유하며, 보안 지적에는 공격자가 제어하는 값과 영향도 담깁니다.

```mermaid
classDiagram
    direction TB
    class ReviewContextReport {
        String summary
    }
    class SourcedStatement {
        String text
        Vec~String~ sources
    }
    class KnowledgeReport {
        String summary
    }
    class KnowledgeQuestion {
        KnowledgeQuestionCategory category
        String question
        Vec~CommitHash~ related_commits
    }
    class KnowledgeLocation {
        CommitHash commit
    }
    class StructuralRecommendation {
        StructuralRecommendationKind kind
        String message
        Vec~CommitHash~ related_commits
    }
    class QualityReport
    class SecurityReport
    class Finding {
        CommitHash commit
        Severity severity
        String message
    }
    class SecurityFinding {
        String attacker_control
        String sensitive_operation
        String impact
    }
    class FileLocation {
        String file
        Option~u32~ line
    }
    ReviewContextReport *-- "0..*" SourcedStatement : 출처가 있는 진술
    KnowledgeReport *-- "0..*" KnowledgeQuestion : questions
    KnowledgeReport *-- "0..*" StructuralRecommendation : recommendations
    KnowledgeQuestion *-- "0..1" KnowledgeLocation : location
    KnowledgeLocation *-- FileLocation : file
    QualityReport *-- "0..*" Finding : findings
    SecurityReport *-- "0..*" SecurityFinding : findings
    Finding *-- "0..1" FileLocation : location
    SecurityFinding *-- "0..1" FileLocation : location
```

[stage/review_context.rs](src/stage/review_context.rs) · [stage/knowledge.rs](src/stage/knowledge.rs) · [stage/quality.rs](src/stage/quality.rs) · [stage/security.rs](src/stage/security.rs) · [stage/result.rs](src/stage/result.rs)

### 단계 실행 결과와 파이프라인

`StageRun<R>`에서 `R`은 단계별 보고서입니다. 완료·추가 질문·반복 한도 소진은 실행 결과에 들어갑니다. 실행 자체가 실패하면 파이프라인이 `PipelineExecutionError`를 별도 목록에 기록합니다. `LlmUsage`는 모델별 사용량을 보존합니다.

```mermaid
classDiagram
    direction TB
    class PipelineReviewResult {
        Vec~CommitHash~ ordered_commits
    }
    class ReviewSummary {
        String peer_version
    }
    class PipelineStageResult {
        <<enumeration>>
    }
    class StageRun {
        StageKind stage
        StageTarget target
        u32 iterations
    }
    class StageOutcome {
        <<enumeration>>
        Completed
        Blocked
        Exhausted
    }
    class ClarificationQuestion {
        String question
        String reason
    }
    class PipelineExecutionError {
        StageKind stage
        StageTarget target
        String reason
    }
    class LlmUsage
    class LlmModelUsage {
        String provider
        String model
        u64 input_tokens
        u64 output_tokens
        f64 cost_usd
    }
    PipelineReviewResult *-- ReviewSummary : summary
    PipelineReviewResult *-- "0..*" PipelineStageResult : stages
    PipelineReviewResult *-- "0..*" PipelineExecutionError : errors
    PipelineStageResult *-- StageRun : 선택된 보고서 타입 R
    StageRun *-- StageOutcome : outcome
    StageOutcome *-- "0..*" ClarificationQuestion : Blocked.questions
    StageRun *-- LlmUsage : usage
    PipelineExecutionError *-- "0..1" LlmUsage : usage
    LlmUsage *-- "0..*" LlmModelUsage : models
```

[review/pipeline.rs](src/review/pipeline.rs) · [stage/contract.rs](src/stage/contract.rs) · [llm/result.rs](src/llm/result.rs)

## Pi와 캐시

### 단계 요청과 결과 캐시

단계 실행기는 `StageCacheParams`로 완료 보고서 키와 Pi 세션 키를 만듭니다. 완료 보고서를 찾으면 `CachedReport<R>`에서 결과와 사용량을 복원합니다. 재사용할 완료 보고서가 없으면 Pi 실행 요청을 구성합니다.

```mermaid
classDiagram
    direction TB
    class StageRequest {
        String system_prompt
        String prompt
        Vec~ReadTool~ read_tools
    }
    class StageCacheParams {
        StageKind stage
        stage::StageTarget target
    }
    class StageRunConfig {
        u32 max_iterations
        bool resume
    }
    class ModelRef {
        String provider
        String model
    }
    class CachedReport {
        R report
        u32 iterations
        LlmUsage usage
    }
    class CacheStore {
        PathBuf root
    }
    class CacheKey {
        String namespace
        String params_hash
    }
    class CacheVersion {
        u64 major
        u64 minor
    }
    class CacheKeyError
    class CacheRemoveError {
        PathBuf path
    }
    class PiRunRequest
    StageCacheParams --> StageRequest : request
    CacheKey ..> StageCacheParams : from_params 입력
    CacheKey ..> CacheKeyError : 생성 오류
    CacheStore ..> CacheKey : 읽기와 쓰기
    CacheStore ..> CacheVersion : prune 버전 판독
    CacheStore ..> CacheRemoveError : remove 오류
    CachedReport ..> CacheStore : 단계 실행기가 JSON으로 저장 및 복원
    StageRunConfig *-- ModelRef : model
    PiRunRequest *-- CacheKey : session_key
    PiRunRequest ..> StageRunConfig : 실행 설정에서 구성
```

[stage/runner.rs](src/stage/runner.rs) · [stage/contract.rs](src/stage/contract.rs) · [cache/key.rs](src/cache/key.rs) · [cache/store.rs](src/cache/store.rs) · [cache/error.rs](src/cache/error.rs)

### 런타임과 프로세스 수명

`PiRuntime`은 실제 실행이 필요할 때 `PiRunner`를 시작합니다. `PiProcess`가 띄운 자식 프로세스와 입출력 핸들을 러너가 넘겨받고, 러너는 RPC 클라이언트와 도구 서버를 소유합니다. `ProcessClient`는 구체적인 표준 입출력 타입을 넣은 `RpcClient`의 별칭입니다.

```mermaid
classDiagram
    direction TB
    class PiRuntime {
        PathBuf project_root
    }
    class PiRunner {
        PathBuf version_root
    }
    class PiDependency {
        PathBuf executable
        String version
    }
    class MaterializedAssets {
        PathBuf root
        PathBuf extension
        String digest
    }
    class AssetError {
        PathBuf path
    }
    class PiRunError {
        <<enumeration>>
    }
    class PiProcessOptions {
        PathBuf cwd
        PathBuf session_dir
        PathBuf tool_socket
    }
    class PiProcess {
        Child child
        ChildStdin stdin
        ChildStdout stdout
    }
    class RpcClient
    class ToolServer {
        PathBuf socket_path
    }
    class CacheStore
    PiRuntime *-- "0..1" PiRunner : runner
    PiRuntime *-- CacheStore : cache
    PiRuntime ..> PiDependency : 실행 파일 탐색
    PiRuntime ..> MaterializedAssets : 확장 파일 준비
    PiRuntime ..> PiProcessOptions : 실행 옵션 구성
    PiProcess ..> PiProcessOptions : spawn 입력
    PiRunner ..> PiProcess : new 입력
    PiRunner *-- RpcClient : client
    PiRunner *-- ToolServer : _tool_server
    PiRunner *-- CacheStore : cache
    PiRunError *-- "0..1" AssetError : Assets
```

[pi/runtime.rs](src/pi/runtime.rs) · [pi/runner.rs](src/pi/runner.rs) · [pi/process.rs](src/pi/process.rs) · [pi/assets.rs](src/pi/assets.rs) · [pi/dependency.rs](src/pi/dependency.rs) · [pi/rpc/client.rs](src/pi/rpc/client.rs)

### Pi 실행 요청과 RPC

`PiRunRequest`에는 세션 키, 모델, 프롬프트, 도구 실행 설정이 들어갑니다. Rust의 `ConfigureEnvelope`가 Pi 확장에 설정을 전달하고 `SessionRecord`가 재개에 필요한 세션 경로와 상태를 보관합니다. 여기서 `StageKind`는 `pi::protocol`의 enum입니다.

```mermaid
classDiagram
    direction TB
    class PiRunRequest {
        String prompt
        bool resume
    }
    class RunConfig {
        u32 max_turns
        String tool_contract_digest
    }
    class Operation {
        <<enumeration>>
    }
    class StageKind {
        <<enumeration>>
    }
    class ConfigureEnvelope {
        &str digest
    }
    class ModelRef
    class PiRunner
    class SessionRecord {
        String session_id
        PathBuf session_path
        SessionStatus status
    }
    class RpcClient
    class RpcRequest {
        String id
        command
    }
    class RpcResponse {
        String id
        bool success
        Option~Value~ data
    }
    class PiRunResult {
        Value outcome
        u32 iterations
        LlmUsage usage
    }
    class PiRunFailure {
        PiRunError error
        usage
    }
    PiRunner ..> PiRunRequest : run 입력
    PiRunner ..> PiRunResult : 성공 반환
    PiRunner ..> PiRunFailure : 실패 반환
    PiRunner ..> SessionRecord : 세션 복원 및 저장
    PiRunner ..> ConfigureEnvelope : 확장 설정 전송
    PiRunRequest *-- RunConfig : config
    PiRunRequest *-- ModelRef : model
    ConfigureEnvelope --> RunConfig : config
    RunConfig *-- Operation : operation
    Operation *-- StageKind : Stage.stage
    PiRunner *-- RpcClient : client
    RpcClient ..> RpcRequest : 명령 전송
    RpcClient ..> RpcResponse : 응답 수신
```

[pi/runner.rs](src/pi/runner.rs) · [pi/protocol.rs](src/pi/protocol.rs) · [pi/rpc/client.rs](src/pi/rpc/client.rs) · [pi/model.rs](src/pi/model.rs)

### 저장소 조회 도구 서버

Pi 확장은 Unix 소켓으로 `ToolRequest`를 보냅니다. 서버는 `arguments` JSON을 호출한 도구에 맞는 구조체로 역직렬화한 뒤 `Extractor`를 호출하고, 같은 요청 ID를 담은 `ToolResponse`를 돌려줍니다.

```mermaid
classDiagram
    direction LR
    class ToolServer {
        PathBuf socket_path
    }
    class ToolRequest {
        String id
        String tool
        Value arguments
    }
    class ToolResponse {
        String id
        bool success
        Option~Value~ data
        Option~String~ error
    }
    class RevisionArguments {
        String revision
    }
    class RangeArguments {
        String from_revision
        String to_revision
    }
    class FileArguments {
        String revision
        String path
    }
    class FileContentRange
    class FileDiffArguments {
        String from_revision
        String to_revision
        String path
    }
    class ListTreeArguments {
        String revision
        Option~String~ path
        bool recursive
    }
    class GrepArguments {
        String revision
        String query
        Option~NonZeroU8~ context_lines
    }
    class Extractor
    ToolServer ..> ToolRequest : 수신
    ToolServer ..> ToolResponse : 응답
    ToolServer ..> Extractor : 저장소 조회
    ToolRequest ..> RevisionArguments : 커밋 메시지 / diff / 변경 파일
    ToolRequest ..> RangeArguments : 커밋 범위
    ToolRequest ..> FileArguments : 파일 내용
    ToolRequest ..> FileDiffArguments : 파일 diff
    ToolRequest ..> ListTreeArguments : 트리 목록
    ToolRequest ..> GrepArguments : 내용 검색
    FileArguments *-- "0..1" FileContentRange : range
```

[pi/tool_server.rs](src/pi/tool_server.rs) · [extract/file_content.rs](src/extract/file_content.rs)

## 렌더링과 게시

### JSON 문서와 출력 모델

`RenderDocument`는 `review`의 출력과 `render`의 입력이 만나는 타입입니다. 직렬화용 `RenderDocumentWire`에는 모델별 사용량을 합산한 `usage` 필드가 추가됩니다. GitLab MR에서 가져온 리뷰는 `source`로 해당 MR과 diff를 식별합니다.

```mermaid
classDiagram
    direction TB
    class RenderDocument {
        Vec~CommitHash~ ordered_commits
    }
    class RenderDocumentWire {
        LlmUsage usage
    }
    class ReviewSummary
    class GitLabReviewSource
    class KnowledgeQuestion
    class StructuralRecommendation
    class RenderFinding {
        CommitHash commit
        Severity severity
        String message
    }
    class RenderSecurityContext {
        String attacker_control
        String sensitive_operation
        String impact
    }
    class RenderStage {
        String stage
        StageTarget target
    }
    class RenderStageOutcome {
        <<enumeration>>
        Clean
        Issues
        Exhausted
        Failed
    }
    class RenderStageFailure {
        <<enumeration>>
    }
    class FileLocation
    RenderDocument ..> RenderDocumentWire : JSON 직렬화 및 역직렬화
    RenderDocument *-- "0..1" ReviewSummary : summary
    RenderDocument *-- "0..1" GitLabReviewSource : source
    RenderDocument *-- "0..*" KnowledgeQuestion : questions
    RenderDocument *-- "0..*" StructuralRecommendation : recommendations
    RenderDocument *-- "0..*" RenderFinding : findings
    RenderDocument *-- "0..*" RenderStage : stages
    RenderFinding *-- "0..1" RenderSecurityContext : security
    RenderFinding *-- "0..1" FileLocation : location
    RenderStage *-- RenderStageOutcome : outcome
    RenderStageOutcome *-- "0..1" RenderStageFailure : Failed.failure
```

[render/mod.rs](src/render/mod.rs) · [gitlab/review.rs](src/gitlab/review.rs)

### 단계별 결과 변환과 게시할 본문

현재 리뷰 명령은 `PipelineStageResult`와 실행 오류를 `RenderStageParts`로 바꿔 집계합니다. `StageResult`에서도 같은 중간 타입으로 변환할 수 있고, 렌더러 테스트가 이 경로를 사용합니다. 게시 시 `PreparedReview`는 개별 피드백과 요약 본문을 준비하며 항목별 지문을 중복 확인에 사용합니다.

```mermaid
classDiagram
    direction TB
    class PipelineStageResult {
        <<enumeration>>
    }
    class PipelineExecutionError
    class StageResult {
        String stage
        String summary
        u32 iterations
    }
    class RenderStageParts {
        RenderStage stage
    }
    class RenderStageOutput {
        Vec~KnowledgeQuestion~ questions
        Vec~StructuralRecommendation~ recommendations
        Vec~RenderFinding~ findings
    }
    class RenderDocument
    class ReviewCounts {
        usize info
        usize critical
        usize failed
    }
    class RenderOptions
    class RenderFormat {
        <<enumeration>>
    }
    class DocumentParts {
        String summary
        Vec~String~ questions
        Vec~String~ findings
    }
    class Format {
        Platform platform
    }
    class PreparedReview {
        Option~String~ summary_fingerprint
    }
    class Feedback {
        String fingerprint
        String body
        FeedbackKind kind
    }
    RenderStageParts ..> PipelineStageResult : From 입력
    RenderStageParts ..> PipelineExecutionError : From 입력
    RenderStageParts ..> StageResult : From 입력
    RenderStageParts ..> RenderStageOutput : 보고서 항목 변환
    RenderDocument ..> RenderStageParts : 집계 입력
    ReviewCounts ..> RenderDocument : 심각도와 단계 상태 집계
    RenderOptions *-- RenderFormat : format
    DocumentParts ..> RenderDocument : 본문 생성 입력
    DocumentParts ..> Format : 서비스별 링크와 이스케이프
    PreparedReview *-- DocumentParts : parts
    PreparedReview *-- "0..*" Feedback : items
```

[render/mod.rs](src/render/mod.rs) · [render/hosted.rs](src/render/hosted.rs) · [stage/result.rs](src/stage/result.rs) · [feedback.rs](src/feedback.rs)

### 외부 CLI 실행과 diff 좌표

`GhClient`와 `GlabClient`는 각각 실행 파일과 타임아웃을 보관합니다. 서비스별 명령 모듈이 인자를 만들고 프로세스 출력을 해석합니다. 두 서비스의 인라인 댓글 좌표 계산은 `patch::Hunk`로 unified diff의 헤더와 줄 범위를 읽습니다.

```mermaid
classDiagram
    direction TB
    class GhClient {
        PathBuf executable
        Duration timeout
    }
    class GhInvocation {
        Vec~String~ args
    }
    class GhOutput {
        ExitStatus status
        Vec~u8~ stdout
        Vec~u8~ stderr
    }
    class GlabClient {
        PathBuf executable
        Duration timeout
    }
    class GlabInvocation {
        Vec~String~ args
    }
    class GlabOutput {
        ExitStatus status
        Vec~u8~ stdout
        Vec~u8~ stderr
    }
    class Hunk {
        u64 old
        u64 old_end
        u64 new
        u64 new_end
    }
    class CommitCommentPosition {
        <<enumeration>>
    }
    class DiscussionPosition
    GhClient ..> GhInvocation : run 입력
    GhClient ..> GhOutput : run 반환
    GlabClient ..> GlabInvocation : run 입력
    GlabClient ..> GlabOutput : run 반환
    CommitCommentPosition ..> Hunk : GitHub 좌표 계산
    DiscussionPosition ..> Hunk : GitLab 좌표 계산
```

[gh/mod.rs](src/gh/mod.rs) · [glab/mod.rs](src/glab/mod.rs) · [patch.rs](src/patch.rs) · [github/position.rs](src/github/position.rs) · [gitlab/position.rs](src/gitlab/position.rs)

## GitHub

### PR과 토론 입력

`PullRequest.base`와 `head`는 각각 SHA와 선택적 저장소 정보를 가진 `CommitRef`입니다. PR 대화, 리뷰, 인라인 댓글, 커밋 댓글은 서로 다른 API 타입으로 수집되어 공통 `ReviewContext`로 변환됩니다.

```mermaid
classDiagram
    direction TB
    class GitHubReviewInput {
        Vec~CommitHash~ commits
    }
    class ReviewContext
    class PullRequest {
        String title
        usize commits
    }
    class CommitRef {
        CommitHash sha
    }
    class RepositoryRef {
        String full_name
    }
    class User {
        String login
    }
    class IssueComment {
        u64 id
        String body
    }
    class PullRequestReview {
        u64 id
        String state
    }
    class ReviewComment {
        u64 id
        String path
        Option~NonZeroU32~ line
    }
    class CommitComment {
        u64 id
        Option~u32~ position
    }
    class CommitCommentPosition {
        <<enumeration>>
    }
    GitHubReviewInput *-- ReviewContext : context
    ReviewContext ..> PullRequest : 제목과 본문
    PullRequest *-- "2" CommitRef : base / head
    CommitRef *-- "0..1" RepositoryRef : repo
    ReviewContext ..> IssueComment : PR 대화
    ReviewContext ..> PullRequestReview : 리뷰
    ReviewContext ..> ReviewComment : 리뷰 댓글
    ReviewContext ..> CommitComment : 커밋 댓글
    IssueComment *-- "0..1" User : user
    PullRequestReview *-- "0..1" User : user
    ReviewComment *-- "0..1" User : user
    CommitComment *-- "0..1" User : user
    CommitComment *-- "0..1" CommitCommentPosition : resolved_position
```

[github/review.rs](src/github/review.rs) · [github/commands/types.rs](src/github/commands/types.rs) · [github/mapping.rs](src/github/mapping.rs) · [github/position.rs](src/github/position.rs)

### 저장소·API 응답·변경 파일

`github::Repository`는 소유자와 저장소 이름을 분리해 보관합니다. API 계층의 `Response`는 HTTP 헤더와 본문을 빌리고, `Collection<T>`는 페이지에서 모은 항목과 저장소 접근 가능 여부를 보관합니다. 이 그림의 `CommitFiles`는 GitHub 응답 한 페이지에 해당합니다.

```mermaid
classDiagram
    direction TB
    class Repository {
        String owner
        String name
    }
    class PullRequestInput {
        NonZeroU64 number
    }
    class CommitInput
    class ListCommitCommentsInput {
        bool skip_inaccessible
    }
    class CommitFiles
    class ChangedFile {
        String filename
        Option~String~ previous_filename
        Option~String~ patch
    }
    class Response {
        u16 status
    }
    class Collection {
        bool repository_accessible
    }
    class ErrorBody {
        String message
    }
    PullRequestInput --> Repository : repository
    CommitInput --> Repository : repository
    ListCommitCommentsInput --> Repository : repository
    CommitFiles *-- "0..*" ChangedFile : files
    CommitInput ..> CommitFiles : get_commit_files 응답 페이지
    Collection ..> Response : 페이지 본문 디코딩
    ErrorBody ..> Response : API 오류 본문 디코딩
```

[github/repository.rs](src/github/repository.rs) · [github/commands/api.rs](src/github/commands/api.rs) · [github/commands/commit.rs](src/github/commands/commit.rs) · [github/commands/pull_request.rs](src/github/commands/pull_request.rs) · [github/commands/comments.rs](src/github/commands/comments.rs)

### 댓글 게시와 결과 확인

`PrCommentTarget`은 현재 PR과 diff에 속하는 커밋·파일을 묶습니다. 리뷰 댓글은 `Body`를 API로 전송하고, PR 대화 댓글은 `gh pr comment`로 게시합니다. `ExistingFeedback`은 이미 게시한 지문과 URL을 보관합니다.

```mermaid
classDiagram
    direction TB
    class PrCommentTarget
    class PullRequestInput
    class ChangedFile
    class CreateReviewCommentInput
    class CreateConversationCommentInput {
        &str body
    }
    class ReviewCommentTarget {
        <<enumeration>>
    }
    class Body {
        str path
        Option~NonZeroU32~ line
        Option~str~ side
    }
    class PublishedComment {
        String url
    }
    class ConversationComments
    class ConversationComment {
        String body
        Option~String~ url
    }
    class FeedbackComment {
        String body
        Option~String~ url
    }
    class ExistingFeedback {
        HashSet~String~ fingerprints
    }
    class PublishReport {
        usize published
        usize skipped
        usize inline
        usize recovered
    }
    PrCommentTarget *-- PullRequestInput : pull
    PrCommentTarget --> "0..*" ChangedFile : files
    CreateReviewCommentInput --> ReviewCommentTarget : target
    Body ..> CreateReviewCommentInput : API 본문 구성
    CreateReviewCommentInput ..> PublishedComment : 게시 성공 응답
    CreateConversationCommentInput ..> PublishedComment : 게시 성공 응답
    ConversationComments *-- "0..*" ConversationComment : comments
    FeedbackComment ..> ConversationComment : PR 대화에서 변환
    ExistingFeedback ..> FeedbackComment : 지문과 URL 수집
    PublishReport ..> PublishedComment : 성공한 URL 기록
```

[github/publish.rs](src/github/publish.rs) · [github/commands/comments.rs](src/github/commands/comments.rs) · [github/position.rs](src/github/position.rs)

## GitLab

### MR 스냅샷과 토론 입력

`GitLabReviewInput`은 공통 문맥과 커밋 목록 외에 `GitLabReviewSource`를 보관합니다. `DiffRefs`는 MR diff의 세 SHA를 묶습니다. 토론의 개별 `Note`에는 작성자나 diff 위치가 없을 수도 있습니다.

```mermaid
classDiagram
    direction TB
    class GitLabReviewInput {
        Vec~CommitHash~ commits
    }
    class GitLabReviewSource {
        u64 project_id
        u64 iid
        Option~u64~ source_project_id
    }
    class ReviewContext
    class MergeRequest {
        String title
        String source_branch
        String target_branch
    }
    class DiffRefs {
        CommitHash base_sha
        CommitHash start_sha
        CommitHash head_sha
    }
    class OptionalDiffRefs {
        Option~CommitHash~ base_sha
        Option~CommitHash~ start_sha
        Option~CommitHash~ head_sha
    }
    class CommitRef {
        CommitHash id
        parent_ids
    }
    class Discussion {
        String id
    }
    class Note {
        u64 id
        String body
    }
    class User {
        String username
    }
    class Position {
        Option~String~ new_path
        Option~String~ old_path
        Option~NonZeroU32~ new_line
        Option~NonZeroU32~ old_line
    }
    GitLabReviewInput *-- ReviewContext : context
    GitLabReviewInput *-- GitLabReviewSource : source
    GitLabReviewInput ..> CommitRef : API 목록에서 id 수집
    MergeRequest ..> GitLabReviewSource : source 반환
    MergeRequest *-- "0..1" DiffRefs : diff_refs
    GitLabReviewSource *-- DiffRefs : diff_refs
    DiffRefs ..> OptionalDiffRefs : MR 응답의 선택 필드 해석
    ReviewContext ..> Discussion : 토론 변환
    Discussion *-- "0..*" Note : notes
    Note *-- "0..1" User : author
    Note *-- "0..1" Position : position
```

[gitlab/review.rs](src/gitlab/review.rs) · [gitlab/commands/types.rs](src/gitlab/commands/types.rs) · [gitlab/mapping.rs](src/gitlab/mapping.rs)

### 저장소·API 응답·댓글 위치

`gitlab::Repository`는 하위 그룹을 포함한 프로젝트 경로를 문자열 하나로 보관합니다. `ListCommitDiscussionsInput`은 포크의 커밋 토론도 조회할 수 있도록 프로젝트 ID를 직접 받습니다. `DiscussionPosition`은 파일 경로와 SHA를 소유하고 `PositionKind`가 파일 단위와 줄 단위를 구분합니다.

```mermaid
classDiagram
    direction TB
    class Repository
    class MergeRequestInput {
        NonZeroU64 number
    }
    class CommitInput
    class ListCommitDiscussionsInput {
        u64 project_id
        bool skip_inaccessible_project
    }
    class Response {
        u16 status
    }
    class Collection {
        bool project_accessible
    }
    class ChangedFile {
        String old_path
        String new_path
        bool collapsed
        bool too_large
    }
    class DiscussionPosition {
        CommitHash base_sha
        CommitHash start_sha
        CommitHash head_sha
    }
    class PositionKind {
        <<enumeration>>
    }
    class DiffRefs
    class FileLocation
    MergeRequestInput --> Repository : repository
    CommitInput --> Repository : repository
    ListCommitDiscussionsInput ..> Collection : 토론 조회 결과
    Collection ..> Response : 페이지 본문 디코딩
    DiscussionPosition *-- PositionKind : kind
    DiscussionPosition ..> ChangedFile : 위치 계산 입력
    DiscussionPosition ..> FileLocation : 리뷰 위치 입력
    DiscussionPosition ..> DiffRefs : 검토한 diff의 SHA 복사
```

[gitlab/repository.rs](src/gitlab/repository.rs) · [gitlab/commands/api.rs](src/gitlab/commands/api.rs) · [gitlab/commands/merge_request.rs](src/gitlab/commands/merge_request.rs) · [gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs) · [gitlab/position.rs](src/gitlab/position.rs)

### 게시 요청과 부분 성공

MR 인라인 토론에는 선택적 `DiscussionTarget`이 있고, 커밋 토론과 일반 노트는 `NoteBody`를 사용합니다. 게시 도중 실패하면 `PublishError`가 그때까지의 `PublishReport`를 보존합니다.

```mermaid
classDiagram
    direction TB
    class CreateMrDiscussionInput
    class MergeRequestInput
    class CreateCommitDiscussionInput
    class CommitInput
    class CreateNoteInput
    class DiscussionTarget
    class DiscussionPosition
    class Body
    class NoteBody {
        &str body
    }
    class PublishedDiscussion
    class PublishedNote {
        NonZeroU64 id
    }
    class FeedbackDiscussion
    class FeedbackNote {
        NonZeroU64 id
        String body
    }
    class ExistingFeedback {
        HashSet~String~ fingerprints
    }
    class PublishError
    class PublishReport {
        usize published
        usize skipped
        usize inline
        usize recovered
    }
    CreateMrDiscussionInput *-- MergeRequestInput : merge_request
    CreateMrDiscussionInput *-- "0..1" DiscussionTarget : target
    DiscussionTarget --> DiscussionPosition : position
    Body ..> CreateMrDiscussionInput : MR 토론 본문 구성
    CreateCommitDiscussionInput *-- CommitInput : commit
    CreateNoteInput *-- MergeRequestInput : merge_request
    CreateNoteInput ..> NoteBody : 전송 본문
    CreateCommitDiscussionInput ..> NoteBody : 전송 본문
    CreateMrDiscussionInput ..> PublishedDiscussion : 게시 응답
    CreateCommitDiscussionInput ..> PublishedDiscussion : 게시 응답
    CreateNoteInput ..> PublishedNote : 게시 응답
    PublishedDiscussion *-- "0..*" PublishedNote : notes
    FeedbackDiscussion *-- "0..*" FeedbackNote : notes
    ExistingFeedback ..> FeedbackNote : 기존 지문 수집
    PublishError *-- PublishReport : report
```

[gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs) · [gitlab/commands/types.rs](src/gitlab/commands/types.rs) · [gitlab/publish.rs](src/gitlab/publish.rs)
