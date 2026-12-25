//! ファイルと環境変数の読み取り（ADR-0034）: `read_file(path) -> Result[str, IoError]` と `env(name) -> str | None`。
//! どちらも入口で現在のコンテキスト（agent の中ならその agent、外なら根）の Capability を検査する。

use std::cell::RefCell;
use std::io::Read as _;

use crate::{Header, ai, embed};

/// 読めるファイルの上限（16 MiB）。サイズの報告には頼らず、上限 + 1 バイトまで読んで判定する（ADR-0034 論点 8）
const MAX_FILE: u64 = 16 << 20;

/// 環境変数で読ませない名前: proxy が読む API キー（ADR-0034 論点 9。事故を減らすための拒否で、保証ではない）
const PROTECTED_NAMES: &[&str] = &["ANTHROPIC_API_KEY", "OPENAI_API_KEY"];

#[cfg(target_os = "linux")]
const O_NONBLOCK: i32 = 0o4000;
#[cfg(any(
    target_os = "macos",
    target_os = "ios",
    target_os = "freebsd",
    target_os = "netbsd",
    target_os = "openbsd",
    target_os = "dragonfly"
))]
const O_NONBLOCK: i32 = 0x4;
// 値の分からない環境ではビルドを止める（0 にすると、書き手のいない FIFO で open が止まる。対象は ADR-0029 の環境）
#[cfg(all(
    unix,
    not(any(
        target_os = "linux",
        target_os = "macos",
        target_os = "ios",
        target_os = "freebsd",
        target_os = "netbsd",
        target_os = "openbsd",
        target_os = "dragonfly"
    ))
))]
compile_error!("O_NONBLOCK is not known for this target (ADR-0034 point 8)");

thread_local! {
    /// 直前の `wys_read_file` の失敗（`kind`, `message`）
    static LAST_IO: RefCell<Option<(&'static str, String)>> = const { RefCell::new(None) };
    /// 直前の `wys_env` で値が見つかったか
    static ENV_FOUND: RefCell<bool> = const { RefCell::new(false) };
}

/// パスのファイルを読む。失敗は `(kind, message)`
fn read(path: &[u8]) -> Result<Vec<u8>, (&'static str, String)> {
    let shown = String::from_utf8_lossy(path).into_owned();
    if path.contains(&0) {
        return Err(("other", "the path contains a NUL byte".into()));
    }
    #[cfg(unix)]
    let p = {
        use std::os::unix::ffi::OsStrExt as _;
        std::path::Path::new(std::ffi::OsStr::from_bytes(path))
    };
    #[cfg(not(unix))]
    let p = std::path::Path::new(std::str::from_utf8(path).unwrap_or_default());
    let os_error = |e: std::io::Error| {
        let kind = match e.kind() {
            std::io::ErrorKind::NotFound => "not_found",
            std::io::ErrorKind::PermissionDenied => "permission",
            _ => "other",
        };
        (kind, format!("cannot read {shown}: {e}"))
    };
    // 書き手のいない FIFO は、普通に開くと open の時点で止まる。ブロックしない形で開き、開いた記述子で種類を確かめる
    let mut opts = std::fs::OpenOptions::new();
    opts.read(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt as _;
        opts.custom_flags(O_NONBLOCK);
    }
    let f = opts.open(p).map_err(os_error)?;
    let meta = f.metadata().map_err(os_error)?;
    if !meta.is_file() {
        return Err(("other", format!("cannot read {shown}: not a regular file")));
    }
    let mut bytes = Vec::new();
    f.take(MAX_FILE + 1)
        .read_to_end(&mut bytes)
        .map_err(os_error)?;
    if bytes.len() as u64 > MAX_FILE {
        return Err((
            "too_large",
            format!("cannot read {shown}: larger than 16 MiB"),
        ));
    }
    Ok(bytes)
}

/// `read_file(path)`: 中身を参照カウント 1 の文字列で返す。失敗なら null を返し、理由を覚える（`wys_io_failed`）。
///
/// # Safety
/// `path` は生存している文字列オブジェクトでなければならない。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wys_read_file(path: *const Header) -> *mut Header {
    // SAFETY: 関数の安全条件どおり。
    let path = unsafe { embed::bytes(path) };
    let result = if ai::capability_granted(ai::CAP_FS, "read_file") {
        read(path).and_then(|bytes| match String::from_utf8(bytes) {
            Ok(text) => Ok(text),
            Err(_) => Err((
                "invalid_utf8",
                format!(
                    "cannot read {}: the file is not valid UTF-8",
                    String::from_utf8_lossy(path)
                ),
            )),
        })
    } else {
        Err(("denied", "capability fs is not granted".into()))
    };
    match result {
        Ok(text) => {
            LAST_IO.with(|l| *l.borrow_mut() = None);
            embed::new_object(text.as_bytes())
        }
        Err(e) => {
            LAST_IO.with(|l| *l.borrow_mut() = Some(e));
            std::ptr::null_mut()
        }
    }
}

/// 直前の `wys_read_file` が失敗したか。
#[unsafe(no_mangle)]
pub extern "C" fn wys_io_failed() -> bool {
    LAST_IO.with(|l| l.borrow().is_some())
}

/// 直前の失敗の種類（参照カウント 1 の文字列）。
#[unsafe(no_mangle)]
pub extern "C" fn wys_io_err_kind() -> *mut Header {
    LAST_IO.with(|l| embed::new_object(l.borrow().as_ref().map_or("", |e| e.0).as_bytes()))
}

/// 直前の失敗のメッセージ（参照カウント 1 の文字列）。
#[unsafe(no_mangle)]
pub extern "C" fn wys_io_err_message() -> *mut Header {
    LAST_IO.with(|l| {
        embed::new_object(
            l.borrow()
                .as_ref()
                .map_or(String::new(), |e| e.1.clone())
                .as_bytes(),
        )
    })
}

/// `env(name)`: 値を参照カウント 1 の文字列で返す。なければ null（`wys_env_found` が偽）。
/// Capability `env` がなければ実行時エラー（黙って `None` にしない。ADR-0034 論点 3）。
/// API キーの名前は `None` にし、監査 `capability_denied`（`protected name`）を残す（論点 9）。
/// 値が UTF-8 でなければ、不正なバイトを置き換えて返す（本言語の `str` は UTF-8）。
///
/// # Safety
/// `name` は生存している文字列オブジェクトでなければならない。
#[unsafe(no_mangle)]
pub unsafe extern "C" fn wys_env(name: *const Header) -> *mut Header {
    // SAFETY: 関数の安全条件どおり。
    let name = unsafe { embed::bytes(name) };
    if !ai::capability_granted(ai::CAP_ENV, "env") {
        embed::runtime_error("capability env is not granted");
    }
    let value = if PROTECTED_NAMES.iter().any(|p| p.as_bytes() == name) {
        ai::audit_denied("env", "protected name");
        None
    } else if name.is_empty() || name.contains(&0) || name.contains(&b'=') {
        // `std::env::var_os` はこれらの名前でパニックし得る（名前として成り立たないので、ないものとする）
        None
    } else {
        #[cfg(unix)]
        let key = {
            use std::os::unix::ffi::OsStrExt as _;
            std::ffi::OsStr::from_bytes(name).to_os_string()
        };
        #[cfg(not(unix))]
        let key = std::ffi::OsString::from(String::from_utf8_lossy(name).into_owned());
        std::env::var_os(key)
    };
    ENV_FOUND.with(|f| *f.borrow_mut() = value.is_some());
    match value {
        Some(v) => {
            #[cfg(unix)]
            let bytes = {
                use std::os::unix::ffi::OsStrExt as _;
                String::from_utf8_lossy(v.as_bytes()).into_owned()
            };
            #[cfg(not(unix))]
            let bytes = v.to_string_lossy().into_owned();
            embed::new_object(bytes.as_bytes())
        }
        None => std::ptr::null_mut(),
    }
}

/// 直前の `wys_env` で値が見つかったか。
#[unsafe(no_mangle)]
pub extern "C" fn wys_env_found() -> bool {
    ENV_FOUND.with(|f| *f.borrow())
}
