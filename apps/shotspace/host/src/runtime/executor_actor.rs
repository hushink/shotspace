//! 实例执行器宿主：内联同步执行 / 每实例独立执行线程（Actor 模型）。
//!
//! 线程模式下 `InstanceExecutor`（执行世界、行为树与执行驱动）整体归后台线程独占，
//! 管理器的 tick 只做两件不阻塞的事：把最新时钟与生命周期控制写入有界邮箱，
//! 再从结果通道非阻塞 drain 事件、进度与识别快照。

use std::collections::VecDeque;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::sync::{Arc, Condvar, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};

use crate::plan::TimeOfDay;

use super::event::RuntimeEvent;
use super::executor::InstanceExecutor;
use super::instance::RuntimeCheckpoint;
use super::recognition::Snapshot;
use super::world::WindowView;

static ACTOR_SEQ: AtomicU64 = AtomicU64::new(1);

/// 一次管理器 tick 从执行器宿主取回的输出。
pub(crate) struct ExecutorOutput {
    /// 自上次 drain 以来累积的事件。
    pub events: Vec<RuntimeEvent>,
    /// 执行器当前进度检查点。
    pub progress: Option<RuntimeCheckpoint>,
    /// 执行线程异常（panic 隔离后回传）。
    pub error: Option<String>,
}

/// 管理器持有的执行器宿主。
pub(crate) enum ManagedExecutor {
    /// 同步内联执行（默认，测试与确定性场景）。
    Inline(InstanceExecutor),
    /// 独立执行线程（生产运行方式）。
    Actor(ActorExecutor),
}

impl ManagedExecutor {
    /// 包装为内联宿主。
    pub(crate) fn inline(executor: InstanceExecutor) -> Self {
        Self::Inline(executor)
    }

    /// 启动独立执行线程并包装为 Actor 宿主。
    pub(crate) fn spawn(executor: InstanceExecutor) -> Result<Self, String> {
        Ok(Self::Actor(ActorExecutor::spawn(executor)?))
    }

    /// 内联模式同步推进一帧；Actor 模式只把时钟投递到邮箱。
    pub(crate) fn tick(&mut self, now_ms: i64, time_of_day: TimeOfDay) -> Result<(), String> {
        match self {
            Self::Inline(executor) => match catch_unwind(AssertUnwindSafe(|| {
                let _ = executor.tick(now_ms, time_of_day);
            })) {
                Ok(()) => Ok(()),
                Err(payload) => Err(panic_message(payload.as_ref())),
            },
            Self::Actor(actor) => {
                actor.send_tick(now_ms, time_of_day);
                Ok(())
            }
        }
    }

    /// 取走执行输出：内联模式直接读取执行器，Actor 模式非阻塞 drain 结果通道。
    pub(crate) fn take_output(&mut self) -> ExecutorOutput {
        match self {
            Self::Inline(executor) => ExecutorOutput {
                events: executor.take_events(),
                progress: executor.progress().cloned(),
                error: None,
            },
            Self::Actor(actor) => actor.take_output(),
        }
    }

    /// 当前进度检查点（不阻塞）。
    pub(crate) fn progress(&self) -> Option<RuntimeCheckpoint> {
        match self {
            Self::Inline(executor) => executor.progress().cloned(),
            Self::Actor(actor) => actor.progress(),
        }
    }

    /// 当前识别快照（不阻塞）。
    pub(crate) fn snapshot(&self) -> Option<Snapshot> {
        match self {
            Self::Inline(executor) => executor.snapshot().cloned(),
            Self::Actor(actor) => actor.snapshot(),
        }
    }

    /// 刷新 HUD 快照。
    pub(crate) fn refresh_hud_snapshot(&mut self, now_ms: i64) {
        match self {
            Self::Inline(executor) => executor.refresh_hud_snapshot(now_ms),
            Self::Actor(actor) => actor.send_control(ActorControl::RefreshHud(now_ms)),
        }
    }

    /// 更新窗口句柄与视图。
    pub(crate) fn update_window(&mut self, window_handle: String, view: WindowView) {
        match self {
            Self::Inline(executor) => executor.update_window(window_handle, view),
            Self::Actor(actor) => actor.send_control(ActorControl::UpdateWindow {
                window_handle,
                view,
            }),
        }
    }

    /// 暂停执行（冻结/服务暂停）。
    pub(crate) fn suspend(&mut self, now_ms: i64) {
        match self {
            Self::Inline(executor) => executor.suspend(now_ms),
            Self::Actor(actor) => actor.send_control(ActorControl::Suspend(now_ms)),
        }
    }

    /// 中止当前轮次。
    pub(crate) fn abort(&mut self, now_ms: i64) {
        match self {
            Self::Inline(executor) => executor.abort(now_ms),
            Self::Actor(actor) => actor.send_control(ActorControl::Abort(now_ms)),
        }
    }

    /// 回退到检查点重新确认（恢复/解冻前）。
    pub(crate) fn rewind_for_resume(&mut self, now_ms: i64) {
        match self {
            Self::Inline(executor) => executor.rewind_for_resume(now_ms),
            Self::Actor(actor) => actor.send_control(ActorControl::RewindForResume(now_ms)),
        }
    }
}

enum ActorControl {
    Suspend(i64),
    Abort(i64),
    RewindForResume(i64),
    UpdateWindow { window_handle: String, view: WindowView },
    RefreshHud(i64),
}

enum ActorOutput {
    Tick {
        events: Vec<RuntimeEvent>,
        progress: Option<RuntimeCheckpoint>,
    },
    Panic(String),
}

struct ActorMailbox {
    controls: VecDeque<ActorControl>,
    pending_tick: Option<(i64, TimeOfDay)>,
    stop: bool,
}

impl Default for ActorMailbox {
    fn default() -> Self {
        Self {
            controls: VecDeque::new(),
            pending_tick: None,
            stop: false,
        }
    }
}

struct ActorShared {
    snapshot: Option<Snapshot>,
    progress: Option<RuntimeCheckpoint>,
}

impl ActorShared {
    fn publish(&mut self, executor: &InstanceExecutor) {
        self.snapshot = executor.snapshot().cloned();
        self.progress = executor.progress().cloned();
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 独立实例执行线程及其邮箱、输出通道与共享只读缓存。
pub(crate) struct ActorExecutor {
    mailbox: Arc<(Mutex<ActorMailbox>, Condvar)>,
    shared: Arc<Mutex<ActorShared>>,
    outputs: Receiver<ActorOutput>,
    join: Option<JoinHandle<()>>,
}

impl ActorExecutor {
    fn spawn(executor: InstanceExecutor) -> Result<Self, String> {
        let mailbox = Arc::new((Mutex::new(ActorMailbox::default()), Condvar::new()));
        let shared = Arc::new(Mutex::new(ActorShared {
            snapshot: executor.snapshot().cloned(),
            progress: executor.progress().cloned(),
        }));
        let (output_tx, output_rx) = mpsc::channel();
        let thread_mailbox = Arc::clone(&mailbox);
        let thread_shared = Arc::clone(&shared);
        let seq = ACTOR_SEQ.fetch_add(1, Ordering::Relaxed);
        let join = thread::Builder::new()
            .name(format!("shotspace-exec-{seq}"))
            .spawn(move || {
                actor_loop(executor, thread_mailbox, thread_shared, output_tx);
            })
            .map_err(|error| format!("启动实例执行线程失败：{error}"))?;
        Ok(Self {
            mailbox,
            shared,
            outputs: output_rx,
            join: Some(join),
        })
    }

    fn send_tick(&self, now_ms: i64, time_of_day: TimeOfDay) {
        let (lock, condvar) = &*self.mailbox;
        let mut mailbox = lock_unpoisoned(lock);
        if mailbox.stop {
            return;
        }
        // 单槽合并：执行线程繁忙时只保留最新时钟，避免旧帧积压。
        mailbox.pending_tick = Some((now_ms, time_of_day));
        condvar.notify_one();
    }

    fn send_control(&self, control: ActorControl) {
        let (lock, condvar) = &*self.mailbox;
        let mut mailbox = lock_unpoisoned(lock);
        if mailbox.stop {
            return;
        }
        match &control {
            ActorControl::RefreshHud(_) => {
                mailbox
                    .controls
                    .retain(|existing| !matches!(existing, ActorControl::RefreshHud(_)));
            }
            ActorControl::Suspend(_)
            | ActorControl::Abort(_)
            | ActorControl::RewindForResume(_) => {
                mailbox.pending_tick = None;
                mailbox
                    .controls
                    .retain(|existing| !matches!(existing, ActorControl::RefreshHud(_)));
            }
            ActorControl::UpdateWindow { .. } => {}
        }
        mailbox.controls.push_back(control);
        condvar.notify_one();
    }

    fn take_output(&mut self) -> ExecutorOutput {
        let mut events = Vec::new();
        let mut progress = None;
        let mut error = None;
        loop {
            match self.outputs.try_recv() {
                Ok(ActorOutput::Tick {
                    events: batch,
                    progress: batch_progress,
                }) => {
                    if let Some(value) = batch_progress {
                        progress = Some(value);
                    }
                    events.extend(batch);
                }
                Ok(ActorOutput::Panic(reason)) => {
                    error = Some(reason);
                }
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if error.is_none() {
                        error = Some("实例执行线程已退出".to_string());
                    }
                    break;
                }
            }
        }
        ExecutorOutput {
            events,
            progress,
            error,
        }
    }

    fn progress(&self) -> Option<RuntimeCheckpoint> {
        lock_unpoisoned(&self.shared).progress.clone()
    }

    fn snapshot(&self) -> Option<Snapshot> {
        lock_unpoisoned(&self.shared).snapshot.clone()
    }
}

impl Drop for ActorExecutor {
    fn drop(&mut self) {
        {
            let (lock, condvar) = &*self.mailbox;
            let mut mailbox = lock_unpoisoned(lock);
            mailbox.stop = true;
            mailbox.pending_tick = None;
            condvar.notify_all();
        }
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

fn actor_loop(
    mut executor: InstanceExecutor,
    mailbox: Arc<(Mutex<ActorMailbox>, Condvar)>,
    shared: Arc<Mutex<ActorShared>>,
    output_tx: mpsc::Sender<ActorOutput>,
) {
    let (lock, condvar) = &*mailbox;
    loop {
        let (controls, tick, stop) = {
            let mut guard = lock_unpoisoned(lock);
            while guard.controls.is_empty() && guard.pending_tick.is_none() && !guard.stop {
                guard = condvar
                    .wait(guard)
                    .unwrap_or_else(|poisoned| poisoned.into_inner());
            }
            let controls: Vec<ActorControl> = guard.controls.drain(..).collect();
            let tick = guard.pending_tick.take();
            let stop = guard.stop;
            (controls, tick, stop)
        };

        for control in controls {
            match control {
                ActorControl::Suspend(now_ms) => executor.suspend(now_ms),
                ActorControl::Abort(now_ms) => executor.abort(now_ms),
                ActorControl::RewindForResume(now_ms) => executor.rewind_for_resume(now_ms),
                ActorControl::UpdateWindow {
                    window_handle,
                    view,
                } => executor.update_window(window_handle, view),
                ActorControl::RefreshHud(now_ms) => executor.refresh_hud_snapshot(now_ms),
            }
        }
        lock_unpoisoned(&shared).publish(&executor);
        if stop {
            break;
        }

        let Some((now_ms, time_of_day)) = tick else {
            continue;
        };

        let outcome = catch_unwind(AssertUnwindSafe(|| {
            let _ = executor.tick(now_ms, time_of_day);
            let events = executor.take_events();
            let progress = executor.progress().cloned();
            (events, progress)
        }));
        match outcome {
            Ok((events, progress)) => {
                lock_unpoisoned(&shared).publish(&executor);
                if output_tx
                    .send(ActorOutput::Tick { events, progress })
                    .is_err()
                {
                    break;
                }
            }
            Err(payload) => {
                let _ = output_tx.send(ActorOutput::Panic(panic_message(payload.as_ref())));
                break;
            }
        }
    }
}

fn panic_message(payload: &(dyn std::any::Any + Send)) -> String {
    if let Some(message) = payload.downcast_ref::<&str>() {
        (*message).to_string()
    } else if let Some(message) = payload.downcast_ref::<String>() {
        message.clone()
    } else {
        "未知 panic".to_string()
    }
}
