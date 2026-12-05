# peer의 실행 시퀀스

`peer review main..HEAD | peer render`는 두 CLI 프로세스를 연결한다. 왼쪽 프로세스가 리뷰를 실행해 JSON을 쓰고, 오른쪽 프로세스가 그 JSON을 읽어 출력한다. 저장한 JSON을 다시 렌더링하거나 GitHub·GitLab에 게시할 때도 입력 형식은 같다. 각 메시지가 주고받는 타입은 [구조체 UML](uml.md)에서 확인할 수 있다.

| 따라갈 경로 | 다이어그램 |
| --- | --- |
| 리뷰 시작과 입력 수집 | [리뷰 명령](#리뷰-명령) · [원격 입력](#원격-입력) |
| 모델 실행과 결과 수집 | [리뷰 파이프라인](#리뷰-파이프라인) · [단계 결과 캐시](#단계-결과-캐시) · [Pi 세션](#pi-세션) · [도구 호출과 종료](#도구-호출과-종료) |
| 출력과 게시 | [렌더링](#렌더링) · [GitHub 게시](#github-게시) · [GitLab 게시](#gitlab-게시) |
| 저장소 관리 | [초기화와 캐시 정리](#초기화와-캐시-정리) |

## 리뷰 명령

로컬 리뷰는 사용자가 지정한 리비전이나 범위를 해석한다. 원격 리뷰는 호스팅 서비스에서 커밋 목록과 토론을 읽은 뒤, 실제로 검토할 Git 객체를 로컬 저장소에서 찾는다.

```mermaid
sequenceDiagram
    actor U as 사용자
    participant C as peer CLI
    participant I as 설정과 입력 로더
    participant T as review 대상 해석기
    participant P as 리뷰 파이프라인
    participant R as render 모듈
    U->>C: peer review
    opt --github 또는 --gitlab
        C->>C: 해당 CLI의 --version 확인
    end
    C->>I: discover(cwd)로 설정과 프로젝트 루트 찾기
    alt 로컬 리뷰
        C->>I: ReviewContext::load(제목, 본문 파일, 댓글 파일)
    else GitHub PR 또는 GitLab MR
        C->>I: 저장소 선택 후 review_input 호출
        I-->>C: 커밋 목록과 문맥, GitLab이면 MR 출처도 반환
    end
    C->>C: 모델과 공급자 옵션 적용
    C->>T: 입력에 맞게 대상 해석
    C->>T: validate_target으로 커밋 수와 병합 커밋 검사
    C->>P: run_pipeline(대상, 문맥, 설정, 캐시, PiRuntime)
    P-->>C: PipelineReviewResult
    C->>R: render_pipeline_json(결과, 출처)
    R-->>C: 리뷰 JSON
    C-->>U: stdout에 JSON 출력 후 종료 코드 반환
```

모든 단계가 완료되면 지적 사항이 있어도 종료 코드는 0이다. 단계가 막히거나 소진되거나 실행 오류가 기록되면 부분 결과 JSON을 출력한 뒤 1로 종료한다. 대상 해석이나 리뷰 입력 수집 자체가 실패하면 오류를 stderr에 쓰고 종료한다. [CLI](src/main.rs) · [대상 해석과 검증](src/review/mod.rs) · [성공 판정](src/review/pipeline.rs)

## 원격 입력

PR이나 MR의 토론을 읽는 동안 브랜치가 갱신될 수 있다. 두 경로 모두 처음 읽은 정보와 마지막 조회 결과를 대조한 다음 리뷰 문맥을 반환한다.

```mermaid
sequenceDiagram
    participant C as peer CLI
    participant H as github::review_input
    participant GH as GitHub via gh
    participant L as gitlab::review_input
    participant GL as GitLab via glab
    alt GitHub PR
        C->>H: 저장소와 PR 번호
        H->>GH: PR 조회
        H->>GH: 대화 댓글, 리뷰, 리뷰 댓글 순서로 조회
        H->>GH: PR 커밋 목록 조회
        H->>H: 개수, 마지막 SHA, 중복 검증
        loop PR 커밋마다
            H->>GH: 대상 저장소 및 접근 가능한 포크의 커밋 댓글 조회
            opt 패치 좌표가 있는 댓글
                H->>GH: 커밋 변경 파일을 읽어 좌표 해석
            end
        end
        H->>GH: PR 재조회
        H->>H: base와 head SHA, head 저장소, 커밋 수 대조
        H-->>C: GitHubReviewInput
    else GitLab MR
        C->>L: 프로젝트와 MR 번호
        L->>GL: MR 정보와 커밋 목록 순서로 조회
        L->>L: MR 출처, 커밋 중복과 head 포함 여부 검증
        L->>GL: MR 토론 조회
        loop MR 커밋마다
            L->>GL: 대상 프로젝트 및 접근 가능한 포크의 커밋 토론 조회
        end
        L->>GL: MR 재조회
        L->>L: 출처와 양쪽 브랜치 이름 대조
        L-->>C: GitLabReviewInput과 그 안의 source
    end
```

여러 커밋을 검토할 때 GitHub 경로는 첫 PR 커밋의 부모를 누적 diff의 시작점으로 쓴다. GitLab 경로는 MR의 base와 head 사이에 있는 로컬 커밋 집합을 API 목록과 대조하고, 로컬 Git 이력에서 검토 순서를 얻는다. [GitHub 입력](src/github/review.rs) · [GitLab 입력](src/gitlab/review.rs) · [로컬 대상 해석](src/review/mod.rs)

## 리뷰 파이프라인

앞의 두 단계는 전체 변경에 대한 보고서를 다음 단계에 넘긴다. 커밋별 검토는 모든 커밋의 품질 검토가 끝난 뒤 첫 커밋의 보안 검토를 시작한다.

```mermaid
sequenceDiagram
    participant C as peer CLI
    participant P as run_pipeline
    participant I as ReviewInput
    participant E as Extractor
    participant S as stage::run
    C->>P: 검증한 대상과 문맥
    P->>I: collect(target, context, extractor)
    loop 검토 순서대로 각 커밋
        I->>E: commit_message → commit_files → commit_diff
    end
    alt 범위 대상
        I->>E: range_diff(base, head)
    else 단일 커밋
        I->>I: 해당 커밋의 파일과 diff 재사용
    end
    I-->>P: 커밋별 입력과 누적 diff
    P->>S: review_context 실행
    break 완료 보고서가 없음
        P-->>C: 단계 상태 또는 실행 오류를 담은 부분 결과
    end
    P->>S: knowledge 실행에 문맥 보고서 전달
    break 완료 보고서가 없음
        P-->>C: 단계 상태 또는 실행 오류를 담은 부분 결과
    end
    loop 모든 커밋
        P->>S: quality 실행에 커밋, head, 앞선 두 보고서 전달
        S-->>P: 단계 결과 또는 실행 오류
    end
    loop 모든 커밋
        P->>S: security 실행에 커밋, head, 앞선 두 보고서 전달
        S-->>P: 단계 결과 또는 실행 오류
    end
    P-->>C: 전체 단계 결과와 실행 오류 목록
```

커밋별 단계가 실패해도 다음 커밋 검토는 계속한다. 추가 질문과 반복 한도 소진은 단계 결과에 들어가고, 실행 오류는 별도 목록에 기록된다. [입력 수집](src/review/input.rs) · [단계 순서와 중단 조건](src/review/pipeline.rs)

## 단계 결과 캐시

`--no-resume`은 Pi 세션을 새로 시작하는 옵션이다. 이 옵션을 사용해도 완료 보고서 캐시는 먼저 조회한다.

```mermaid
sequenceDiagram
    participant P as run_pipeline
    participant S as stage::run
    participant D as 단계 구현체
    participant C as CacheStore
    participant R as PiRuntime
    P->>S: 단계와 실행 설정 전달
    S->>D: request()로 프롬프트와 읽기 도구 구성
    S->>C: 단계·대상·예상 커밋·요청으로 만든 키 조회
    opt 완료 보고서를 읽음
        S->>D: validate_report(캐시 보고서)
    end
    alt 유효한 완료 보고서가 있음
        S-->>P: 기존 보고서, 반복 횟수, 모델별 사용량
    else 재사용할 보고서가 없음
        S->>R: 세션 키와 실행 설정으로 run 호출
        alt 완료 보고서 수신 및 검증 성공
            S->>D: validate_report(새 보고서)
            S->>C: 보고서, 반복 횟수, 사용량 저장 시도
            S-->>P: Completed
        else 유효한 추가 질문
            S-->>P: Blocked
        else 턴 한도 소진
            S-->>P: Exhausted
        else Pi 실행 또는 출력 검증 실패
            S-->>P: StageRunError
        end
    end
```

완료 보고서를 읽거나 검증할 수 없으면 새로 실행한다. 새 보고서의 캐시 기록이 실패해도 검증을 마친 결과는 호출자에게 반환한다. [단계 실행기](src/stage/runner.rs) · [단계 계약](src/stage/contract.rs)

## Pi 세션

`PiRuntime`은 첫 캐시 미스에서 Pi를 시작한다. 같은 Pi 프로세스를 사용하는 중에도 단계별 입력에 따라 다른 세션을 선택할 수 있다.

```mermaid
sequenceDiagram
    participant S as stage::run
    participant R as PiRuntime
    participant P as PiRunner
    participant C as CacheStore
    participant A as Pi 프로세스와 확장
    S->>R: run(PiRunRequest)
    opt 사용 가능한 러너가 없음
        R->>R: Pi 버전 확인, 확장 파일과 세션 디렉터리 준비
        R->>R: Unix 소켓 ToolServer 시작
        R->>A: Pi 프로세스 시작
        R->>P: 프로세스와 ToolServer로 러너 생성
    end
    R->>P: run(request)
    opt 세션 재개 허용
        P->>C: 세션 키로 SessionRecord 조회
    end
    alt 재개 가능한 기록이 있음
        P->>A: switch_session, 이어서 get_state
        P->>P: 세션 ID와 경로 대조
    else 새 세션
        P->>A: new_session, 이어서 get_state
    end
    P->>C: Running 상태 기록
    P->>A: /peer-configure-v1
    A-->>P: 설정 digest가 일치하는 peer.configured 알림
    P->>A: set_model
    alt 기존 세션 재개
        P->>A: /peer-continue-v1
    else 새 세션 시작
        P->>A: 단계 프롬프트
    end
    Note over P,A: 도구 호출 및 종료 이벤트 처리
    P->>C: 완료 또는 실패 상태 기록 시도
    P-->>R: PiRunResult 또는 PiRunFailure
    R-->>S: 실행 결과 전달
```

재개할 수 있는 상태는 `Running`, `Exhausted`, `FailedTransient`다. RPC 연결이 실패하면 런타임이 러너를 폐기하고 다음 실행에서 새로 시작한다. [런타임](src/pi/runtime.rs) · [세션 선택과 상태 전이](src/pi/runner.rs) · [확장 명령 처리](resources/pi/extension/index.ts)

## 도구 호출과 종료

Rust 러너는 Pi 프로세스와 표준 입출력 RPC로 통신한다. 모델이 파일이나 diff를 요청할 때는 Pi의 TypeScript 확장이 별도의 Unix 소켓으로 Rust 도구 서버를 호출한다.

```mermaid
sequenceDiagram
    participant R as PiRunner
    participant P as Pi와 모델
    participant X as peer 확장
    participant T as ToolServer
    participant E as Extractor와 Git
    loop 결과가 제출되거나 턴 한도에 도달할 때까지
        opt 모델이 활성 읽기 도구를 호출
            P->>X: get_file_content 등
            X->>T: 소켓으로 요청 ID, 도구 이름, 인자 전송
            T->>E: 인자를 해석하고 해당 Git 조회 실행
            E-->>T: 조회 결과 또는 오류
            T-->>X: 같은 ID의 ToolResponse
            X-->>P: 도구 결과 전달
        end
        opt 모델이 결과를 제출
            P->>X: submit_* 또는 request_clarification
            X-->>P: peer.outcome이 담긴 도구 결과
            P-->>R: tool_execution_end
            R->>P: 첫 outcome을 보관하고 abort 요청
        end
        P-->>R: turn_end에서 턴 수 집계
        opt agent_settled 수신
            alt 보관한 outcome이 있음
                R->>R: 제출 결과로 루프 종료
            else 턴 한도 도달
                R->>R: Exhausted로 루프 종료
            else 계속 실행 가능
                R->>P: /peer-continue-v1
            end
        end
    end
    R->>P: get_entries로 모델별 사용량 집계
```

마지막 허용 턴에는 확장이 결과 제출과 추가 질문 도구만 활성화한다. 최대 턴 수가 1이면 처음부터 이 도구들만 사용할 수 있다. [러너 이벤트 처리](src/pi/runner.rs) · [도구 활성화](resources/pi/extension/index.ts) · [소켓 클라이언트](resources/pi/extension/tool-client.ts) · [Rust 도구 서버](src/pi/tool_server.rs)

## 렌더링

`peer render --format github`는 링크가 포함된 텍스트를 출력한다. `peer render --github 123`은 같은 리뷰 문서를 PR에 게시하고 게시 결과를 출력한다. GitLab에서도 형식 선택과 게시 대상 선택은 같은 방식으로 동작한다.

```mermaid
sequenceDiagram
    actor U as 사용자 또는 파이프
    participant C as peer render
    participant F as 설정과 RenderOptions
    participant D as RenderDocument
    participant R as 형식별 렌더러
    participant H as GitHub 또는 GitLab 게시 모듈
    U->>C: 출력 형식, 저장소 또는 게시 대상 지정
    opt 게시 대상 지정
        C->>C: gh 또는 glab 설치 확인
    end
    opt 호스팅 형식이고 --repo 생략
        C->>F: 프로젝트 설정에서 해당 서비스의 repo 조회
    end
    C->>F: from_cli(format, repo)
    C->>C: 게시 대상과 출력 형식 조합 검사
    C->>U: stdin 읽기
    U-->>C: 리뷰 JSON
    C->>D: 역직렬화
    alt 게시 대상 지정
        C->>H: publish(클라이언트, 저장소, PR 또는 MR 번호, 문서)
        H-->>C: PublishReport 또는 오류
    else 텍스트 출력
        C->>R: render(문서, options)
        R-->>C: 터미널, Markdown, GitHub 또는 GitLab 텍스트
    end
    C-->>U: 성공 시 stdout, 오류 시 stderr와 종료 코드 1
```

[CLI 분기](src/main.rs) · [렌더링 옵션과 문서 형식](src/render/mod.rs)

## GitHub 게시

GitHub는 현재 PR head를 가리키고 변경 파일에서 위치를 찾을 수 있는 항목을 인라인으로 게시한다. 여러 항목이 있을 때는 모두 원래 위치로 먼저 시도하고, 남은 줄 댓글을 파일 단위로 다시 시도한 뒤 PR 대화로 넘어간다.

```mermaid
sequenceDiagram
    participant C as peer render
    participant P as github::publish
    participant F as PreparedReview
    participant G as GitHub via gh
    C->>P: PR 번호와 RenderDocument
    P->>G: PR과 커밋 목록 조회
    P->>G: 기존 PR 대화와 리뷰 댓글 조회
    P->>F: 피드백 본문과 지문 생성
    P->>P: 기존 지문과 이번 입력의 중복 제외
    opt 남은 피드백에 파일 위치가 있음
        P->>G: PR 변경 파일 조회
        opt 파일 조회 성공
            P->>G: PR 재조회
            break base 또는 head가 바뀜
                P-->>C: PullRequestChanged
            end
        end
    end
    loop 첫 번째는 원래 위치, 두 번째는 남은 줄 댓글의 파일 위치
        loop 이번 시도에서 유효한 head 좌표가 있는 항목
            P->>G: create_review_comment
            G-->>P: 게시 URL 또는 오류
        end
        opt 게시 여부가 불확실한 응답이 있음
            P->>G: 리뷰 댓글을 다시 읽어 지문 대조
            P->>P: 확인된 항목을 기록하고 나머지는 다음 대상으로
        end
    end
    loop 남은 항목별 대화 댓글, 마지막에 새 요약
        P->>G: create_conversation_comment
        opt 게시 여부가 불확실
            P->>G: 기존 대화와 리뷰 댓글에서 지문 재확인
            break 게시를 확인할 수 없음
                P-->>C: 게시 오류
            end
        end
    end
    P-->>C: PublishReport
```

변경 파일 조회에 실패하면 위치가 필요한 항목도 대화 댓글로 보낸다. 게시 여부를 확인하는 지문은 댓글 본문의 HTML 주석에 들어간다. [게시와 재확인](src/github/publish.rs) · [댓글 위치](src/github/position.rs) · [지문과 본문](src/feedback.rs)

## GitLab 게시

GitLab은 피드백별로 게시 후보를 순서대로 시도한다. 커밋과 위치를 식별할 수 있으면 줄 또는 파일 위치의 MR 토론을 먼저 사용하고, 가능한 후보에 따라 커밋 토론과 일반 MR 토론으로 넘어간다.

```mermaid
sequenceDiagram
    participant C as peer render
    participant P as gitlab::publish
    participant F as PreparedReview
    participant G as GitLab via glab
    C->>P: MR 번호와 RenderDocument
    P->>F: for_gitlab로 항목과 요약 준비
    break 항목과 요약이 모두 없음
        P-->>C: 빈 PublishReport
    end
    P->>G: MR 조회 및 출처 대조, 이어서 커밋 목록 조회
    P->>P: 리뷰가 참조한 커밋 검증
    P->>G: 기존 MR 피드백 조회
    opt MR에서 중복을 제외한 피드백 항목이 있음
        P->>G: MR의 각 커밋에서 기존 피드백 조회
        P->>G: 위치 계산에 필요한 커밋 diff 조회
    end
    P->>P: 중복을 제외하고 항목별 게시 후보 구성
    opt 게시할 항목이나 요약이 있음
        P->>G: assert_current로 MR 재확인
        loop 새 피드백 항목마다
            loop 성공하거나 후보가 소진될 때까지
                P->>G: assert_current로 쓰기 직전 MR 재확인
                P->>G: 줄 MR 토론 → 파일 MR 토론 → 커밋 토론 → 일반 MR 토론 중 현재 후보
                alt 성공하고 노트 ID를 받음
                    P->>P: URL 기록 후 다음 항목으로
                else 노트 ID가 없거나 게시 여부가 불확실
                    P->>G: 같은 게시 대상에서 지문 확인
                    P->>P: 확인되면 URL 기록, 미확인이면 오류 종료
                else 해당 위치 또는 커밋을 사용할 수 없는 오류
                    P->>P: 다음 후보 시도
                else 기타 오류
                    P-->>C: 지금까지의 PublishReport를 담은 PublishError
                end
            end
        end
        opt 새 요약이 있음
            P->>G: MR 재확인 후 create_note
            opt 게시 여부가 불확실
                P->>G: MR에서 요약 지문 확인
            end
        end
    end
    P-->>C: PublishReport
```

`assert_current`는 MR 출처와 소스·대상 브랜치 이름을 비교한다. 게시 중 MR이 바뀌거나 쓰기 결과를 확인할 수 없으면 중단하고, 그때까지 기록한 게시 결과를 오류에 담는다. [게시 순서와 복구](src/gitlab/publish.rs) · [토론 및 노트 요청](src/gitlab/commands/discussions.rs) · [좌표 계산](src/gitlab/position.rs)

## 초기화와 캐시 정리

`init`은 현재 Git 저장소 루트에 설정을 만든다. `prune`은 현재 위치에서 상위 디렉터리를 따라 프로젝트 루트를 찾은 뒤 그 프로젝트의 캐시를 정리한다.

```mermaid
sequenceDiagram
    actor U as 사용자
    participant C as peer CLI
    participant I as init::handler
    participant S as CacheStore
    participant F as 로컬 파일시스템
    alt peer init
        U->>C: init 및 설정 옵션
        opt --github 또는 --gitlab 명시
            C->>C: gh 또는 glab의 --version 확인
        end
        C->>I: 초기화 인자 전달
        I->>I: git --version 실행
        I->>F: 현재 디렉터리의 .git 확인
        I->>I: 템플릿에 공급자, 모델, 저장소 옵션 반영
        I->>F: .peer 디렉터리 생성
        break 이미 존재함
            I-->>C: 초기화 오류
        end
        I->>F: config.toml, 이어서 .gitignore 쓰기
        I-->>C: 프로젝트 경로
        C-->>U: 초기화 경로 출력
    else peer prune
        U->>C: prune 또는 prune --all
        C->>F: discover_peer_root로 .peer/config.toml 위치 탐색
        C->>S: prune(all)
        S->>F: .peer/cache 바로 아래 항목 열거
        alt --all
            S->>F: 모든 캐시 항목 삭제
        else 기본 동작
            S->>F: 현재 major.minor보다 오래된 버전 디렉터리 삭제
        end
        S-->>C: 삭제한 최상위 항목 수, 캐시가 없으면 0
        C-->>U: 정리 결과 출력
    end
```

[초기화](src/init/mod.rs) · [프로젝트 탐색](src/config.rs) · [캐시 정리](src/cache/store.rs) · [캐시 버전](src/cache/key.rs)
