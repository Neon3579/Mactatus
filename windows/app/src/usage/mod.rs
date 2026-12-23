//! AI 사용량 조회. 서비스마다 작업 스레드에서 파일을 읽고 요청·명령을 실행하며, 응답 해석은 core가 한다.
//! 결과는 넘겨받은 함수로 돌려보낸다(앱은 UI 스레드로 보내 `UsageStore::finish`에 넣는다).

mod antigravity;
mod claude;
mod codex;
mod gemini;

use std::panic::AssertUnwindSafe;
use std::sync::{Arc, Mutex, PoisonError};

use mactatus_core::msg;
use mactatus_core::usage::{ProviderId, UsageIssue, UsageResult};

/// 서비스별 조회기. 조회 사이에 기억할 것(claude 실행 시각, Gemini CLI 지원 종료 등)을 들고 있다.
pub struct Fetchers {
    claude: Arc<Mutex<claude::Claude>>,
    codex: Arc<Mutex<()>>,
    gemini: Arc<Mutex<gemini::Gemini>>,
}

impl Fetchers {
    pub fn new() -> Fetchers {
        Fetchers {
            claude: Arc::new(Mutex::new(claude::Claude::new())),
            codex: Arc::new(Mutex::new(())),
            gemini: Arc::new(Mutex::new(gemini::Gemini::default())),
        }
    }

    /// 한 서비스를 새 스레드에서 조회한다. `allow_cli`는 Claude 토큰이 만료됐을 때 `claude -p /usage`를 실행해도 되는지.
    pub fn start(&self, id: ProviderId, allow_cli: bool, deliver: impl FnOnce(ProviderId, UsageResult) + Send + 'static) {
        let claude = Arc::clone(&self.claude);
        let codex = Arc::clone(&self.codex);
        let gemini = Arc::clone(&self.gemini);
        let deliver = Arc::new(Mutex::new(Some(deliver)));
        let send = {
            let deliver = Arc::clone(&deliver);
            move |result: UsageResult| {
                if let Some(deliver) = deliver.lock().unwrap_or_else(PoisonError::into_inner).take() {
                    deliver(id, result);
                }
            }
        };
        let spawned = std::thread::Builder::new().name(format!("mactatus-{}", id.key())).spawn({
            let send = send.clone();
            move || {
                let fetched = std::panic::catch_unwind(AssertUnwindSafe(|| match id {
                    ProviderId::Claude => claude.lock().unwrap_or_else(PoisonError::into_inner).fetch(allow_cli),
                    ProviderId::Codex => {
                        let _gate = codex.lock().unwrap_or_else(PoisonError::into_inner);
                        codex::fetch()
                    }
                    ProviderId::Gemini => gemini.lock().unwrap_or_else(PoisonError::into_inner).fetch(),
                }));
                // 예상하지 못한 오류: 화면에는 자세한 내용을 넣지 않는다(경로 등이 들어 있을 수 있어서)
                send(fetched.unwrap_or_else(|_| Err(UsageIssue::failed(msg!("조회 중 오류가 났어요.")))));
            }
        });
        if spawned.is_err() {
            send(Err(UsageIssue::failed(msg!("조회 중 오류가 났어요."))));
        }
    }
}

fn now() -> i64 {
    mactatus_core::time::now_ms()
}
