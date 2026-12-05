# peer 타입 사전

코드에서 만난 타입이 무엇을 뜻하고 어디에 쓰이는지 찾는 문서다. 각 행의 정의 링크는 해당 타입을 선언한 소스 줄로 이동한다. 범위는 peer가 Rust와 Pi의 TypeScript 확장에서 직접 선언한 타입이며, 테스트에서만 쓰는 타입은 마지막 절에 모았다. 타입 사이의 관계와 호출 순서는 각각 [구조체 UML](uml.md)과 [실행 시퀀스](sequence.md)에 있다.

한 번의 리뷰를 따라가면 `ReviewContext`에 제목·설명·댓글이 모이고, `ReviewInput`에 커밋별 변경과 누적 diff가 더해진다. 각 단계는 `StageRun<R>`을 반환한다. 파이프라인이 이 결과들을 `PipelineReviewResult`로 모으면, CLI가 `RenderDocument`로 변환해 JSON을 출력한다.

[CLI와 설정](#cli와-설정) · [Git과 변경 추출](#git과-변경-추출) · [리뷰 입력과 파이프라인](#리뷰-입력과-파이프라인) · [단계 실행과 보고서](#단계-실행과-보고서) · [캐시](#캐시) · [Pi 실행과 통신](#pi-실행과-통신) · [렌더링과 게시 준비](#렌더링과-게시-준비) · [GitHub](#github) · [GitLab](#gitlab) · [Pi 확장의 TypeScript 타입](#pi-확장의-typescript-타입) · [테스트 전용 타입](#테스트-전용-타입)

## CLI와 설정

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `Cli` | struct | clap이 명령줄 인자를 파싱한 최상위 값. 사용자가 선택한 하위 명령을 `command`에 담는다. | [cli.rs](src/cli.rs#L9) |
| `Command` | enum | peer가 수행할 작업. `Init`, `Prune`, `Review`, `Render`가 각자 필요한 옵션을 소유한다. | [cli.rs](src/cli.rs#L15) |
| `OutputFormat` | enum | `peer render --format`이 받는 출력 형식. 터미널, Markdown, GitHub, GitLab 중 하나를 선택한다. | [cli.rs](src/cli.rs#L134) |
| `Config` | struct | `.peer/config.toml`을 읽은 결과. 리뷰 범위 제한, 모델, 단계별 설정, 호스팅 서비스 설정을 한데 묶는다. | [config.rs](src/config.rs#L13) |
| `VersionProbe` | struct | 전체 설정을 읽기 전에 TOML의 `version`만 읽어 지원하는 버전인지 판단하는 함수 내부 구조체. | [config.rs](src/config.rs#L155) |
| `ReviewConfig` | struct | 한 번의 리뷰에 허용하는 최대 커밋 수를 정한다. | [config.rs](src/config.rs#L39) |
| `LlmConfig` | struct | 기본 공급자와 모델, 개별 단계가 재정의하지 않았을 때 적용할 반복 한도를 담는다. | [config.rs](src/config.rs#L45) |
| `StagesConfig` | struct | 네 리뷰 단계의 이름을 각각의 `StageConfig`에 대응시킨다. | [config.rs](src/config.rs#L54) |
| `StageConfig` | struct | 한 단계의 반복 한도 재정의 값. 값이 없으면 `LlmConfig`의 한도를 따른다. | [config.rs](src/config.rs#L67) |
| `GitHubConfig` | struct | GitHub 명령이 기본값으로 쓸 선택적 저장소 이름을 담는다. | [config.rs](src/config.rs#L27) |
| `GitLabConfig` | struct | GitLab 명령이 기본값으로 쓸 선택적 프로젝트 경로를 담는다. | [config.rs](src/config.rs#L33) |
| `RemoveRepoExample` | struct | `init`이 저장소를 지정해 설정 파일을 만들 때 해당 서비스의 예시 주석을 지우는 TOML 방문자. | [init/mod.rs](src/init/mod.rs#L122) |
| `PeerError` | enum | 초기화와 설정 탐색 등의 호출자가 받는 오류. 잘못된 설정, Git 실패, 원인을 동반한 내부 오류를 구분한다. | [error.rs](src/error.rs#L6) |

## Git과 변경 추출

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `CommitHash` | struct | 검증한 소문자 16진수 커밋 식별자. 전체 해시와 축약 해시를 담을 수 있고, 리비전을 실제 커밋으로 해석하거나 접두사 일치를 검사한다. | [git/commit_hash.rs](src/git/commit_hash.rs#L9) |
| `GitError` | enum | Git 프로세스 실행, 종료 상태, 출력 디코딩, 리비전 해석 또는 해시 검증이 실패한 이유. | [git/error.rs](src/git/error.rs#L4) |
| `InvalidCommitHashReason` | enum | 해시 문자열을 거부한 구체적인 이유. 너무 짧거나 길거나 허용하지 않는 문자를 포함한 경우를 구분한다. | [git/error.rs](src/git/error.rs#L31) |
| `Extractor` | struct | 프로젝트 루트를 기준으로 커밋, diff, 파일 내용, 트리, 검색 결과를 읽는다. 리뷰 입력 수집기와 Pi 읽기 도구 서버가 함께 사용한다. | [extract/mod.rs](src/extract/mod.rs#L20) |
| `ExtractError` | enum | Git 조회나 출력 해석 실패, 잘못된 저장소 상대 경로·줄 범위·검색 인자 등을 추출 호출자에게 전달한다. | [extract/error.rs](src/extract/error.rs#L7) |
| `CommitList` | struct | 두 점 범위의 원래 표기와 양 끝 해시, 범위에 속한 커밋의 순서를 담는다. | [extract/commit_list.rs](src/extract/commit_list.rs#L9) |
| `CommitMessage` | struct | 실제 커밋 해시와 해당 커밋의 메시지를 짝지은 조회 결과. | [extract/commit_message.rs](src/extract/commit_message.rs#L9) |
| `CommitDiff` | struct | 커밋 하나가 도입한 패치와 그 커밋의 해시. | [extract/commit_diff.rs](src/extract/commit_diff.rs#L9) |
| `RangeDiff` | struct | 두 리비전의 트리를 비교한 누적 패치. 양 끝 해시와 최종적으로 차이가 나는 파일 경로도 담는다. | [extract/range_diff.rs](src/extract/range_diff.rs#L9) |
| `CommitFiles` | struct | 한 로컬 커밋의 해시와 그 커밋에서 바뀐 파일 목록. | [extract/commit_files.rs](src/extract/commit_files.rs#L31) |
| `FileStatus` | enum | 파일에 일어난 변경 종류. 추가, 수정, 삭제, 이름 변경, 복사, 타입 변경을 구분한다. | [extract/commit_files.rs](src/extract/commit_files.rs#L12) |
| `RawFileEntry` | struct | Git의 이름·상태 출력에서 읽은 중간 항목. 변경 종류와 경로, 이름 변경·복사 시 원래 경로를 담는다. | [extract/commit_files.rs](src/extract/commit_files.rs#L37) |
| `FileEntry` | struct | 바이너리 여부까지 판별한 변경 파일 한 개. `CommitFiles.files`의 원소다. | [extract/commit_files.rs](src/extract/commit_files.rs#L22) |
| `FileContent` | enum | 특정 리비전에서 읽은 파일. 텍스트면 내용과 선택한 줄 범위를, 바이너리면 바이트 크기를 반환한다. | [extract/file_content.rs](src/extract/file_content.rs#L12) |
| `FileContentRange` | struct | 파일에서 읽을 시작 줄과 끝 줄. 양 끝을 포함하는 1부터 시작하는 범위다. | [extract/file_content.rs](src/extract/file_content.rs#L28) |
| `RawFileContentRange` | struct | 역직렬화 중 받은 두 줄 번호. 검증을 거쳐 `FileContentRange`가 된다. | [extract/file_content.rs](src/extract/file_content.rs#L39) |
| `FileDiff` | struct | 두 리비전 사이에서 지정한 경로 하나의 패치와 크기 제한으로 잘렸는지를 담는다. | [extract/file_diff.rs](src/extract/file_diff.rs#L13) |
| `TreeEntryKind` | enum | Git 트리 항목의 종류. 파일, 디렉터리, 서브모듈을 구분한다. | [extract/list_tree.rs](src/extract/list_tree.rs#L14) |
| `TreeEntry` | struct | 특정 리비전에 있는 경로 하나와 그 트리 항목 종류. | [extract/list_tree.rs](src/extract/list_tree.rs#L21) |
| `TreeListing` | struct | 트리 조회로 반환한 항목 목록과 개수 제한 때문에 생략된 항목이 있는지를 담는다. | [extract/list_tree.rs](src/extract/list_tree.rs#L27) |
| `GrepResult` | struct | 저장소 검색에서 반환한 텍스트 줄과 출력이 잘렸는지를 담는다. | [extract/grep.rs](src/extract/grep.rs#L15) |
| `Hunk` | struct | unified diff의 한 블록을 읽는 동안 변경 전후 줄 번호와 각 범위의 끝을 추적한다. 두 서비스의 댓글 좌표 계산에 쓰인다. | [patch.rs](src/patch.rs#L2) |

## 리뷰 입력과 파이프라인

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `ReviewTarget` | enum | 로컬 Git에서 해석한 리뷰 대상. 단일 커밋 또는 양 끝 해시와 실제 검토 순서가 있는 커밋 범위다. | [review/mod.rs](src/review/mod.rs#L17) |
| `ReviewTargetError` | enum | 대상 해석이나 검증을 중단한 이유. 잘못된 범위, 커밋 수 초과, 병합 커밋, MR과 로컬 이력의 불일치 등을 나타낸다. | [review/mod.rs](src/review/mod.rs#L202) |
| `ReviewContext` | struct | 리뷰 전에 확보한 제목, 설명, 토론 스레드. 로컬 파일이나 PR·MR에서 수집해 첫 단계에 전달한다. | [context/review.rs](src/context/review.rs#L10) |
| `ReviewContextError` | enum | 로컬 리뷰의 설명·댓글 파일을 읽거나 댓글 JSON을 해석할 때 발생하는 오류. | [context/review.rs](src/context/review.rs#L58) |
| `ReviewCommentThread` | struct | 같은 대화에 속한 댓글 묶음. 선택적으로 관련 커밋과 파일 위치를 지정한다. | [context/review.rs](src/context/review.rs#L100) |
| `ReviewThreadComment` | struct | 스레드 안의 발언 한 개. 작성자와 본문을 담는다. | [context/review.rs](src/context/review.rs#L109) |
| `ReviewCommentLocation` | struct | 기존 토론이 달린 경로와 선택적 줄 번호. 댓글 문맥을 입력으로 전달할 때 사용한다. | [context/review.rs](src/context/review.rs#L115) |
| `ReviewCommitInput` | struct | 한 커밋을 검토하는 데 필요한 해시, 메시지, 변경 파일, 패치를 묶는다. | [review/input.rs](src/review/input.rs#L11) |
| `ReviewInput` | struct | 모든 단계가 공유하는 리뷰 입력. 전체 문맥, base와 head, 순서가 정해진 커밋별 입력, 누적 diff와 그 경로를 담는다. | [review/input.rs](src/review/input.rs#L19) |
| `ReviewSummary` | struct | 결과를 생성한 peer 버전을 기록하는 리뷰 메타데이터. | [review/mod.rs](src/review/mod.rs#L27) |
| `PipelineStageResult` | enum | 네 단계의 `StageRun<R>`을 한 목록에 담기 위한 enum. 각 경우에 맞는 구체적인 보고서 타입을 보존한다. | [review/pipeline.rs](src/review/pipeline.rs#L22) |
| `PipelineExecutionError` | struct | 실행하지 못했거나 유효한 결과를 얻지 못한 단계의 이름, 대상, 사유와 확보한 사용량. 파이프라인이 오류 목록에 기록한다. | [review/pipeline.rs](src/review/pipeline.rs#L68) |
| `PipelineReviewResult` | struct | 리뷰 한 번의 내부 최종 결과. 요약, 커밋 순서, 단계 결과, 실행 오류를 모아 CLI가 성공 여부를 판단하고 JSON을 만들게 한다. | [review/pipeline.rs](src/review/pipeline.rs#L89) |
| `PipelineRunError` | enum | 리뷰 입력 수집이나 모델 식별자 생성에 실패해 파이프라인 결과 자체를 만들 수 없는 경우. | [review/pipeline.rs](src/review/pipeline.rs#L103) |

## 단계 실행과 보고서

### 단계 계약과 실행 결과

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `ReviewStage` | trait | 네 단계가 구현하는 계약. 자신의 종류·대상·예상 커밋·요청을 제공하고 제출된 보고서를 검증한다. | [stage/contract.rs](src/stage/contract.rs#L84) |
| `ReviewStage::Report` | 연관 타입 | 각 `ReviewStage` 구현이 선택하는 연관 타입. 직렬화·역직렬화할 수 있어야 하며, 같은 실행기로 서로 다른 보고서를 처리하게 한다. | [stage/contract.rs](src/stage/contract.rs#L85) |
| `StageKind` | enum | 파이프라인 안에서 문맥, 지식, 품질, 보안 단계를 식별한다. 단계별 설정과 캐시 이름을 선택할 때도 쓰인다. | [stage/contract.rs](src/stage/contract.rs#L13) |
| `StageTarget` | enum | 한 단계가 평가한 커밋 또는 양 끝 해시로 표현한 범위. 단계 결과·오류에 함께 기록한다. | [stage/result.rs](src/stage/result.rs#L58) |
| `StageRequest` | struct | 단계가 구성한 시스템 프롬프트, 작업 프롬프트, 사용 가능한 읽기 도구 목록. | [stage/contract.rs](src/stage/contract.rs#L47) |
| `StageRunConfig` | struct | 이번 단계 실행에 적용할 모델, 최대 반복 횟수, Pi 세션 재개 여부. | [stage/runner.rs](src/stage/runner.rs#L16) |
| `StageCacheParams<'a>` | struct | 단계 종류, 대상, 예상 커밋, 요청을 묶어 완료 보고서 키와 세션 키의 해시 입력으로 쓴다. | [stage/runner.rs](src/stage/runner.rs#L95) |
| `CachedReport<R>` | struct | 검증을 마친 완료 보고서와 원래의 반복 횟수·사용량. 캐시가 적중하면 이 값들로 실행 결과를 복원한다. | [stage/runner.rs](src/stage/runner.rs#L104) |
| `WireOutcome<R>` | enum | Pi 도구가 제출한 JSON을 단계 실행기가 해석하는 형식. 완료 보고서와 추가 질문 제출을 구분한다. | [stage/runner.rs](src/stage/runner.rs#L112) |
| `StageOutcome<R>` | enum | 단계가 도달한 상태. `Completed`에는 보고서, `Blocked`에는 추가 질문, `Exhausted`에는 한도 소진 사유가 들어간다. | [stage/contract.rs](src/stage/contract.rs#L62) |
| `StageRun<R>` | struct | 대상과 커밋 순서, 단계 상태, 반복 횟수와 사용량을 기록한 한 번의 실행 결과. 타입 인자 `R`은 완료 보고서의 형태다. | [stage/contract.rs](src/stage/contract.rs#L75) |
| `StageRunError` | enum | 캐시 키 생성, Pi 실행, 제출 JSON 해석, 질문·보고서 검증 실패를 나타낸다. 확보한 사용량을 파이프라인 오류로 넘길 수 있다. | [stage/runner.rs](src/stage/runner.rs#L23) |
| `ClarificationQuestion` | struct | 현재 단계를 완료하기 위해 필요한 답과 그 답이 필요한 이유. 추가 문맥을 요청할 때 사용한다. | [stage/contract.rs](src/stage/contract.rs#L55) |

### 단계별 보고서

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `ReviewContextStage<'a>` | struct | 제목·설명·댓글·커밋 메시지와 누적 diff를 읽고, 문맥 보고서가 실제 입력 출처를 인용하는지 검증하는 단계. | [stage/review_context.rs](src/stage/review_context.rs#L59) |
| `SourcedStatement` | struct | 진술 한 개와 근거가 된 입력의 식별자 목록. 문서화된 의도나 구현 사실을 출처까지 추적할 수 있게 한다. | [stage/review_context.rs](src/stage/review_context.rs#L41) |
| `ReviewContextReport` | struct | 첫 단계가 정리한 요약과 근거 있는 목표, 기대 동작, 범위, 제약, 구현, 검증, 미해결 사항. 후속 단계의 판단 기준이 된다. | [stage/review_context.rs](src/stage/review_context.rs#L48) |
| `KnowledgeStage<'a>` | struct | 전체 변경과 문맥 보고서를 읽고, 유지보수에 필요한 지식 중 빠져 있는 부분과 커밋 구조를 검토하는 단계. | [stage/knowledge.rs](src/stage/knowledge.rs#L112) |
| `KnowledgeQuestionCategory` | enum | 지식 질문의 주제. 목표, 기대 동작, 제약, 근거, 절충점, 운영, 검증, 변경 구조를 구분한다. | [stage/knowledge.rs](src/stage/knowledge.rs#L25) |
| `KnowledgeLocation` | struct | 지식 질문의 근거가 있는 커밋과 그 시점의 파일·줄 위치. | [stage/knowledge.rs](src/stage/knowledge.rs#L65) |
| `KnowledgeQuestion` | struct | 향후 유지보수를 위해 남겨 둔 질문. 질문의 근거와 중요성, 관련 커밋, 선택적 위치를 담는다. 지식 단계가 정상 완료돼도 반환할 수 있다. | [stage/knowledge.rs](src/stage/knowledge.rs#L53) |
| `StructuralRecommendationKind` | enum | 변경을 분할하거나 선행 작업을 분리하고 커밋을 재정렬·통합하는 등 구조 제안의 종류. | [stage/knowledge.rs](src/stage/knowledge.rs#L73) |
| `StructuralRecommendation` | struct | 변경 구성을 어떻게 바꿀지 제안한 항목. 종류, 제안 내용, 근거, 관련 커밋을 담는다. | [stage/knowledge.rs](src/stage/knowledge.rs#L97) |
| `KnowledgeReport` | struct | 지식 단계의 요약, 작성자에게 남길 질문, 변경 구조 제안을 담는다. | [stage/knowledge.rs](src/stage/knowledge.rs#L106) |
| `QualityStage<'a>` | struct | 각 커밋을 문맥·지식 보고서와 함께 검토하고 리뷰 head에도 남아 있는 품질 문제를 찾는 단계. | [stage/quality.rs](src/stage/quality.rs#L32) |
| `QualityReport` | struct | 한 커밋에 대한 품질 검토 요약과 발견한 `Finding` 목록. | [stage/quality.rs](src/stage/quality.rs#L27) |
| `Severity` | enum | 지적 사항의 중요도. 낮은 순서로 `Info`, `Low`, `Medium`, `High`, `Critical`이다. | [stage/result.rs](src/stage/result.rs#L32) |
| `FileLocation` | struct | 리뷰 피드백이 가리키는 파일과 선택적 줄 번호. 커밋은 이 값을 포함하는 지적이나 질문이 지정한다. | [stage/result.rs](src/stage/result.rs#L41) |
| `Finding` | struct | 품질 지적 한 건. 대상 커밋, 중요도, 메시지와 선택적 파일 위치를 담는다. | [stage/result.rs](src/stage/result.rs#L48) |
| `SecurityStage<'a>` | struct | 각 커밋을 대상으로 리뷰 head에도 남아 있는 보안 문제를 검토하고 제출된 근거를 검증하는 단계. | [stage/security.rs](src/stage/security.rs#L45) |
| `SecurityFinding` | struct | 커밋·위치·중요도·메시지에 더해 공격자가 제어할 수 있는 값, 민감한 동작, 예상 영향을 설명하는 보안 지적. | [stage/security.rs](src/stage/security.rs#L27) |
| `SecurityReport` | struct | 한 커밋의 보안 검토 요약과 `SecurityFinding` 목록. | [stage/security.rs](src/stage/security.rs#L40) |
| `StageFailure` | enum | 단계 실패를 출력에 담는 형식. 반복 한도 소진 사유 또는 추가 문맥을 얻기 위한 질문 목록을 보관한다. | [stage/result.rs](src/stage/result.rs#L12) |
| `StageResult` | struct | 단계 이름, 요약, 지적, 실패, 사용량을 한 구조체로 담는 단일 단계 결과. 렌더러에 별도 변환 경로가 있고 테스트에서 이 경로를 사용한다. | [stage/result.rs](src/stage/result.rs#L73) |
| `LlmModelUsage` | struct | 공급자·모델 한 쌍의 입력·출력 토큰, 캐시 읽기·쓰기 토큰, 달러 기준 비용. | [llm/result.rs](src/llm/result.rs#L6) |
| `LlmUsage` | struct | 같은 공급자와 모델의 사용량을 합산한 목록. 단계별 사용량과 리뷰 전체 합계를 같은 형식으로 표현한다. | [llm/result.rs](src/llm/result.rs#L18) |

## 캐시

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `CacheStore` | struct | 프로젝트의 캐시 루트를 기준으로 버전별 JSON 값을 읽고 쓰고 삭제한다. 완료 보고서와 Pi 세션 기록이 같은 저장소를 쓴다. | [cache/store.rs](src/cache/store.rs#L30) |
| `CacheKey` | struct | 캐시 항목의 네임스페이스와 입력 해시. 같은 입력도 네임스페이스가 다르면 별도 항목으로 저장한다. | [cache/key.rs](src/cache/key.rs#L8) |
| `CacheVersion` | struct | 캐시 디렉터리 이름에서 읽은 major·minor 버전. 기본 `prune`이 현재 버전보다 오래된 디렉터리를 고를 때 비교한다. | [cache/key.rs](src/cache/key.rs#L36) |
| `CacheKeyError` | struct | 캐시 키의 입력값을 해시하기 전에 JSON으로 직렬화하지 못한 오류. | [cache/error.rs](src/cache/error.rs#L5) |
| `CacheReadError` | enum | 캐시 파일을 읽지 못한 경우와 내용을 요청한 타입으로 역직렬화하지 못한 경우를 구분한다. | [cache/error.rs](src/cache/error.rs#L32) |
| `CacheWriteError` | enum | 디렉터리 준비, 직렬화, 임시 파일 쓰기, 최종 경로로 이름 바꾸기 등 캐시 저장이 실패한 지점을 담는다. | [cache/error.rs](src/cache/error.rs#L90) |
| `CacheRemoveError` | struct | 단일 캐시 항목을 삭제하지 못했을 때 대상 경로와 파일시스템 오류를 담는다. | [cache/error.rs](src/cache/error.rs#L67) |
| `CachePruneError` | enum | 캐시 정리 중 버전 판독, 루트·항목 검사, 목록 읽기, 삭제 등이 실패한 이유. | [cache/error.rs](src/cache/error.rs#L110) |

## Pi 실행과 통신

### 런타임과 세션

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `ModelRef` | struct | 공급자 이름과 모델 ID를 짝지은 실행 대상. 생성 시 각각 비어 있거나 앞뒤에 공백이 있는지 검사한다. | [pi/model.rs](src/pi/model.rs#L4) |
| `ModelRefError` | enum | 잘못 입력된 값이 공급자 이름인지 모델 ID인지 알려 준다. | [pi/model.rs](src/pi/model.rs#L10) |
| `PiDependency` | struct | 로컬에서 발견하고 버전을 확인한 Pi 실행 파일 경로와 버전 문자열. | [pi/dependency.rs](src/pi/dependency.rs#L11) |
| `DependencyError` | enum | Pi 실행 파일을 찾거나 시작할 수 없거나, 버전 명령이 실패하거나, 지원 버전과 일치하지 않을 때 반환한다. | [pi/dependency.rs](src/pi/dependency.rs#L17) |
| `MaterializedAssets` | struct | 캐시에 풀어 놓은 Pi 런타임 자원의 루트, 확장 진입점 경로, 내용 해시. | [pi/assets.rs](src/pi/assets.rs#L51) |
| `AssetError` | struct | 내장 런타임 파일을 준비하다 실패한 경로와 입출력 오류. | [pi/assets.rs](src/pi/assets.rs#L58) |
| `PiProcessOptions` | struct | Pi 자식 프로세스를 시작할 실행 파일, 작업 디렉터리, 세션·에이전트 경로, 확장과 소켓 경로를 지정한다. | [pi/process.rs](src/pi/process.rs#L8) |
| `PiProcess` | struct | 막 시작한 Pi 자식 프로세스와 표준 입출력 핸들. 러너가 인수해 RPC 연결을 구성한다. | [pi/process.rs](src/pi/process.rs#L19) |
| `PiRuntime` | struct | 프로젝트 루트와 캐시를 보관한다. 실행 요청이 들어오면 러너를 준비해 재사용하고 RPC 연결이 실패하면 폐기한다. | [pi/runtime.rs](src/pi/runtime.rs#L13) |
| `PiRunner` | struct | 살아 있는 Pi 프로세스, RPC 클라이언트와 도구 서버를 소유한다. 세션을 선택하고 설정을 전송한 뒤 결과와 사용량을 수집한다. | [pi/runner.rs](src/pi/runner.rs#L206) |
| `PiRunRequest` | struct | 러너에 전달하는 실행 한 건. 세션 키, 모델, 확장 설정, 프롬프트, 재개 여부를 묶는다. | [pi/runner.rs](src/pi/runner.rs#L24) |
| `PiRunResult` | struct | Pi가 제출한 결과 JSON, 반복 횟수, 사용량과 세션 ID. 단계 실행기가 JSON을 해당 단계의 보고서나 질문으로 해석한다. | [pi/runner.rs](src/pi/runner.rs#L34) |
| `PiRunError` | enum | 의존성·자원·프로세스·도구 서버 준비 실패부터 RPC·세션 캐시 오류, 잘못된 상태와 턴 한도 소진까지 구분한다. | [pi/runner.rs](src/pi/runner.rs#L72) |
| `PiRunFailure` | struct | `PiRunError`와 실패 시점에 얻은 선택적 사용량. 보고서를 얻지 못한 실행의 비용도 전달할 수 있다. | [pi/runner.rs](src/pi/runner.rs#L42) |
| `SessionRecord` | struct | 재개를 위해 캐시에 저장하는 세션 ID, 캐시 버전 루트 기준 상대 경로, 마지막 실행 상태. | [pi/runner.rs](src/pi/runner.rs#L186) |
| `SessionStatus` | enum | 세션 기록의 상태. `Running`, `Exhausted`, `FailedTransient`는 재개 후보이며 `Completed`, `FailedTerminal`도 종료 상태로 기록한다. | [pi/runner.rs](src/pi/runner.rs#L176) |
| `WaitOutcome` | enum | RPC 이벤트 대기를 끝낸 이유. 실제 제출 값과 반복 횟수를 받았거나, 제출 없이 턴 한도에 도달한 경우다. | [pi/runner.rs](src/pi/runner.rs#L541) |

### 실행 프로토콜

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `StageKind` | enum | Pi에 전달하는 프로토콜의 단계 식별자. 단계 실행기가 Rust 도메인의 `stage::StageKind`를 이 enum으로 변환한다. | [pi/protocol.rs](src/pi/protocol.rs#L12) |
| `ReadTool` | enum | Pi 확장에 허용할 저장소 읽기 연산의 이름. 커밋 메시지·diff·파일 목록·커밋 범위·파일 내용·파일 diff·트리·검색을 포함한다. | [pi/protocol.rs](src/pi/protocol.rs#L21) |
| `TerminalTool` | enum | 모델이 현재 단계를 끝낼 때 호출할 도구. 단계별 보고서 제출과 추가 문맥 요청을 구분한다. | [pi/protocol.rs](src/pi/protocol.rs#L34) |
| `Operation` | enum | Pi에 맡길 작업을 나타내는 태그가 있는 값. 현재 `Stage`는 단계, 대상 문자열, 예상 커밋을 담는다. | [pi/protocol.rs](src/pi/protocol.rs#L44) |
| `RunConfig` | struct | Pi 확장의 한 실행에 적용할 작업, 시스템 프롬프트, 허용 도구, 최대 턴 수, 도구 계약의 내용 해시. | [pi/protocol.rs](src/pi/protocol.rs#L54) |
| `ConfigureEnvelope<'a>` | struct | 직렬화한 실행 설정의 해시와 설정 본문을 함께 전달하는 봉투. 러너는 확장의 설정 완료 알림에서 같은 해시를 확인한다. | [pi/runner.rs](src/pi/runner.rs#L627) |

### RPC와 저장소 조회 도구

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `ProcessClient` | type | Pi 자식의 stdout을 버퍼링해 읽고 stdin에 쓰는 구체적인 `RpcClient` 타입의 별칭. | [pi/runner.rs](src/pi/runner.rs#L204) |
| `RpcClient<R, W>` | struct | 읽기·쓰기 스트림으로 Pi 명령을 보내고 응답을 받는다. 응답 대기 중 먼저 도착한 이벤트는 큐에 보관한다. | [pi/rpc/client.rs](src/pi/rpc/client.rs#L77) |
| `RpcRequest` | struct | 클라이언트가 부여한 ID와 명령 필드들을 같은 JSON 객체로 보내는 RPC 요청. | [pi/rpc/client.rs](src/pi/rpc/client.rs#L26) |
| `RpcResponse` | struct | 요청 ID, 명령명, 성공 여부를 담은 Pi RPC 응답. 성공 데이터나 오류 메시지를 선택적으로 포함한다. | [pi/rpc/client.rs](src/pi/rpc/client.rs#L13) |
| `RpcError` | enum | JSON 레코드 입출력, 허용되지 않는 명령 형식이나 ID, 명령 거절 또는 더 쓸 수 없는 연결을 나타낸다. | [pi/rpc/client.rs](src/pi/rpc/client.rs#L33) |
| `CodecError` | enum | 줄 단위 JSON 통신에서 입출력 실패, 예기치 않은 EOF, 잘못된 JSON, 레코드 크기 초과를 구분한다. | [pi/rpc/codec.rs](src/pi/rpc/codec.rs#L14) |
| `ToolServer` | struct | Pi 확장의 저장소 읽기 요청을 받는 로컬 Unix 소켓 서버. 소켓 경로와 비동기 작업의 수명을 관리한다. | [pi/tool_server.rs](src/pi/tool_server.rs#L24) |
| `ToolRequest` | struct | 확장이 소켓에 보내는 요청. 요청 ID, 읽기 도구 이름, 도구별 인자 JSON을 담는다. | [pi/tool_server.rs](src/pi/tool_server.rs#L111) |
| `ToolResponse` | struct | Rust 서버가 보내는 소켓 응답. 요청 ID와 성공 여부, 결과 JSON 또는 오류 문구를 담는다. | [pi/tool_server.rs](src/pi/tool_server.rs#L118) |
| `ToolExecutionError` | enum | 요청한 도구나 인자가 잘못됐거나, 요청 뒤에 추가 데이터가 있거나, Git 조회·결과 직렬화에 실패한 경우. | [pi/tool_server.rs](src/pi/tool_server.rs#L202) |
| `RevisionArguments` | struct | 커밋 메시지·커밋 diff·변경 파일 조회가 공통으로 받는 리비전 하나. | [pi/tool_server.rs](src/pi/tool_server.rs#L252) |
| `RangeArguments` | struct | 커밋 목록을 조회할 시작 리비전과 끝 리비전. | [pi/tool_server.rs](src/pi/tool_server.rs#L258) |
| `FileArguments` | struct | 특정 리비전에서 읽을 파일 경로와 선택적 줄 범위. | [pi/tool_server.rs](src/pi/tool_server.rs#L265) |
| `FileDiffArguments` | struct | 한 파일의 diff를 조회할 두 리비전과 경로. | [pi/tool_server.rs](src/pi/tool_server.rs#L273) |
| `ListTreeArguments` | struct | 트리를 조회할 리비전, 선택적 하위 경로, 재귀 탐색 여부. | [pi/tool_server.rs](src/pi/tool_server.rs#L281) |
| `GrepArguments` | struct | 검색할 리비전과 검색어, 선택적 경로와 주변 문맥 줄 수. | [pi/tool_server.rs](src/pi/tool_server.rs#L290) |

## 렌더링과 게시 준비

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `RenderDocument` | struct | `peer review`가 JSON으로 쓰고 `peer render`가 읽는 리뷰 문서. 커밋 순서와 단계 상태, 질문·제안·지적, 선택적 요약과 GitLab 출처를 담는다. | [render/mod.rs](src/render/mod.rs#L24) |
| `RenderDocumentWire` | struct | JSON 직렬화·역직렬화를 담당하는 문서 표현. 출력 시 전체 사용량을 계산하고 입력 시에는 단계·문맥 사용량에서 합계를 다시 구할 수 있게 한다. | [render/mod.rs](src/render/mod.rs#L37) |
| `RenderFinding` | struct | 출력 형식에 공통으로 쓰는 지적 항목. 커밋, 중요도, 메시지, 위치를 담고 보안 지적이면 보안 문맥도 붙인다. | [render/mod.rs](src/render/mod.rs#L112) |
| `RenderSecurityContext` | struct | 출력용 보안 근거 세 가지. 공격자가 통제하는 값, 영향을 받는 민감한 동작, 예상 영향을 함께 표시한다. | [render/mod.rs](src/render/mod.rs#L124) |
| `RenderStage` | struct | 문서에 표시할 단계 한 건. 단계 이름과 대상, 출력용 상태를 묶는다. | [render/mod.rs](src/render/mod.rs#L131) |
| `RenderStageOutcome` | enum | 사용자에게 표시할 단계 상태. 완료 결과는 피드백 유무에 따라 `Clean` 또는 `Issues`이고, 미완료 상태는 `Exhausted` 또는 `Failed`다. | [render/mod.rs](src/render/mod.rs#L139) |
| `RenderStageFailure` | enum | 출력 문서의 실패 상세. 단계가 제출한 실패와 실행 계층의 오류를 구분해 각 경우에 확보한 요약·사유·사용량을 담는다. | [render/mod.rs](src/render/mod.rs#L163) |
| `RenderStageErrorRef<'a>` | enum | 여러 출력기가 실패를 표시할 때 원래 사유나 단계 오류를 빌려 보는 참조형 enum. | [render/mod.rs](src/render/mod.rs#L177) |
| `RenderStageParts` | struct | 단계 하나를 문서에 합치기 직전의 표현. 출력용 단계 상태와 그 단계에서 나온 질문·제안·지적을 분리해 보관한다. | [render/mod.rs](src/render/mod.rs#L314) |
| `RenderStageOutput` | struct | 완료 보고서에서 꺼낸 질문·제안·지적 목록. 목록이 비어 있는지 판단해 단계 표시를 정한다. | [render/mod.rs](src/render/mod.rs#L352) |
| `ReviewCounts` | struct | 요약에 쓸 중요도별 지적 수, 한도 소진 단계 수, 실패 단계 수를 모은다. | [render/mod.rs](src/render/mod.rs#L184) |
| `RenderOptions` | struct | CLI 형식과 저장소 조합을 검증한 뒤 렌더러에 전달하는 옵션. | [render/mod.rs](src/render/mod.rs#L712) |
| `RenderFormat` | enum | 실제 사용할 터미널·Markdown·GitHub·GitLab 렌더러를 지정한다. 호스팅 형식은 링크에 사용할 저장소 문자열도 가진다. | [render/mod.rs](src/render/mod.rs#L717) |
| `RenderOptionsError` | enum | 저장소 누락, 잘못된 저장소 경로, 저장소와 출력 형식의 맞지 않는 조합을 설명한다. | [render/mod.rs](src/render/mod.rs#L851) |
| `RenderError` | enum | 리뷰 문서를 JSON 출력으로 직렬화하는 과정의 오류. | [render/mod.rs](src/render/mod.rs#L824) |
| `DocumentParts` | struct | 호스팅 서비스용으로 렌더링한 요약·문맥·단계 본문과 질문·제안·지적 본문 목록. 전체 출력과 개별 댓글 게시가 함께 쓴다. | [render/hosted.rs](src/render/hosted.rs#L19) |
| `Platform` | enum | 호스팅 본문의 링크와 텍스트 처리 규칙을 GitHub 또는 GitLab 중에서 고른다. | [render/hosted.rs](src/render/hosted.rs#L481) |
| `Format<'a>` | struct | 플랫폼과 저장소를 묶어 해당 서비스의 Markdown 표기와 커밋·파일 링크를 만든다. | [render/hosted.rs](src/render/hosted.rs#L486) |
| `FeedbackKind` | enum | 게시할 피드백이 질문, 구조 제안, 지적 중 어디에 속하는지 나타낸다. | [feedback.rs](src/feedback.rs#L12) |
| `Feedback` | struct | 댓글로 게시할 한 항목. 본문, 중복 확인용 지문, 종류, 선택적 커밋·위치를 묶는다. | [feedback.rs](src/feedback.rs#L18) |
| `PreparedReview` | struct | 특정 저장소에 게시할 수 있도록 준비한 피드백 목록과 요약 지문, 본문 조각. 어떤 항목이 이미 게시됐는지 확인한 뒤 남은 본문을 조립한다. | [feedback.rs](src/feedback.rs#L26) |

## GitHub

### 클라이언트와 PR 입력

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `GhClient` | struct | 실행 파일 경로와 제한 시간을 보관하고 비대화형 `gh` 프로세스를 실행한다. 호출자는 원시 출력을 받아 명령별로 해석한다. | [gh/mod.rs](src/gh/mod.rs#L84) |
| `GhInvocation` | struct | 한 번의 `gh` 호출에 넘길 인자와 선택적 표준 입력 바이트. 댓글 본문도 표준 입력으로 전달할 수 있다. | [gh/mod.rs](src/gh/mod.rs#L13) |
| `GhOutput` | struct | `gh`의 종료 상태, stdout, stderr. 실패 종료여도 상위 계층이 HTTP 응답을 판독할 수 있다. | [gh/mod.rs](src/gh/mod.rs#L28) |
| `GhRunError` | enum | `gh` 시작·입출력·시간 초과·비정상 종료 오류. 게시 요청이 이미 실행됐을 가능성을 판단할 때도 쓴다. | [gh/mod.rs](src/gh/mod.rs#L35) |
| `Repository` | struct | GitHub 저장소의 검증된 소유자와 이름. CLI 인자, API 경로, 게시 링크를 구성하는 기준이다. | [github/repository.rs](src/github/repository.rs#L6) |
| `PullRequestInput<'a>` | struct | 저장소 참조와 0이 아닌 PR 번호. 같은 PR의 메타데이터·댓글·커밋을 조회하는 명령들이 공유한다. | [github/commands/pull_request.rs](src/github/commands/pull_request.rs#L10) |
| `PullRequest` | struct | API에서 읽은 PR 제목·본문, base와 head, 커밋 수. 댓글을 수집하기 전후에 PR 상태와 커밋 목록의 일관성을 검사한다. | [github/commands/types.rs](src/github/commands/types.rs#L9) |
| `CommitRef` | struct | PR의 한쪽 끝 또는 목록에 있는 커밋의 SHA와 선택적 저장소 정보. head 저장소는 포크의 댓글을 찾는 데 쓰인다. | [github/commands/types.rs](src/github/commands/types.rs#L18) |
| `RepositoryRef` | struct | PR 응답에 포함된 저장소의 전체 이름을 읽는 작은 구조체. 이 값에서 원본 저장소 경로를 얻는다. | [github/commands/types.rs](src/github/commands/types.rs#L24) |
| `GitHubReviewInput` | struct | 원격 입력 수집을 마친 결과. 공통 `ReviewContext`와 검증한 PR 커밋 목록을 로컬 대상 해석기로 넘긴다. | [github/review.rs](src/github/review.rs#L150) |
| `Collection<T>` | struct | API 페이지들에서 모은 항목과 저장소 접근 가능 여부. 접근할 수 없는 포크를 건너뛴 경우도 나타낸다. | [github/commands/api.rs](src/github/commands/api.rs#L14) |
| `Response<'a>` | struct | `gh api --include` 출력에서 분리한 HTTP 상태, 헤더, 본문 바이트. 페이지 이동, 오류 판별, JSON 디코딩에 쓴다. | [github/commands/api.rs](src/github/commands/api.rs#L19) |
| `ErrorBody` | struct | GitHub API 오류 본문의 `message`를 읽어 요청 제한이나 권한 문제를 판별하는 함수 내부 구조체. | [github/commands/api.rs](src/github/commands/api.rs#L243) |
| `CommandError` | enum | `gh` 실행과 API 호출 계층의 오류. HTTP 상태, 요청 제한, 권한, JSON 해석, 페이지 이동 오류 등을 보존한다. | [github/commands/error.rs](src/github/commands/error.rs#L6) |
| `GitHubError` | enum | GitHub 리뷰 입력 수집·게시 호출자가 받는 오류. 명령 오류 외에도 저장소 설정, 불완전한 커밋 목록, 도중에 바뀐 PR을 표현한다. | [github/error.rs](src/github/error.rs#L6) |

### 토론과 댓글 게시

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `User` | struct | 댓글이나 리뷰 작성자의 GitHub 로그인 이름. | [github/commands/types.rs](src/github/commands/types.rs#L29) |
| `IssueComment` | struct | PR 대화 탭의 일반 댓글. ID·작성 시각·작성자·본문을 리뷰 문맥으로 옮긴다. | [github/commands/types.rs](src/github/commands/types.rs#L34) |
| `PullRequestReview` | struct | GitHub에 제출한 리뷰 한 건. 제출 상태, 시각, 본문, 검토한 커밋을 담는다. | [github/commands/types.rs](src/github/commands/types.rs#L42) |
| `ReviewComment` | struct | PR diff에 달린 댓글이나 답글. 부모 댓글 ID, 파일, 현재·원래 커밋과 줄 좌표를 사용해 스레드를 복원한다. | [github/commands/types.rs](src/github/commands/types.rs#L52) |
| `CommitComment` | struct | 개별 커밋에 붙은 댓글. API가 준 패치 내 위치와 실제 diff에서 해석한 선택적 파일 위치를 함께 다룬다. | [github/commands/types.rs](src/github/commands/types.rs#L67) |
| `ThreadKind` | enum | PR 대화, 리뷰, 인라인 스레드, 커밋 댓글을 구별하는 내부 분류. 서로 다른 종류의 토론을 정렬할 때 사용한다. | [github/mapping.rs](src/github/mapping.rs#L16) |
| `CommitInput<'a>` | struct | 특정 저장소의 커밋 하나에 대한 요청. 커밋 변경 파일을 가져오는 명령에 쓰인다. | [github/commands/commit.rs](src/github/commands/commit.rs#L11) |
| `CommitFiles` | struct | GitHub 커밋 API 응답 한 페이지의 `files` 배열을 읽는 내부 구조체. 여러 페이지를 모아 `ChangedFile` 목록을 만든다. | [github/commands/commit.rs](src/github/commands/commit.rs#L17) |
| `ChangedFile` | struct | GitHub diff에 등장한 파일. 현재·이전 파일명, 변경 상태, 선택적 패치로 댓글 위치를 찾는다. | [github/position.rs](src/github/position.rs#L11) |
| `PatchLine` | enum | 패치의 한 행이 변경 후 파일의 몇 번째 줄인지, 또는 삭제된 옛 줄인지를 나타낸다. | [github/position.rs](src/github/position.rs#L133) |
| `CommitCommentPosition` | enum | 기존 커밋 댓글의 해석된 위치. 새 파일 쪽은 경로와 줄을, 삭제된 쪽은 이전 경로를 보존한다. | [github/position.rs](src/github/position.rs#L19) |
| `ListCommitCommentsInput<'a>` | struct | 저장소·커밋과 접근 실패를 건너뛸 수 있는지를 묶은 커밋 댓글 조회 인자. | [github/commands/comments.rs](src/github/commands/comments.rs#L28) |
| `FeedbackComment` | struct | 기존 댓글에서 중복 지문을 찾는 데 필요한 본문과 선택적 URL만 읽는다. | [github/commands/comments.rs](src/github/commands/comments.rs#L16) |
| `ConversationComment` | struct | `gh pr view` 결과에 있는 개별 대화 댓글의 본문과 URL. 공통 `FeedbackComment`로 변환한다. | [github/commands/comments.rs](src/github/commands/comments.rs#L117) |
| `ConversationComments` | struct | `gh pr view --json comments`가 출력하는 최상위 `comments` 배열을 읽는 함수 내부 구조체. | [github/commands/comments.rs](src/github/commands/comments.rs#L112) |
| `PublishedComment` | struct | 성공적으로 게시한 댓글의 URL. 게시 보고서에 추가한다. | [github/commands/comments.rs](src/github/commands/comments.rs#L23) |
| `ReviewCommentTarget` | enum | 새 PR 리뷰 댓글을 특정 파일의 한 줄 또는 파일 전체에 달도록 지정한다. | [github/commands/comments.rs](src/github/commands/comments.rs#L41) |
| `CreateReviewCommentInput<'a>` | struct | 새 리뷰 댓글을 쓸 저장소, PR 번호, 대상 커밋, 본문, 파일·줄 위치를 묶는다. | [github/commands/comments.rs](src/github/commands/comments.rs#L55) |
| `Body<'a>` | struct | `create_review_comment`가 전송하는 JSON 본문. 줄 댓글이면 줄 번호와 side를, 파일 댓글이면 파일 단위임을 나타내는 필드를 채운다. | [github/commands/comments.rs](src/github/commands/comments.rs#L191) |
| `CreateConversationCommentInput<'a>` | struct | PR 대화에 일반 댓글을 달기 위한 저장소, PR 번호, 본문. | [github/commands/comments.rs](src/github/commands/comments.rs#L34) |
| `PrCommentTarget<'a>` | struct | 인라인 게시 중 공유하는 PR 식별자, 현재 head, 커밋 목록, 변경 파일. 피드백을 현행 diff에 배치할 수 있는지 판단한다. | [github/publish.rs](src/github/publish.rs#L62) |
| `ExistingFeedback` | struct | 기존 댓글 본문에서 읽은 지문 집합과 지문별 URL. 중복을 건너뛰거나 응답이 불확실했던 쓰기를 확인한다. | [github/publish.rs](src/github/publish.rs#L57) |
| `PublishReport` | struct | 게시한 댓글 URL과 게시·건너뜀·인라인·사후 확인 건수를 집계한 GitHub 게시 결과. | [github/publish.rs](src/github/publish.rs#L24) |

## GitLab

### 클라이언트와 MR 입력

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `GlabClient` | struct | 실행 파일 경로와 제한 시간을 보관하고 비대화형 `glab` 프로세스를 실행한다. | [glab/mod.rs](src/glab/mod.rs#L86) |
| `GlabInvocation` | struct | 한 번의 `glab` 호출에 넘기는 인자와 선택적 표준 입력 바이트. API 요청 본문을 전달할 때도 쓴다. | [glab/mod.rs](src/glab/mod.rs#L13) |
| `GlabOutput` | struct | `glab`의 종료 상태, stdout, stderr. API 계층에서 상태 코드와 응답 본문을 판독한다. | [glab/mod.rs](src/glab/mod.rs#L28) |
| `GlabRunError` | enum | `glab` 시작·입출력·시간 초과·비정상 종료 오류. 쓰기 명령이 실행됐을 가능성을 구분한다. | [glab/mod.rs](src/glab/mod.rs#L35) |
| `Repository` | struct | GitLab 프로젝트의 검증된 경로. 하위 그룹을 포함할 수 있으며 API에 쓸 경로와 표시용 이름을 구성한다. | [gitlab/repository.rs](src/gitlab/repository.rs#L6) |
| `MergeRequestInput<'a>` | struct | 프로젝트 참조와 프로젝트 안의 MR 번호(IID). MR 정보·목록·토론 API의 공통 요청 대상이다. | [gitlab/commands/merge_request.rs](src/gitlab/commands/merge_request.rs#L10) |
| `MergeRequest` | struct | API에서 받은 MR 제목·설명, 프로젝트·브랜치, SHA와 diff 참조. 검토할 MR을 확인하고 수집·게시 중 변경을 감지한다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L42) |
| `OptionalDiffRefs` | struct | MR 응답에서 개별 SHA가 빠질 수 있는 `diff_refs`를 읽는 중간 구조체. 세 값이 모두 있을 때 `DiffRefs`를 구성한다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L61) |
| `DiffRefs` | struct | GitLab diff를 식별하는 `base_sha`, `start_sha`, `head_sha` 세 값. MR 스냅샷 확인과 토론 위치 전송에 쓰인다. | [gitlab/review.rs](src/gitlab/review.rs#L98) |
| `GitLabReviewSource` | struct | 리뷰한 대상 프로젝트 ID, MR IID, 선택적 소스 프로젝트 ID, diff 참조. 출력 JSON에 남겨 게시할 때 현재 MR과 대조한다. | [gitlab/review.rs](src/gitlab/review.rs#L106) |
| `Source` | enum | `GitLabReviewSource`를 JSON에서 읽을 때 쓰는 함수 내부 enum. `provider` 태그가 `gitlab`인지와 출처 필드의 형태를 확인한다. | [gitlab/review.rs](src/gitlab/review.rs#L120) |
| `GitLabReviewInput` | struct | MR 문맥, API에서 얻은 커밋 목록, 리뷰 출처를 묶는다. 검토할 커밋의 순서는 로컬 Git 이력에서 정한다. | [gitlab/review.rs](src/gitlab/review.rs#L144) |
| `CommitRef` | struct | 커밋 SHA와 선택적인 부모 SHA 목록. 게시 시 해당 커밋 diff의 좌표 기준을 구하는 데 쓰인다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L9) |
| `CommitInput<'a>` | struct | GitLab 프로젝트와 커밋 SHA를 묶어 해당 커밋의 diff나 토론을 조회·게시하는 명령에 전달한다. | [gitlab/commands/merge_request.rs](src/gitlab/commands/merge_request.rs#L26) |
| `Collection<T>` | struct | 페이지를 합친 결과와 프로젝트 접근 가능 여부. 포크가 접근 불가한 경우와 조회에 성공한 빈 목록을 구분한다. | [gitlab/commands/api.rs](src/gitlab/commands/api.rs#L13) |
| `Response<'a>` | struct | `glab api` 출력의 HTTP 상태, 헤더, 본문 바이트. 페이지 이동과 오류 해석에 사용한다. | [gitlab/commands/api.rs](src/gitlab/commands/api.rs#L19) |
| `CommandError` | enum | 명령 실행, HTTP 응답, JSON, 페이지 이동 처리에서 발생한 오류. 위치 거절과 커밋 거절을 구분해 다음 게시 후보를 고를 수 있게 한다. | [gitlab/commands/error.rs](src/gitlab/commands/error.rs#L6) |
| `GitLabError` | enum | 명령 오류와 프로젝트 설정 오류, 아직 준비되지 않았거나 수집 중 바뀐 MR, 불완전한 커밋 목록을 상위 계층에 전달한다. | [gitlab/error.rs](src/gitlab/error.rs#L6) |

### 토론과 댓글 게시

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `Discussion` | struct | 토론 ID와 그 안에 속한 `Note` 목록. 입력 수집기가 이를 리뷰 스레드로 옮긴다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L77) |
| `Note` | struct | 기존 토론의 발언 한 건. 본문과 작성자, 시각, 공개 여부 관련 플래그, 선택적 커밋·위치를 담는다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L83) |
| `User` | struct | GitLab 노트 작성자의 사용자 이름. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L98) |
| `Position` | struct | 기존 노트에 첨부된 diff 위치. 파일·줄 좌표, head SHA와 위치 종류를 API 응답에서 읽는다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L103) |
| `ChangedFile` | struct | GitLab diff의 옛 경로·새 경로, 패치와 파일 상태. 삭제·이름 변경·축약·크기 초과 여부를 좌표 계산에 반영한다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L114) |
| `ListCommitDiscussionsInput<'a>` | struct | 프로젝트의 숫자 ID와 커밋을 지정해 토론을 조회한다. 선택한 포크에 접근할 수 없을 때 건너뛸지도 지정한다. | [gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs#L13) |
| `FeedbackDiscussion` | struct | 중복 확인용으로 읽는 기존 토론. 이 용도에 필요한 `FeedbackNote` 목록을 담는다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L25) |
| `FeedbackNote` | struct | 중복 지문을 확인할 노트 ID와 본문, 시스템·내부·기밀 여부. 게시 이력에 포함할 노트를 가려낸다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L30) |
| `DiscussionPosition` | struct | 새 인라인 토론에 보낼 위치. 세 diff SHA와 변경 전후 경로, 파일 또는 줄 좌표를 담는다. | [gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs#L66) |
| `PositionKind` | enum | 새 토론을 파일 전체에 달지, 변경 후 줄에 달지 지정한다. 줄 토론은 문맥 행에 대응하는 변경 전 줄도 가질 수 있다. | [gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs#L78) |
| `DiscussionTarget<'a>` | struct | 인라인 MR 토론을 연결할 커밋과 그 diff의 `DiscussionPosition`을 함께 가리킨다. | [gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs#L87) |
| `CreateMrDiscussionInput<'a>` | struct | MR 식별자, 본문과 선택적 인라인 대상. 대상이 없으면 일반 MR 토론을 생성한다. | [gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs#L92) |
| `Body<'a>` | struct | `create_mr_discussion`이 전송하는 JSON 본문. 인라인 대상이 있으면 커밋 ID와 위치를 포함한다. | [gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs#L103) |
| `CreateCommitDiscussionInput<'a>` | struct | MR 피드백을 특정 커밋에 토론으로 달기 위한 프로젝트·커밋과 본문. | [gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs#L123) |
| `CreateNoteInput<'a>` | struct | MR에 독립적인 노트를 남기는 요청. 게시기는 요약을 올릴 때 이 값을 만든다. | [gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs#L140) |
| `NoteBody<'a>` | struct | 커밋 토론이나 일반 MR 노트 생성 API에 보내는 본문 문자열 하나의 JSON 객체. | [gitlab/commands/discussions.rs](src/gitlab/commands/discussions.rs#L160) |
| `PublishedNote` | struct | 생성된 노트의 0이 아닌 ID. 게시된 위치의 링크를 만드는 데 쓴다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L15) |
| `PublishedDiscussion` | struct | 토론 생성 응답에 담긴 노트 목록. 첫 노트의 ID로 게시 결과를 기록하거나 필요할 때 재확인한다. | [gitlab/commands/types.rs](src/gitlab/commands/types.rs#L20) |
| `ExistingFeedback` | struct | MR 또는 커밋의 기존 지문 집합과 노트별 지문·URL. 응답이 불확실한 쓰기가 실제로 반영됐는지도 확인한다. | [gitlab/publish.rs](src/gitlab/publish.rs#L175) |
| `PublishReport` | struct | GitLab 노트의 URL과 게시·건너뜀·인라인·사후 확인 건수. 오류가 나기 전까지의 진행 상황도 표현할 수 있다. | [gitlab/publish.rs](src/gitlab/publish.rs#L21) |
| `PublishFailure` | enum | 게시를 중단한 내부 사유. API 오류, 리뷰 스냅샷이나 커밋 불일치, 노트 길이 초과, 쓰기 결과 미확인을 구분한다. | [gitlab/publish.rs](src/gitlab/publish.rs#L90) |
| `PublishError` | struct | 호출자에게 반환하는 게시 오류. `PublishFailure`와 중단 전까지 누적한 `PublishReport`를 함께 보관한다. | [gitlab/publish.rs](src/gitlab/publish.rs#L63) |

## Pi 확장의 TypeScript 타입

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `StageKind` | type | Rust가 보낸 단계 이름을 확장이 받아들이는 문자열 리터럴 타입. 네 단계 중 하나인지 실행 설정을 검사할 때 사용한다. | [extension/protocol.ts](resources/pi/extension/protocol.ts#L27) |
| `ReadTool` | type | 확장이 인식하는 여덟 저장소 조회 도구 이름의 문자열 타입. | [extension/protocol.ts](resources/pi/extension/protocol.ts#L28) |
| `StageTerminalTool` | type | 단계 결과나 추가 질문을 제출하는 도구 이름의 문자열 타입. 현재 단계에 맞는 제출 도구를 고르는 기준이다. | [extension/protocol.ts](resources/pi/extension/protocol.ts#L29) |
| `TerminalTool` | type | `StageTerminalTool`의 별칭. 결과 제출 시 현재 설정이 허용한 도구인지 확인하는 함수에서 쓴다. | [extension/protocol.ts](resources/pi/extension/protocol.ts#L30) |
| `StageOperation` | interface | Rust의 `Operation::Stage`를 받는 객체 형태. 작업 태그, 단계 이름, 대상 문자열, 예상 커밋 배열을 담는다. | [extension/protocol.ts](resources/pi/extension/protocol.ts#L39) |
| `RunConfig` | interface | Rust가 전송한 도구 계약 해시, 작업, 시스템 프롬프트, 허용 도구, 최대 턴 수를 해석하는 인터페이스. | [extension/protocol.ts](resources/pi/extension/protocol.ts#L46) |
| `ConfigureEnvelope` | interface | 설정 본문과 해시를 한 쌍으로 받은 뒤 확장이 현재 세션에 보관하는 값. | [extension/protocol.ts](resources/pi/extension/protocol.ts#L55) |
| `ToolResponse` | interface | 소켓 클라이언트가 Rust 응답에서 기대하는 ID, 성공 여부, 결과 또는 오류. 요청과 응답의 ID가 같은지 검사한다. | [extension/tool-client.ts](resources/pi/extension/tool-client.ts#L5) |
| `GetConfig` | type | 읽기 도구가 호출 시점의 설정을 얻는 콜백. 설정 전이면 `undefined`를 반환한다. | [extension/tools/read.ts](resources/pi/extension/tools/read.ts#L7) |
| `GetConfig` | type | 제출 도구가 현재 설정을 얻는 콜백. 허용된 도구와 현재 단계가 맞는지 검사할 때 호출한다. | [extension/tools/terminal.ts](resources/pi/extension/tools/terminal.ts#L10) |

확장이 모델에 노출하는 제출 도구의 인자 형식은 TypeBox 스키마로 정의한다. 예를 들어 `SecurityFinding` 스키마는 공통 `Finding`에 공격자가 제어하는 값, 민감한 동작, 영향 세 필드를 더한다. [제출 도구 스키마](resources/pi/extension/tools/terminal.ts#L12)

## 테스트 전용 타입

| 타입 | 종류 | 의미와 사용처 | 정의 |
| --- | --- | --- | --- |
| `Value` | struct | 캐시 저장소 테스트에서 JSON 쓰기·읽기 동작을 검증하는 값. | [cache/store.rs](src/cache/store.rs#L272) |
| `Repo` | struct | 커밋 하나가 만든 패치를 확인하기 위한 임시 Git 저장소. | [extract/commit_diff.rs](src/extract/commit_diff.rs#L44) |
| `Repo` | struct | 파일 추가·삭제·이름 변경 등에서 변경 파일 목록을 확인하기 위한 임시 Git 저장소. | [extract/commit_files.rs](src/extract/commit_files.rs#L315) |
| `Repo` | struct | 두 점 범위에 포함된 커밋과 그 순서를 확인하기 위한 임시 Git 저장소. | [extract/commit_list.rs](src/extract/commit_list.rs#L63) |
| `Repo` | struct | 커밋 해시와 메시지를 읽는 동작을 검증하기 위한 임시 Git 저장소. | [extract/commit_message.rs](src/extract/commit_message.rs#L58) |
| `Repo` | struct | 특정 리비전의 텍스트·바이너리 파일과 줄 범위 읽기를 검증하기 위한 임시 Git 저장소. | [extract/file_content.rs](src/extract/file_content.rs#L149) |
| `Repo` | struct | 로컬 커밋 이력을 만들어 리뷰 대상과 원격 커밋 목록 검증을 시험하는 임시 저장소. | [review/mod.rs](src/review/mod.rs#L265) |
| `TestStage` | struct | 고정된 커밋과 품질 보고서 타입으로 `ReviewStage`를 구현해 단계 실행기와 결과 캐시를 시험한다. | [stage/runner.rs](src/stage/runner.rs#L361) |
| `Reply` | struct | 명령 단위 테스트에서 가짜 `gh`가 돌려줄 stdout 바이트와 종료 코드. | [github/commands/tests.rs](src/github/commands/tests.rs#L22) |
| `FakeGh` | struct | 미리 정한 응답을 순서대로 내보내는 임시 `gh` 실행 파일과 이를 호출하는 테스트 클라이언트를 관리한다. | [github/commands/tests.rs](src/github/commands/tests.rs#L54) |
| `CommitFiles` | struct | 중첩된 `files` 배열을 페이지 순서대로 합치는지 검사하기 위한 응답 형식. | [github/commands/tests/api.rs](src/github/commands/tests/api.rs#L132) |
| `Reply` | struct | GitHub 리뷰·게시 시나리오에서 HTTP 상태, 본문, 헤더와 응답 지연 등을 지정하는 가짜 응답. | [github/tests.rs](src/github/tests.rs#L18) |
| `Server` | struct | 정해 둔 응답을 반환하고 호출을 기록하는 가짜 `gh` 프로세스를 구성한다. | [github/tests/fake_gh.rs](src/github/tests/fake_gh.rs#L10) |
| `Reply` | struct | GitLab 테스트에서 `glab`가 반환할 HTTP 응답과 지연·연결 중단 조건을 지정한다. | [gitlab/test_support.rs](src/gitlab/test_support.rs#L11) |
| `Server` | struct | GitLab 명령·리뷰·게시 테스트가 공유하는 가짜 `glab` 실행 환경. 요청과 미리 지정한 응답을 대조할 수 있다. | [gitlab/test_support.rs](src/gitlab/test_support.rs#L45) |
| `Posted` | struct | GitLab POST 테스트에서 성공 응답에 숫자 ID를 요구한다. 응답을 해석할 수 없어도 게시됐을 수 있는 경우를 재현한다. | [gitlab/commands/tests/api.rs](src/gitlab/commands/tests/api.rs#L379) |
| `OutputExt` | trait | `peer init` 통합 테스트에서 프로세스 종료 코드가 0인지 확인하고 실패하면 stderr를 보여 주는 확장 trait. | [tests/init.rs](tests/init.rs#L139) |
| `Record` | type | Pi 런타임 통합 테스트에서 이벤트 등 필드가 달라지는 JavaScript 객체를 읽는 문자열 키 사전 타입. | [tests/runtime.test.ts](resources/pi/tests/runtime.test.ts#L18) |
