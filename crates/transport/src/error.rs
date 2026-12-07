//! 传输错误类型与面向用户的中文翻译。
//!
//! 错误本体保持类型化（`TransportError`）；只有 `translate_error` 在边界把变体
//! 翻译成可操作的中文文案。变体分派与中文文案是用户契约，测试逐字钉住。

use serialport as sp;
use thiserror::Error;

// ── 第 41 轮：`Io` 臂的权限分支按 kind 判定，不按 OS 文案 ──
//
// `serial_permission_message` 的正文按 cfg 分叉（Linux 讲 dialout 用户组，其余
// 点名「串口被占用或无权限访问」），所以可移植的断言只有三件：OS 细节原样在场、
// 没落到通用 `IO 错误：` 框架、本 cfg 下的区分句在场。与机器 UI 语言无关。
#[cfg(test)]
pub(crate) fn assert_permission_advice(message: &str, detail: &str) {
    assert!(
        message.contains(detail),
        "OS 原话必须逐字留在建议里，实际: {message}"
    );
    assert!(
        !message.starts_with("IO 错误"),
        "权限失败不得落到通用 IO 框架，实际: {message}"
    );
    #[cfg(target_os = "linux")]
    assert!(
        message.contains("dialout"),
        "Linux 上的权限建议必须点名用户组，实际: {message}"
    );
    #[cfg(not(target_os = "linux"))]
    assert!(
        message.contains("串口被占用或无权限访问"),
        "非 Linux 上的权限建议必须点名占用/权限，实际: {message}"
    );
}

#[derive(Debug, Error)]
pub enum TransportError {
    #[error("no serial port is open")]
    NoOpenPort,
    #[error("port '{0}' is not open")]
    PortNotOpen(String),
    #[error("invalid hex input: {0}")]
    InvalidHex(String),
    #[error("serial error: {0}")]
    Serial(#[from] sp::Error),
    #[error("io error: {0}")]
    Io(#[from] std::io::Error),
    #[error("serial worker is closed")]
    WorkerClosed,
    #[error("serial write queue is full — 发送过快，请降低频率")]
    QueueFull,
}

pub type TransportResult<T> = Result<T, TransportError>;

/// 将传输错误翻译为用户友好的中文提示。
///
/// 按 `TransportError` 变体类型化分发，而非字符串匹配（文案微调不会导致漏译）。
/// 调用方应在错误产生时立即调用本函数并保存返回的中文文案，而非保存原始
/// `Display` 字符串后再翻译。
pub fn translate_error(err: &TransportError) -> String {
    match err {
        TransportError::NoOpenPort => "未打开任何串口".into(),
        TransportError::PortNotOpen(port) => format!("串口 {port} 未打开（可能已断开，请重连）"),
        TransportError::WorkerClosed => "串口工作线程已关闭（可能已断开，请重连）".into(),
        TransportError::QueueFull => "发送队列已满：发送过快，请降低频率".into(),
        TransportError::InvalidHex(msg) => format!("无效HEX：{msg}"),
        TransportError::Serial(e) => {
            // serialport 4.9 在 POSIX 上把 EACCES 保留成 `Io(PermissionDenied)`；
            // 它的 Windows 后端把 `ERROR_ACCESS_DENIED` 折进 `NoDevice`（与设备
            // 不存在共用），信息在依赖内部就已合并。因此先读类型化 kind：
            // 权限/超时/不存在能分就分，分不开的 `NoDevice` 在文案里同时点出
            // 「不存在或已被占用」两种可能，而不是默认成某一种。
            let msg = e.to_string();
            match e.kind() {
                sp::ErrorKind::Io(std::io::ErrorKind::PermissionDenied) => {
                    serial_permission_message(&msg)
                }
                sp::ErrorKind::NoDevice => format!(
                    "串口设备不存在或已被占用：{msg}（请检查设备连接，或是否被其他程序打开）"
                ),
                sp::ErrorKind::Io(std::io::ErrorKind::NotFound) => {
                    format!("串口设备不存在：{msg}")
                }
                sp::ErrorKind::Io(std::io::ErrorKind::TimedOut) => {
                    format!("串口操作超时：{msg}")
                }
                // 其余 kind（含 `Unknown`）才退回英文文案谓词：serialport 的描述
                // 可能来自更底层的后端，kind 未覆盖时仍给本地化系统一次机会。
                _ => {
                    let msg_lower = msg.to_ascii_lowercase();
                    if is_permission_denied(&msg_lower) {
                        serial_permission_message(&msg)
                    } else if msg_lower.contains("device not found")
                        || msg_lower.contains("not found")
                        || msg_lower.contains("does not exist")
                    {
                        format!("串口设备不存在：{msg}")
                    } else if msg_lower.contains("timeout") {
                        format!("串口操作超时：{msg}")
                    } else {
                        format!("串口错误：{msg}")
                    }
                }
            }
        }
        TransportError::Io(e) => {
            let message = e.to_string();
            match e.kind() {
                // 权限失败读 kind，不读 OS 文案（第 41 轮）：文案随系统语言本地化
                // （中文 Windows 实测「拒绝访问。 (os error 5)」，不含任何英文短语，
                // 且 Windows 报的码是 5 不是 13）。无需再兜 `raw_os_error()`：
                // `from_raw_os_error` 造的错必然已过 std 的码表（Windows
                // `ERROR_ACCESS_DENIED`/`WSAEACCES`、POSIX `EACCES`/`EPERM`
                // ⇒ `PermissionDenied`，std 1.92 pal 源码核过，Windows 两格另有
                // 本机用例实测），`Error::new`/`other` 造的错又没有原始码 ——
                // kind 之外再抄一份码表是永远多不出命中的死分支。
                // 第 42 轮起这条对**worker 侧的失败**也成立：端口 worker 的完成通道
                // 载荷已是 `io::Error` 本体（旧载荷是它的 `ToString`，等待方只能重包
                // 成 `ErrorKind::Other` —— 第 41 轮如实记下的那处收窄，根因在此）。
                std::io::ErrorKind::PermissionDenied => serial_permission_message(&message),
                // 「COM3 正在关闭中，请稍后重试」那句中文由 `open_serial` 直接 return
                // （它是全仓唯一造出 `TransportError::Io(WouldBlock)` 的出口），
                // 从不经过完成通道 —— 所以"文案已含中文"这个前提没有被
                // 本轮换载荷牵连。
                std::io::ErrorKind::WouldBlock => message,
                std::io::ErrorKind::TimedOut => format!("操作超时：{message}"),
                // 原注释说的"HEX 严格模式奇偶校验文案"已不存在：HEX 判定下沉到
                // `tool_core::parse_hex`，失败走 `TransportError::InvalidHex`。本轮普查
                // （1.92 实测 Win32 码 0..4000）没有任何 os 码映射成 `InvalidData`，
                // 本 crate 也没有造它的出口 —— 这一臂当前无生产者，按原样透出的取舍
                // 与 `WouldBlock` 同族（正文已是给人看的句子），留着但不编造用例。
                std::io::ErrorKind::InvalidData => message,
                _ => format!("IO 错误：{message}"),
            }
        }
    }
}

/// 全仓最后一处「读英文文案猜权限」：第 41 轮把 `Io` 臂改读 `kind()` 后，
/// 只剩 `Serial` 臂还用它 —— `sp::Error::kind` 在 POSIX 后端能给出
/// `ErrorKind::Io(PermissionDenied)`，但 Windows 后端把 `ERROR_ACCESS_DENIED`
/// 折进 `ErrorKind::NoDevice`（与「设备不存在」共用），kind 在那半边不可判定；
/// 逐平台修法见 `docs/known-gaps.md`「串口权限错误的逐平台修法（Serial 臂）」。
fn is_permission_denied(message: &str) -> bool {
    message.contains("access is denied")
        || message.contains("access denied")
        || message.contains("permission denied")
        || message.contains("operation not permitted")
        || message.contains("os error 13")
}

fn serial_permission_message(detail: &str) -> String {
    #[cfg(target_os = "linux")]
    {
        format!(
            "当前用户没有串口访问权限：{detail}\n\nUbuntu 用户通常需要加入 dialout 用户组：\n\nsudo usermod -aG dialout $USER\n\n完成后请注销并重新登录。不要使用 sudo 启动 Hardware Workbench。"
        )
    }

    #[cfg(not(target_os = "linux"))]
    {
        format!("串口被占用或无权限访问：{detail}，请检查是否已被其他程序打开")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // ── #8: translate_error 按变体分发 ──
    /// 「翻译出来的文案是给人看的中文」这条判据的最小形式。
    /// 原来三处只写 `!is_empty()` —— 任何字符串都能过，包括把臂删成 `err.to_string()`
    /// 之后那口英文 `Description(...)`；`is_empty` 对那种回归完全无感。
    fn contains_chinese(text: &str) -> bool {
        text.chars().any(|c| ('\u{4e00}'..='\u{9fff}').contains(&c))
    }

    #[test]
    fn translate_error_covers_all_variants() {
        let no_port = translate_error(&TransportError::NoOpenPort);
        assert!(
            contains_chinese(&no_port),
            "NoOpenPort 的文案不是中文：{no_port:?}"
        );
        assert!(translate_error(&TransportError::PortNotOpen("COM3".into())).contains("COM3"));
        let worker_closed = translate_error(&TransportError::WorkerClosed);
        assert!(
            contains_chinese(&worker_closed),
            "WorkerClosed 的文案不是中文：{worker_closed:?}"
        );
        let queue_full = translate_error(&TransportError::QueueFull);
        assert!(
            contains_chinese(&queue_full),
            "QueueFull 的文案不是中文：{queue_full:?}"
        );
        assert!(translate_error(&TransportError::InvalidHex("bad".into())).contains("bad"));
        // `Serial(sp::Error)` 现在可以用 `sp::Error::new` 直接构造；权限、占用、
        // 不存在三格由下方 `serial_arm_*` 用例驱动，这里只钉它不会落回英文。
        let serial = translate_error(&TransportError::Serial(sp::Error::new(
            sp::ErrorKind::Unknown,
            "weird backend failure",
        )));
        assert!(
            contains_chinese(&serial),
            "Serial 的兜底文案不是中文：{serial:?}"
        );
    }

    /// serialport 4.9 的 POSIX 后端把 EACCES 保留成 `Io(PermissionDenied)`；
    /// 这里用类型化 kind 驱动，不依赖描述文案的语言。
    #[test]
    fn serial_arm_reads_permission_from_the_typed_kind() {
        let message = translate_error(&TransportError::Serial(sp::Error::new(
            sp::ErrorKind::Io(std::io::ErrorKind::PermissionDenied),
            "拒绝访问。 (os error 5)",
        )));
        assert_permission_advice(&message, "拒绝访问。 (os error 5)");
    }

    /// Windows 后端把 `ERROR_ACCESS_DENIED` 折进 `NoDevice`，与设备不存在共用
    /// kind；文案必须同时点出两种可能，不能默认成「不存在」。
    #[test]
    fn serial_arm_discloses_no_device_as_missing_or_busy() {
        let message = translate_error(&TransportError::Serial(sp::Error::new(
            sp::ErrorKind::NoDevice,
            "Access is denied.",
        )));
        assert!(
            message.contains("不存在或已被占用"),
            "NoDevice 的两种可能没有同时披露：{message}"
        );
        assert!(
            message.contains("Access is denied."),
            "OS 原始描述被丢了：{message}"
        );
    }

    /// POSIX 的 ENOENT 在 serialport 里是 `Io(NotFound)`；按 kind 直接给出
    /// 「设备不存在」，不再依赖英文 "not found" 谓词。
    #[test]
    fn serial_arm_reads_missing_device_from_the_typed_kind() {
        let message = translate_error(&TransportError::Serial(sp::Error::new(
            sp::ErrorKind::Io(std::io::ErrorKind::NotFound),
            "No such file or directory (os error 2)",
        )));
        assert!(message.contains("串口设备不存在"), "{message}");
        assert!(message.contains("os error 2"), "{message}");
    }

    /// `Io` 臂五格里，`PermissionDenied` / `TimedOut` / `other` 三格**已有**跨平台用例
    /// （`translate_error_keeps_the_timeout_and_generic_frames_for_other_kinds` 等，Windows 跑得到 ——
    /// 本轮用变异核对覆盖时才发现，先前以为它们只在 linux）。剩下两格"原样透出"此前一处用例都没有：
    /// `WouldBlock`（那句「COM3 正在关闭中，请稍后重试」由 `open_serial` 直接造）与 `InvalidData`。
    /// 它们的契约恰恰是**不许**再包一层中文：包了就会出现「IO 错误：COM3 正在关闭中，请稍后重试」
    /// 这种两套说法叠在一起的用户可见文案。
    #[test]
    fn translate_error_passes_the_already_chinese_io_arms_through() {
        for (kind, detail) in [
            (
                std::io::ErrorKind::WouldBlock,
                "COM3 正在关闭中，请稍后重试",
            ),
            (
                std::io::ErrorKind::InvalidData,
                "文件不是本工具写出的数据格式",
            ),
        ] {
            let message = translate_error(&TransportError::Io(std::io::Error::new(kind, detail)));
            assert_eq!(
                message, detail,
                "kind {kind:?} 约定是原样透出（正文已是中文句子），再包一层会出现两套说法"
            );
        }
    }

    #[cfg(target_os = "linux")]
    #[test]
    fn translate_error_explains_linux_serial_group_permission() {
        let error = TransportError::Io(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "Permission denied (os error 13)",
        ));
        let message = translate_error(&error);
        assert!(message.contains("dialout"));
        assert!(message.contains("不要使用 sudo 启动 Hardware Workbench"));
    }

    /// 本机（中文 Windows）权限失败的 Display 原话 —— 「拒绝访问。」不含
    /// `is_permission_denied` 的任何一个英文短语，Windows 报的码也是 5 不是 13，
    /// 所以旧实现从不进建议分支（红证用例）。kind 仍带着权限信息，按 kind 判定即通。
    #[test]
    fn translate_error_routes_a_localised_permission_failure_by_kind() {
        let message = translate_error(&TransportError::Io(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "拒绝访问。 (os error 5)",
        )));
        assert_permission_advice(&message, "拒绝访问。 (os error 5)");
    }

    /// 英文机器上旧文案谓词本来就命中 "access is denied"；改读 kind 后这一句必须
    /// 逐字不变 —— 这条钉的是「修本地化判定没有弄坏英文行为」。
    #[test]
    fn translate_error_keeps_english_permission_wording_on_the_same_advice() {
        let message = translate_error(&TransportError::Io(std::io::Error::new(
            std::io::ErrorKind::PermissionDenied,
            "Access is denied. (os error 5)",
        )));
        assert_permission_advice(&message, "Access is denied. (os error 5)");
    }

    /// 对照组：`TimedOut` 与未点名 kind 的框架不因权限判定的改动而变。
    #[test]
    fn translate_error_keeps_the_timeout_and_generic_frames_for_other_kinds() {
        assert_eq!(
            translate_error(&TransportError::Io(std::io::Error::new(
                std::io::ErrorKind::TimedOut,
                "COM3 正在关闭中",
            ))),
            "操作超时：COM3 正在关闭中"
        );
        assert_eq!(
            translate_error(&TransportError::Io(std::io::Error::other("连接被拒绝"))),
            "IO 错误：连接被拒绝"
        );
    }

    /// 前提核实（Windows）：std 1.92 `pal/windows` 把 `ERROR_ACCESS_DENIED`(5)
    /// 映射成 `PermissionDenied`（`WSAEACCES` 同理），所以真 `from_raw_os_error`
    /// 造的错也直接进建议分支；`(os error 5)` 这半句是 Rust 自己追加的，
    /// 与系统语言无关，拿来当细节锚点。
    #[cfg(windows)]
    #[test]
    fn windows_raw_access_denied_reaches_the_permission_advice() {
        let raw = std::io::Error::from_raw_os_error(5);
        assert_eq!(
            raw.kind(),
            std::io::ErrorKind::PermissionDenied,
            "std 的映射前提变了（kind 不再是 PermissionDenied），这一族判定要重写"
        );
        let message = translate_error(&TransportError::Io(std::io::Error::from_raw_os_error(5)));
        assert_permission_advice(&message, "(os error 5)");
    }

    /// Windows 的 `os error 13` 是 `ERROR_INVALID_DATA`（数据无效），与 POSIX 的
    /// EACCES 无关 —— 旧实现的 `"os error 13"` 子串（照抄 POSIX 错误码）把它错包成
    /// 串口权限建议。按 kind 判定后它不得再进建议分支。
    #[cfg(windows)]
    #[test]
    fn windows_os_error_13_is_data_invalid_not_permission() {
        let raw = std::io::Error::from_raw_os_error(13);
        assert_ne!(
            raw.kind(),
            std::io::ErrorKind::PermissionDenied,
            "std 若把 13 映射成 PermissionDenied，本用例的前提（13≠EACCES）就变了"
        );
        let message = translate_error(&TransportError::Io(std::io::Error::from_raw_os_error(13)));
        assert!(
            !message.contains("串口被占用"),
            "非权限的 os error 13 又被文案谓词包成了串口权限建议，实际: {message}"
        );
        assert!(
            message.contains("(os error 13)"),
            "OS 细节必须原样在场，实际: {message}"
        );
    }

    /// 前提核实（POSIX）：std 1.92 `pal/unix` 有 `EACCES | EPERM => PermissionDenied`
    /// （`sys/pal/unix/mod.rs` 的 `decode_error_kind`），EACCES=13、EPERM=1，
    /// 旧谓词的 `"operation not permitted"`/`"os error 13"` 两句英文只有在英文
    /// locale 的机器上才命中（strerror 可被系统语言翻译）。
    #[cfg(unix)]
    #[test]
    fn posix_raw_eacces_and_eperm_reach_the_permission_advice() {
        for errno in [13, 1] {
            let raw = std::io::Error::from_raw_os_error(errno);
            assert_eq!(
                raw.kind(),
                std::io::ErrorKind::PermissionDenied,
                "errno {errno} 不再映射成 PermissionDenied，前提变了"
            );
            let message = translate_error(&TransportError::Io(std::io::Error::from_raw_os_error(
                errno,
            )));
            assert_permission_advice(&message, &format!("(os error {errno})"));
        }
    }
}
