//! 외부 명령(claude, codex, gemini)을 창 없이 실행한다.
//! - 자식은 멈춘 채로 만들어 작업 개체(Job)에 넣은 뒤 깨운다. 시간이 지나면 작업 개체째 끝내 손자 프로세스까지 정리한다.
//! - 표준 입력·오류는 NUL, 표준 출력만 파이프로 받는다(codex app-server는 입력도 파이프).
//! - 물려줄 핸들은 그 세 개만(PROC_THREAD_ATTRIBUTE_HANDLE_LIST). 다른 스레드가 동시에 띄우는 프로세스와 섞이지 않는다.
//! - .cmd·.bat(npm으로 깐 명령)은 cmd.exe로 실행하고, 인자는 core::command가 허락한 것만 넘긴다.

use std::fs::File;
use std::io::{Read, Write};
use std::os::windows::io::{FromRawHandle, IntoRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, PoisonError};
use std::time::{Duration, Instant};

use mactatus_core::command;
use windows::Win32::Foundation::{HANDLE, HANDLE_FLAG_INHERIT, HANDLE_FLAGS, SetHandleInformation, TRUE, WAIT_OBJECT_0};
use windows::Win32::Security::SECURITY_ATTRIBUTES;
use windows::Win32::Storage::FileSystem::{CreateFileW, FILE_ATTRIBUTE_NORMAL, FILE_GENERIC_READ, FILE_GENERIC_WRITE, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING};
use windows::Win32::System::JobObjects::{AssignProcessToJobObject, CreateJobObjectW, TerminateJobObject};
use windows::Win32::System::Pipes::CreatePipe;
use windows::Win32::System::Registry::{HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE};
use windows::Win32::System::Threading::{
    CREATE_NO_WINDOW, CREATE_SUSPENDED, CREATE_UNICODE_ENVIRONMENT, CreateProcessW, DeleteProcThreadAttributeList, EXTENDED_STARTUPINFO_PRESENT,
    GetExitCodeProcess, InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, PROC_THREAD_ATTRIBUTE_HANDLE_LIST, PROCESS_INFORMATION,
    ResumeThread, STARTF_USESTDHANDLES, STARTUPINFOEXW, TerminateProcess, UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR, w};

use crate::win::{own, raw, wide};

/// 표준 출력은 이만큼까지만 모은다.
const MAX_OUTPUT: usize = 16 << 20;

/// 실행 결과. 끝나지 않았거나 시간이 지나 끝냈으면 `exit_code`가 `None`.
pub struct Output {
    pub exit_code: Option<u32>,
    pub stdout: Vec<u8>,
    pub timed_out: bool,
}

/// PATH(이 프로세스 + 사용자·시스템 설정의 최신 값)와 추가 폴더에서 명령을 찾는다.
/// 로그인한 뒤 설치한 명령도 찾도록 레지스트리에 저장된 PATH도 본다.
pub fn find(name: &str, extra: &[PathBuf]) -> Option<PathBuf> {
    let values = [
        std::env::var_os("PATH").map(|value| value.to_string_lossy().into_owned()),
        crate::win::registry_string(HKEY_CURRENT_USER, "Environment", "Path"),
        crate::win::registry_string(HKEY_LOCAL_MACHINE, r"SYSTEM\CurrentControlSet\Control\Session Manager\Environment", "Path"),
    ];
    let directories = command::search_directories(&values, extra);
    let pathext = std::env::var("PATHEXT").ok();
    let extensions = command::executable_extensions(pathext.as_deref());
    command::find_executable(name, &directories, &extensions)
}

/// 표준 출력만 모으고, 시간이 지나면 손자 프로세스까지 끝낸다.
pub fn run(executable: &Path, arguments: &[&str], timeout: Duration, directory: Option<&Path>) -> Output {
    let failed = || Output { exit_code: None, stdout: Vec::new(), timed_out: false };
    let Some(mut child) = Child::spawn(executable, arguments, directory, false) else { return failed() };
    let Some(mut stdout) = child.stdout.take() else { return failed() };
    let collected = Arc::new(Mutex::new(Vec::new()));
    let sink = Arc::clone(&collected);
    let (done, finished) = mpsc::channel::<()>();
    let reader = std::thread::Builder::new().name("mactatus-stdout".into()).spawn(move || {
        let mut chunk = vec![0u8; 16 * 1024];
        // 프로세스가 끝나 파이프가 닫히면 0 또는 오류로 끝난다
        while let Ok(count @ 1..) = stdout.read(&mut chunk) {
            let mut buffer = sink.lock().unwrap_or_else(PoisonError::into_inner);
            if buffer.len() + count <= MAX_OUTPUT {
                buffer.extend_from_slice(&chunk[..count]);
            }
        }
        let _ = done.send(());
    });
    if reader.is_err() {
        child.kill();
        return failed();
    }

    let exited = child.wait(timeout);
    if !exited {
        child.kill();
    }
    // 손자 프로세스가 출력 파이프를 붙잡고 있으면 끝까지 기다리지 않는다
    let _ = finished.recv_timeout(if exited { Duration::from_secs(5) } else { Duration::from_secs(2) });
    let stdout = std::mem::take(&mut *collected.lock().unwrap_or_else(PoisonError::into_inner));
    Output { exit_code: if exited { child.exit_code() } else { None }, stdout, timed_out: !exited }
}

/// 줄 단위로 주고받는 자식 프로세스(codex app-server). 놓으면 손자 프로세스까지 끝낸다.
pub struct Session {
    child: Child,
    lines: mpsc::Receiver<String>,
}

impl Session {
    pub fn start(executable: &Path, arguments: &[&str]) -> Option<Session> {
        let mut child = Child::spawn(executable, arguments, None, true)?;
        let mut stdout = child.stdout.take()?;
        let (sender, lines) = mpsc::channel();
        let reader = std::thread::Builder::new().name("mactatus-session".into()).spawn(move || {
            let mut pending: Vec<u8> = Vec::new();
            let mut chunk = vec![0u8; 16 * 1024];
            while let Ok(count @ 1..) = stdout.read(&mut chunk) {
                pending.extend_from_slice(&chunk[..count]);
                while let Some(end) = pending.iter().position(|byte| *byte == b'\n') {
                    let line: Vec<u8> = pending.drain(..=end).collect();
                    let text = String::from_utf8_lossy(&line).trim_end_matches(['\r', '\n']).to_owned();
                    if sender.send(text).is_err() {
                        return;
                    }
                }
                if pending.len() > MAX_OUTPUT {
                    pending.clear();
                }
            }
        });
        if reader.is_err() {
            child.kill();
            return None;
        }
        Some(Session { child, lines })
    }

    /// 한 줄 보낸다(BOM 없이). 상대가 이미 끝났으면 `false`.
    pub fn send(&mut self, line: &str) -> bool {
        let Some(stdin) = self.child.stdin.as_mut() else { return false };
        stdin.write_all(format!("{line}\n").as_bytes()).and_then(|()| stdin.flush()).is_ok()
    }

    /// 다음 줄. 시간이 지나거나 상대가 끝나면 `None`.
    pub fn next_line(&self, deadline: Instant) -> Option<String> {
        let remaining = deadline.checked_duration_since(Instant::now())?;
        self.lines.recv_timeout(remaining).ok()
    }
}

impl Drop for Session {
    fn drop(&mut self) {
        self.child.kill();
    }
}

struct Child {
    process: OwnedHandle,
    job: Option<OwnedHandle>,
    stdin: Option<File>,
    stdout: Option<File>,
}

impl Child {
    /// 자식 프로세스를 띄운다. `piped_input`이면 표준 입력도 파이프로 준다.
    fn spawn(executable: &Path, arguments: &[&str], directory: Option<&Path>, piped_input: bool) -> Option<Child> {
        let executable_text = executable.to_string_lossy();
        let (application, line) = if command::is_batch_file(&executable_text) {
            let shell = std::env::var_os("ComSpec")
                .filter(|value| !value.is_empty())
                .map(PathBuf::from)
                .unwrap_or_else(|| crate::win::system_directory().join("cmd.exe"));
            let rest = command::batch_arguments(&executable_text, arguments)?;
            let line = format!("\"{}\" {rest}", shell.display());
            (shell, line)
        } else {
            (executable.to_owned(), command::command_line(&executable_text, arguments)?)
        };

        let inherit = SECURITY_ATTRIBUTES {
            nLength: size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: std::ptr::null_mut(),
            bInheritHandle: TRUE,
        };
        let null_device = |access: u32| -> Option<OwnedHandle> {
            let handle = unsafe {
                CreateFileW(w!("NUL"), access, FILE_SHARE_READ | FILE_SHARE_WRITE, Some(&inherit), OPEN_EXISTING, FILE_ATTRIBUTE_NORMAL, HANDLE::default())
            };
            own(handle.ok()?)
        };
        // (읽는 쪽, 쓰는 쪽). 둘 다 물려줄 수 있게 만들고, 부모가 쓰는 쪽은 아래에서 물려주지 않게 바꾼다
        let pipe = || -> Option<(OwnedHandle, OwnedHandle)> {
            let (mut read, mut write) = (HANDLE::default(), HANDLE::default());
            unsafe { CreatePipe(&mut read, &mut write, Some(&inherit), 0) }.ok()?;
            Some((own(read)?, own(write)?))
        };
        let keep_private = |handle: &OwnedHandle| unsafe { SetHandleInformation(raw(handle), HANDLE_FLAG_INHERIT.0, HANDLE_FLAGS(0)) }.is_ok();

        let (child_stdin, parent_stdin) = if piped_input {
            let (read, write) = pipe()?;
            (read, Some(write))
        } else {
            (null_device(FILE_GENERIC_READ.0)?, None)
        };
        let (parent_stdout, child_stdout) = pipe()?;
        let child_stderr = null_device(FILE_GENERIC_WRITE.0)?;
        if !keep_private(&parent_stdout) || parent_stdin.as_ref().is_some_and(|handle| !keep_private(handle)) {
            return None;
        }

        let handles = [raw(&child_stdin), raw(&child_stdout), raw(&child_stderr)];
        let attributes = AttributeList::with_handles(&handles)?;
        let mut startup = STARTUPINFOEXW::default();
        startup.StartupInfo.cb = size_of::<STARTUPINFOEXW>() as u32;
        startup.StartupInfo.dwFlags = STARTF_USESTDHANDLES;
        startup.StartupInfo.hStdInput = handles[0];
        startup.StartupInfo.hStdOutput = handles[1];
        startup.StartupInfo.hStdError = handles[2];
        startup.lpAttributeList = attributes.list;

        let application = wide(&application);
        let mut line = wide(&line);
        let directory = directory.map(wide);
        let mut information = PROCESS_INFORMATION::default();
        let created = unsafe {
            CreateProcessW(
                PCWSTR(application.as_ptr()),
                PWSTR(line.as_mut_ptr()),
                None,
                None,
                TRUE,
                CREATE_SUSPENDED | CREATE_NO_WINDOW | CREATE_UNICODE_ENVIRONMENT | EXTENDED_STARTUPINFO_PRESENT,
                None,
                directory.as_ref().map_or(PCWSTR::null(), |folder| PCWSTR(folder.as_ptr())),
                &startup.StartupInfo,
                &mut information,
            )
        };
        drop(attributes);
        if created.is_err() {
            return None;
        }
        let process = own(information.hProcess)?;
        let thread = own(information.hThread)?;
        let job = unsafe { CreateJobObjectW(None, PCWSTR::null()) }.ok().and_then(own);
        let job = job.filter(|job| unsafe { AssignProcessToJobObject(raw(job), raw(&process)) }.is_ok());
        if job.is_none() {
            mactatus_core::log::error("process", "작업 개체에 넣지 못했어요(시간이 지나면 이 프로세스만 끝내요).");
        }
        if unsafe { ResumeThread(raw(&thread)) } == u32::MAX {
            unsafe {
                let _ = TerminateProcess(raw(&process), 1);
            }
            return None;
        }
        // 자식에게 준 쪽은 여기서 닫아야 자식이 끝날 때 파이프가 닫힌다
        drop((child_stdin, child_stdout, child_stderr, thread));
        let to_file = |handle: OwnedHandle| unsafe { File::from_raw_handle(handle.into_raw_handle()) };
        Some(Child { process, job, stdin: parent_stdin.map(to_file), stdout: Some(to_file(parent_stdout)) })
    }

    /// 끝날 때까지 기다린다. 끝났으면 `true`.
    fn wait(&self, timeout: Duration) -> bool {
        let milliseconds = u32::try_from(timeout.as_millis()).unwrap_or(u32::MAX - 1).min(u32::MAX - 1);
        unsafe { WaitForSingleObject(raw(&self.process), milliseconds) == WAIT_OBJECT_0 }
    }

    fn exit_code(&self) -> Option<u32> {
        let mut code = 0u32;
        unsafe { GetExitCodeProcess(raw(&self.process), &mut code) }.ok().map(|()| code)
    }

    /// 손자 프로세스까지 끝낸다(작업 개체에 못 넣었으면 이 프로세스만).
    fn kill(&self) {
        unsafe {
            match &self.job {
                Some(job) => {
                    let _ = TerminateJobObject(raw(job), 1);
                }
                None => {
                    let _ = TerminateProcess(raw(&self.process), 1);
                }
            }
        }
    }
}

/// 자식에게 물려줄 핸들 목록(PROC_THREAD_ATTRIBUTE_HANDLE_LIST).
struct AttributeList<'a> {
    list: LPPROC_THREAD_ATTRIBUTE_LIST,
    _storage: Vec<u64>,
    _handles: &'a [HANDLE],
}

impl<'a> AttributeList<'a> {
    fn with_handles(handles: &'a [HANDLE]) -> Option<AttributeList<'a>> {
        let mut size = 0usize;
        // 크기만 묻는다(실패하면서 필요한 크기를 알려 준다)
        let _ = unsafe { InitializeProcThreadAttributeList(LPPROC_THREAD_ATTRIBUTE_LIST(std::ptr::null_mut()), 1, 0, &mut size) };
        if size == 0 {
            return None;
        }
        let mut storage = vec![0u64; size.div_ceil(8)];
        let list = LPPROC_THREAD_ATTRIBUTE_LIST(storage.as_mut_ptr().cast());
        unsafe { InitializeProcThreadAttributeList(list, 1, 0, &mut size) }.ok()?;
        let attributes = AttributeList { list, _storage: storage, _handles: handles };
        unsafe {
            UpdateProcThreadAttribute(
                list,
                0,
                PROC_THREAD_ATTRIBUTE_HANDLE_LIST as usize,
                Some(handles.as_ptr().cast()),
                size_of_val(handles),
                None,
                None,
            )
        }
        .ok()?;
        Some(attributes)
    }
}

impl Drop for AttributeList<'_> {
    fn drop(&mut self) {
        unsafe { DeleteProcThreadAttributeList(self.list) };
    }
}
