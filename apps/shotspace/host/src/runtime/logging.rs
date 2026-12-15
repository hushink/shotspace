//! 运行时统一日志入口：所有运行过程日志通过 `log` crate 输出，
//! 由 Tauri 日志插件同步写入标准输出与日志文件。

use super::instance::InstanceId;

/// 运行时日志统一 target，便于日志插件按模块过滤。
pub(crate) const LOG_TARGET: &str = "shotspace::runtime";

/// 记录 debug 级别运行时日志。
pub(crate) fn debug(instance: Option<&InstanceId>, message: impl AsRef<str>) {
    emit(log::Level::Debug, instance, message.as_ref());
}

/// 记录 info 级别运行时日志。
pub(crate) fn info(instance: Option<&InstanceId>, message: impl AsRef<str>) {
    emit(log::Level::Info, instance, message.as_ref());
}

/// 记录 warn 级别运行时日志。
pub(crate) fn warn(instance: Option<&InstanceId>, message: impl AsRef<str>) {
    emit(log::Level::Warn, instance, message.as_ref());
}

/// 记录 error 级别运行时日志。
pub(crate) fn error(instance: Option<&InstanceId>, message: impl AsRef<str>) {
    emit(log::Level::Error, instance, message.as_ref());
}

fn emit(level: log::Level, instance: Option<&InstanceId>, message: &str) {
    let line = match instance {
        Some(id) => format!("[{id}] {message}"),
        None => message.to_string(),
    };
    #[cfg(test)]
    test_capture::record(level, &line);
    log::log!(target: LOG_TARGET, level, "{line}");
}

/// 测试辅助：在指定闭包执行期间捕获运行时日志（并行测试通过全局锁串行化捕获区间）。
#[cfg(test)]
pub(crate) mod test_capture {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Mutex, MutexGuard};

    static ENABLED: AtomicBool = AtomicBool::new(false);
    static CAPTURE_LOCK: Mutex<()> = Mutex::new(());
    static BUFFER: Mutex<Vec<String>> = Mutex::new(Vec::new());

    struct EnabledGuard;

    impl Drop for EnabledGuard {
        fn drop(&mut self) {
            ENABLED.store(false, Ordering::SeqCst);
        }
    }

    pub(crate) fn record(level: log::Level, line: &str) {
        if ENABLED.load(Ordering::SeqCst)
            && let Ok(mut buffer) = BUFFER.lock()
        {
            buffer.push(format!("{} {line}", level.as_str()));
        }
    }

    /// 捕获一次操作期间（含其派生线程）产生的运行时日志。
    pub(crate) fn capture<T>(run: impl FnOnce() -> T) -> (T, Vec<String>) {
        let _serial: MutexGuard<'_, ()> = CAPTURE_LOCK
            .lock()
            .unwrap_or_else(|poisoned| poisoned.into_inner());
        if let Ok(mut buffer) = BUFFER.lock() {
            buffer.clear();
        }
        ENABLED.store(true, Ordering::SeqCst);
        let guard = EnabledGuard;
        let result = run();
        drop(guard);
        let logs = BUFFER
            .lock()
            .map(|buffer| buffer.clone())
            .unwrap_or_default();
        (result, logs)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runtime_log_lines_include_level_and_instance_id() {
        let (_, logs) = test_capture::capture(|| {
            info(Some(&InstanceId::from("log-i-1")), "测试信息");
            debug(None, format!("无实例调试 {}", 42));
            warn(Some(&InstanceId::from("log-i-2")), "警告");
        });
        assert!(
            logs.iter()
                .any(|line| line.contains("INFO") && line.contains("[log-i-1] 测试信息")),
            "缺少带实例标识的 INFO 日志: {logs:?}"
        );
        assert!(
            logs.iter()
                .any(|line| line.contains("DEBUG") && line.contains("无实例调试 42")),
            "缺少无实例 DEBUG 日志: {logs:?}"
        );
        assert!(
            logs.iter()
                .any(|line| line.contains("WARN") && line.contains("[log-i-2] 警告")),
            "缺少带实例标识的 WARN 日志: {logs:?}"
        );
    }
}
