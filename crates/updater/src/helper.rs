//! 更新 helper：把当前 exe 复制成临时 helper，等主程序退出后替换目标 exe 并重启。
//!
//! 输入：目标 exe 路径（通常是当前安装位置）。
//! 输出：helper 进程启动；helper 入口返回是否实际应用了更新。
//! 不变量：目标目录不可写时走提权启动；helper 不放进 update 目录，避免清理时删到自身。

use crate::pending::apply_pending_update_impl;
use crate::unix_now_ms;
use std::io::Write as _;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::time::{Duration, Instant};

const UPDATE_HELPER_WAIT_TIMEOUT: Duration = Duration::from_secs(30);
const UPDATE_HELPER_RETRY_INTERVAL: Duration = Duration::from_millis(500);
const UPDATE_HELPER_LAUNCH_TIMEOUT: Duration = Duration::from_secs(2);
const UPDATE_HELPER_LAUNCH_RETRY_INTERVAL: Duration = Duration::from_millis(100);
/// helper 起来后先等这么久再动 exe，给主程序留出自行退出的时间。
const UPDATE_HELPER_EXIT_GRACE: Duration = Duration::from_millis(800);

/// 返回临时 helper 目录。helper 不放在 update 目录里，避免更新清理时删到自身。
pub fn update_helper_dir() -> PathBuf {
    dirs_next::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("HardwareWorkbench")
        .join("updater")
}

/// 返回 helper 日志路径。
pub fn update_helper_log_path() -> PathBuf {
    update_helper_dir().join("updater.log")
}

fn append_update_helper_log(message: impl AsRef<str>) {
    let dir = update_helper_dir();
    let _ = std::fs::create_dir_all(&dir);
    let line = format!(
        "[{}] {}\n",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        message.as_ref()
    );
    if let Ok(mut file) = std::fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open(update_helper_log_path())
    {
        let _ = file.write_all(line.as_bytes());
    }
}

fn cleanup_old_update_helpers(dir: &Path) {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return;
    };
    for entry in entries.flatten() {
        let path = entry.path();
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            continue;
        };
        if name.starts_with("hardware-workbench-updater-") && name.ends_with(".exe") {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(windows)]
fn launch_update_helper_elevated(helper_path: &Path, target_exe: &Path) -> Result<(), String> {
    use std::os::windows::ffi::OsStrExt as _;
    use windows_sys::Win32::UI::Shell::ShellExecuteW;
    use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

    let wide = |value: &std::ffi::OsStr| {
        value
            .encode_wide()
            .chain(std::iter::once(0))
            .collect::<Vec<_>>()
    };
    let verb = wide(std::ffi::OsStr::new("runas"));
    let helper = wide(helper_path.as_os_str());
    let parameters = format!("--apply-pending-update \"{}\"", target_exe.display());
    let parameters = wide(std::ffi::OsStr::new(&parameters));

    let result = unsafe {
        ShellExecuteW(
            std::ptr::null_mut(),
            verb.as_ptr(),
            helper.as_ptr(),
            parameters.as_ptr(),
            std::ptr::null(),
            SW_SHOWNORMAL,
        )
    } as isize;

    if result > 32 {
        append_update_helper_log("elevated helper launch requested");
        Ok(())
    } else {
        Err(format!(
            "请求管理员权限启动 updater helper 失败（ShellExecuteW={result}）：{}",
            std::io::Error::last_os_error()
        ))
    }
}

#[cfg(not(windows))]
fn launch_update_helper_elevated(_helper_path: &Path, _target_exe: &Path) -> Result<(), String> {
    Err("当前平台不支持请求管理员权限".into())
}

/// 探测目标 exe 所在目录当前用户是否有写权限。
///
/// 用于在启动 helper 前判断是否需要提权：安装到 Program Files 时普通用户对
/// 该目录无写权限，helper（普通权限）替换 exe（需在目录内重命名/创建文件）
/// 会失败。直接对运行中的 exe 做 open(write) 在 Windows 会因共享违例失败，
/// 即使有权限也判否，故改为在 exe 同目录尝试创建临时文件来探测目录可写性。
/// 不可写 ⇒ 需要 elevated。
fn exe_is_writable(target_exe: &Path) -> bool {
    let Some(dir) = target_exe.parent() else {
        return false;
    };
    let probe = dir.join(format!(
        ".hw_update_probe_{}",
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_nanos()
    ));
    match std::fs::File::create(&probe) {
        Ok(_) => {
            let _ = std::fs::remove_file(&probe);
            true
        }
        Err(_) => false,
    }
}

/// 复制当前 exe 为临时 helper，返回 helper 路径。
fn prepare_update_helper(target_exe: &Path) -> Result<PathBuf, String> {
    let helper_dir = update_helper_dir();
    std::fs::create_dir_all(&helper_dir).map_err(|e| format!("创建 updater 目录失败：{e}"))?;
    cleanup_old_update_helpers(&helper_dir);

    let launch_id = unix_now_ms();
    let helper_path = helper_dir.join(format!(
        "hardware-workbench-updater-{}-{launch_id}.exe",
        std::process::id(),
    ));
    std::fs::copy(target_exe, &helper_path).map_err(|e| {
        format!(
            "复制 updater helper 失败（{} → {}）：{e}",
            target_exe.display(),
            helper_path.display()
        )
    })?;

    append_update_helper_log(format!(
        "launch helper {} for target {}",
        helper_path.display(),
        target_exe.display()
    ));
    Ok(helper_path)
}

/// 反复以普通权限尝试启动 helper，直到它稳定运行或超时转提权。
fn spawn_normal_update_helper(helper_path: &Path, target_exe: &Path) -> Result<(), String> {
    let deadline = Instant::now() + UPDATE_HELPER_LAUNCH_TIMEOUT;
    loop {
        match Command::new(helper_path)
            .arg("--apply-pending-update")
            .arg(target_exe)
            .spawn()
        {
            Ok(mut child) => {
                std::thread::sleep(UPDATE_HELPER_LAUNCH_RETRY_INTERVAL);
                match child.try_wait() {
                    Ok(None) => {
                        append_update_helper_log(format!(
                            "helper launched with pid {}",
                            child.id()
                        ));
                        return Ok(());
                    }
                    Ok(Some(status)) => {
                        let error = format!("updater helper 启动后立即退出：{status}");
                        append_update_helper_log(&error);
                        if Instant::now() >= deadline {
                            append_update_helper_log(
                                "normal helper launch failed; requesting elevation",
                            );
                            return launch_update_helper_elevated(helper_path, target_exe).map_err(
                                |e| {
                                    format!(
                                        "{error}；{e}。日志：{}",
                                        update_helper_log_path().display()
                                    )
                                },
                            );
                        }
                    }
                    Err(error) => {
                        append_update_helper_log(format!("检查 helper 状态失败：{error}"));
                        return Ok(());
                    }
                }
            }
            Err(error) => {
                append_update_helper_log(format!("launch helper failed: {error}"));
                if Instant::now() >= deadline {
                    append_update_helper_log("normal helper launch failed; requesting elevation");
                    return launch_update_helper_elevated(helper_path, target_exe).map_err(|e| {
                        format!(
                            "普通权限启动 updater helper 失败：{error}；{e}。日志：{}",
                            update_helper_log_path().display()
                        )
                    });
                }
            }
        }

        std::thread::sleep(UPDATE_HELPER_LAUNCH_RETRY_INTERVAL);
    }
}

/// 复制当前 exe 为临时 helper，并启动 helper 负责替换目标 exe。
pub fn launch_update_helper(target_exe: &Path) -> Result<(), String> {
    let helper_path = prepare_update_helper(target_exe)?;

    // 提前探测目标 exe 是否可写。安装到 Program Files 时，普通用户无写权限，
    // helper（普通权限）反复 std::fs::copy 替换 exe 必然失败、重试 30s 后退出，
    // 而主程序早已 exit 无法转 elevated。故此处不可写时直接走 elevated（runas），
    // 让 helper 以管理员权限运行，一次成功。可写时走普通启动路径。
    if !exe_is_writable(target_exe) {
        append_update_helper_log(
            "target exe not writable by current user; requesting elevation upfront",
        );
        return launch_update_helper_elevated(&helper_path, target_exe).map_err(|e| {
            format!(
                "请求管理员权限启动 updater helper 失败：{e}。日志：{}",
                update_helper_log_path().display()
            )
        });
    }

    spawn_normal_update_helper(&helper_path, target_exe)
}

/// 临时 helper 入口：等待主程序退出后替换目标 exe，并重启目标程序。
pub fn run_update_helper(target_exe: &Path) -> Result<bool, String> {
    append_update_helper_log(format!("helper started for {}", target_exe.display()));
    std::thread::sleep(UPDATE_HELPER_EXIT_GRACE);

    let deadline = Instant::now() + UPDATE_HELPER_WAIT_TIMEOUT;

    let error = loop {
        match apply_pending_update_impl(target_exe, None) {
            Ok(true) => {
                append_update_helper_log("update applied");
                Command::new(target_exe)
                    .spawn()
                    .map_err(|e| format!("重启应用失败：{e}"))?;
                append_update_helper_log("target restarted");
                return Ok(true);
            }
            Ok(false) => {
                append_update_helper_log("no pending update");
                return Ok(false);
            }
            Err(error) => {
                if Instant::now() >= deadline {
                    break error;
                }
                std::thread::sleep(UPDATE_HELPER_RETRY_INTERVAL);
            }
        }
    };

    append_update_helper_log(format!("update failed: {error}"));
    Err(format!(
        "等待主程序退出并替换更新失败：{error}。日志：{}",
        update_helper_log_path().display()
    ))
}
