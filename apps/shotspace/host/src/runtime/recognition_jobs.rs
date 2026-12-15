//! 识别作业调度：有界队列、执行线程与 Ack 回写。
//!
//! 决策层与驱动层只负责**提交**识别作业并在之后的 tick 中**非阻塞**收取 Ack，
//! 真正的截图与 OCR 在独立执行线程里完成。默认的同步内联实现用于测试与确定性场景：
//! `submit` 立即完成并把 Ack 放入待收取队列，因此调用方仍按原语义在同一个 tick 内拿到结果。

use std::collections::{BTreeSet, HashMap, VecDeque};
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::mpsc::{self, Receiver, SyncSender, TrySendError};
use std::sync::{Arc, Mutex, MutexGuard};
use std::thread::{self, JoinHandle};
use std::time::Instant;

use crate::plan::{Plan, RecognitionItemId, TemplateId};

use super::instance::InstanceId;
use super::logging;
use super::recognition::{RecognitionHistory, Snapshot};
use super::recognizer::{FrameSignature, SnapshotRecognizer};

/// 识别任务所属的结果通道：决策识别与 HUD 展示刷新互不抢占 Ack。
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum RecognitionLane {
    /// 路径决策与步骤执行使用的识别结果。
    Decision,
    /// 界面 HUD 展示使用的低频快照。
    Hud,
}

/// 提交给执行后端的识别作业。
#[derive(Debug, Clone)]
pub struct RecognitionJob {
    /// 作业编号，由 [`RecognitionHub`] 统一分配。
    pub job_id: u64,
    /// 结果通道。
    pub lane: RecognitionLane,
    /// 所属实例。
    pub instance_id: InstanceId,
    /// 识别代次；取消、切换窗口或中止后旧代次 Ack 应被丢弃。
    pub epoch: u64,
    /// 方案只读快照。
    pub plan: Arc<Plan>,
    /// 使用的识别模板。
    pub template_id: TemplateId,
    /// 要识别的识别项。
    pub items: Vec<RecognitionItemId>,
    /// 目标窗口句柄。
    pub window_handle: String,
    /// 窗口指纹。
    pub window_fingerprint: String,
    /// 识别历史（随作业移动，Ack 回传更新后的历史）。
    pub history: RecognitionHistory,
    /// 发起识别请求的时间（Unix 毫秒）。
    pub requested_at_ms: i64,
}

/// 识别请求（尚未分配作业编号）。
#[derive(Debug, Clone)]
pub struct RecognitionRequest {
    /// 结果通道。
    pub lane: RecognitionLane,
    /// 所属实例。
    pub instance_id: InstanceId,
    /// 识别代次。
    pub epoch: u64,
    /// 方案只读快照。
    pub plan: Arc<Plan>,
    /// 使用的识别模板。
    pub template_id: TemplateId,
    /// 要识别的识别项。
    pub items: Vec<RecognitionItemId>,
    /// 目标窗口句柄。
    pub window_handle: String,
    /// 窗口指纹。
    pub window_fingerprint: String,
    /// 识别历史。
    pub history: RecognitionHistory,
    /// 发起识别请求的时间（Unix 毫秒）。
    pub requested_at_ms: i64,
}

/// 识别作业完成后的回执；只允许 tick 线程把结果写回执行世界。
#[derive(Debug, Clone)]
pub struct RecognitionAck {
    /// 对应作业编号。
    pub job_id: u64,
    /// 结果通道。
    pub lane: RecognitionLane,
    /// 所属实例。
    pub instance_id: InstanceId,
    /// 识别代次。
    pub epoch: u64,
    /// 识别快照。
    pub snapshot: Snapshot,
    /// 更新后的识别历史。
    pub history: RecognitionHistory,
}

/// 画面签名作业的提交错误。
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SignatureSubmitError {
    /// 当前识别后端不支持画面签名采集。
    Unsupported,
    /// 有界队列已满。
    QueueFull,
    /// 执行线程已停止。
    Stopped,
}

/// 画面签名作业：仅采集窗口低分辨率画面签名。
#[derive(Debug, Clone)]
pub struct FrameSignatureJob {
    /// 作业编号。
    pub job_id: u64,
    /// 所属实例。
    pub instance_id: InstanceId,
    /// 识别代次。
    pub epoch: u64,
    /// 目标窗口句柄。
    pub window_handle: String,
    /// 发起时间（Unix 毫秒）。
    pub requested_at_ms: i64,
}

/// 画面签名回执。
#[derive(Debug, Clone)]
pub struct FrameSignatureAck {
    /// 对应作业编号。
    pub job_id: u64,
    /// 所属实例。
    pub instance_id: InstanceId,
    /// 识别代次。
    pub epoch: u64,
    /// 画面签名；采集失败时为 `None`。
    pub signature: Option<FrameSignature>,
}

/// 识别作业执行后端。
pub trait RecognitionDispatcher: Send + Sync {
    /// 尝试提交作业；队列满或后端不可用时立即返回错误，绝不阻塞调用线程。
    fn submit(&self, job: RecognitionJob) -> Result<(), String>;

    /// 非阻塞收取一个已完成回执。
    fn try_recv(&self) -> Option<RecognitionAck>;

    /// 尝试提交画面签名作业；默认不支持。
    fn submit_signature(&self, _job: FrameSignatureJob) -> Result<(), SignatureSubmitError> {
        Err(SignatureSubmitError::Unsupported)
    }

    /// 非阻塞收取画面签名回执。
    fn try_recv_signature(&self) -> Option<FrameSignatureAck> {
        None
    }
}

fn lock_unpoisoned<T>(mutex: &Mutex<T>) -> MutexGuard<'_, T> {
    mutex
        .lock()
        .unwrap_or_else(|poisoned| poisoned.into_inner())
}

/// 同步内联后端：`submit` 时立即执行识别并把 Ack 放入待收取队列。
///
/// 测试与默认构造使用该实现，使既有测试仍可在虚拟时钟下确定性完成。
pub struct InlineRecognitionDispatcher {
    recognizer: Arc<dyn SnapshotRecognizer>,
    acks: Mutex<VecDeque<RecognitionAck>>,
    signature_acks: Mutex<VecDeque<FrameSignatureAck>>,
}

impl InlineRecognitionDispatcher {
    /// 用识别来源构造内联后端。
    pub fn new(recognizer: Arc<dyn SnapshotRecognizer>) -> Self {
        Self {
            recognizer,
            acks: Mutex::new(VecDeque::new()),
            signature_acks: Mutex::new(VecDeque::new()),
        }
    }
}

impl RecognitionDispatcher for InlineRecognitionDispatcher {
    fn submit(&self, job: RecognitionJob) -> Result<(), String> {
        logging::debug(
            Some(&job.instance_id),
            format!(
                "内联识别开始：job={} lane={:?} template={:?} items={:?} epoch={}",
                job.job_id, job.lane, job.template_id, job.items, job.epoch
            ),
        );
        let started = Instant::now();
        let mut history = job.history.clone();
        let snapshot = self.recognizer.snapshot(
            job.plan.as_ref(),
            &job.template_id,
            &job.items,
            &job.window_handle,
            &job.window_fingerprint,
            &mut history,
            job.requested_at_ms,
        );
        logging::debug(
            Some(&job.instance_id),
            format!(
                "内联识别完成：job={} lane={:?} 耗时={}ms 结果项={}",
                job.job_id,
                job.lane,
                started.elapsed().as_millis(),
                snapshot.values.len()
            ),
        );
        let ack = RecognitionAck {
            job_id: job.job_id,
            lane: job.lane,
            instance_id: job.instance_id,
            epoch: job.epoch,
            snapshot,
            history,
        };
        lock_unpoisoned(&self.acks).push_back(ack);
        Ok(())
    }

    fn try_recv(&self) -> Option<RecognitionAck> {
        lock_unpoisoned(&self.acks).pop_front()
    }

    fn submit_signature(&self, job: FrameSignatureJob) -> Result<(), SignatureSubmitError> {
        logging::debug(
            Some(&job.instance_id),
            format!(
                "内联画面签名开始：job={} epoch={} handle={}",
                job.job_id, job.epoch, job.window_handle
            ),
        );
        let started = Instant::now();
        let signature = self.recognizer.frame_signature(&job.window_handle);
        logging::debug(
            Some(&job.instance_id),
            format!(
                "内联画面签名完成：job={} 耗时={}ms 成功={}",
                job.job_id,
                started.elapsed().as_millis(),
                signature.is_some()
            ),
        );
        lock_unpoisoned(&self.signature_acks).push_back(FrameSignatureAck {
            job_id: job.job_id,
            instance_id: job.instance_id,
            epoch: job.epoch,
            signature,
        });
        Ok(())
    }

    fn try_recv_signature(&self) -> Option<FrameSignatureAck> {
        lock_unpoisoned(&self.signature_acks).pop_front()
    }
}

enum WorkerJob {
    Recognition(RecognitionJob),
    Signature(FrameSignatureJob),
}

/// 有界队列 + 固定工作线程池后端。
pub struct ThreadedRecognitionDispatcher {
    job_tx: SyncSender<WorkerJob>,
    ack_rx: Mutex<Receiver<RecognitionAck>>,
    signature_ack_rx: Mutex<Receiver<FrameSignatureAck>>,
    _workers: Vec<JoinHandle<()>>,
}

impl ThreadedRecognitionDispatcher {
    /// 启动工作线程池；`queue_capacity` 是等待执行的有界队列容量。
    pub fn new(
        recognizer: Arc<dyn SnapshotRecognizer>,
        workers: usize,
        queue_capacity: usize,
    ) -> Result<Self, String> {
        if workers == 0 {
            return Err("识别工作线程数必须大于 0".to_string());
        }
        if queue_capacity == 0 {
            return Err("识别队列容量必须大于 0".to_string());
        }
        let (job_tx, job_rx) = mpsc::sync_channel::<WorkerJob>(queue_capacity);
        let (ack_tx, ack_rx) = mpsc::channel::<RecognitionAck>();
        let (signature_ack_tx, signature_ack_rx) = mpsc::channel::<FrameSignatureAck>();
        let job_rx = Arc::new(Mutex::new(job_rx));
        logging::info(
            None,
            format!("识别线程池启动：workers={workers} queue_capacity={queue_capacity}"),
        );
        let mut handles = Vec::with_capacity(workers);
        for index in 0..workers {
            let receiver = Arc::clone(&job_rx);
            let ack_sender = ack_tx.clone();
            let signature_sender = signature_ack_tx.clone();
            let recognizer = Arc::clone(&recognizer);
            let thread_name = format!("shotspace-ocr-{index}");
            let worker_name = thread_name.clone();
            let handle = thread::Builder::new()
                .name(thread_name)
                .spawn(move || {
                    logging::debug(None, format!("识别工作线程启动：name={worker_name}"));
                    loop {
                        let job = {
                            let receiver = lock_unpoisoned(&receiver);
                            receiver.recv()
                        };
                        let Ok(job) = job else {
                            break;
                        };
                        match job {
                            WorkerJob::Recognition(job) => {
                                logging::debug(
                                    Some(&job.instance_id),
                                    format!(
                                        "开始识别作业：job={} lane={:?} template={:?} items={:?} epoch={} requested_at={}",
                                        job.job_id,
                                        job.lane,
                                        job.template_id,
                                        job.items,
                                        job.epoch,
                                        job.requested_at_ms
                                    ),
                                );
                                let ack = execute_job(recognizer.as_ref(), job);
                                if ack_sender.send(ack).is_err() {
                                    logging::warn(None, "识别结果通道已关闭，工作线程退出");
                                    break;
                                }
                            }
                            WorkerJob::Signature(job) => {
                                logging::debug(
                                    Some(&job.instance_id),
                                    format!(
                                        "开始画面签名作业：job={} epoch={} handle={}",
                                        job.job_id, job.epoch, job.window_handle
                                    ),
                                );
                                let started = Instant::now();
                                let signature = catch_unwind(AssertUnwindSafe(|| {
                                    recognizer.frame_signature(&job.window_handle)
                                }))
                                .ok()
                                .flatten();
                                logging::debug(
                                    Some(&job.instance_id),
                                    format!(
                                        "画面签名作业完成：job={} 耗时={}ms 成功={}",
                                        job.job_id,
                                        started.elapsed().as_millis(),
                                        signature.is_some()
                                    ),
                                );
                                let ack = FrameSignatureAck {
                                    job_id: job.job_id,
                                    instance_id: job.instance_id,
                                    epoch: job.epoch,
                                    signature,
                                };
                                if signature_sender.send(ack).is_err() {
                                    logging::warn(None, "画面签名结果通道已关闭，工作线程退出");
                                    break;
                                }
                            }
                        }
                    }
                    logging::debug(None, format!("识别工作线程退出：name={worker_name}"));
                })
                .map_err(|error| format!("启动识别工作线程失败：{error}"))?;
            handles.push(handle);
        }
        Ok(Self {
            job_tx,
            ack_rx: Mutex::new(ack_rx),
            signature_ack_rx: Mutex::new(signature_ack_rx),
            _workers: handles,
        })
    }
}

impl RecognitionDispatcher for ThreadedRecognitionDispatcher {
    fn submit(&self, job: RecognitionJob) -> Result<(), String> {
        match self.job_tx.try_send(WorkerJob::Recognition(job)) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(WorkerJob::Recognition(job))) => {
                logging::warn(
                    Some(&job.instance_id),
                    format!(
                        "识别队列已满，拒绝作业：job={} lane={:?}",
                        job.job_id, job.lane
                    ),
                );
                Err("识别队列已满".to_string())
            }
            Err(TrySendError::Disconnected(WorkerJob::Recognition(job))) => {
                logging::error(
                    Some(&job.instance_id),
                    format!(
                        "识别执行线程已停止，拒绝作业：job={} lane={:?}",
                        job.job_id, job.lane
                    ),
                );
                Err("识别执行线程已停止".to_string())
            }
            Err(_) => Err("识别队列状态异常".to_string()),
        }
    }

    fn try_recv(&self) -> Option<RecognitionAck> {
        lock_unpoisoned(&self.ack_rx).try_recv().ok()
    }

    fn submit_signature(&self, job: FrameSignatureJob) -> Result<(), SignatureSubmitError> {
        match self.job_tx.try_send(WorkerJob::Signature(job)) {
            Ok(()) => Ok(()),
            Err(TrySendError::Full(WorkerJob::Signature(job))) => {
                logging::warn(
                    Some(&job.instance_id),
                    format!(
                        "识别队列已满，拒绝画面签名作业：job={} epoch={}",
                        job.job_id, job.epoch
                    ),
                );
                Err(SignatureSubmitError::QueueFull)
            }
            Err(TrySendError::Disconnected(WorkerJob::Signature(job))) => {
                logging::error(
                    Some(&job.instance_id),
                    format!(
                        "识别执行线程已停止，拒绝画面签名作业：job={} epoch={}",
                        job.job_id, job.epoch
                    ),
                );
                Err(SignatureSubmitError::Stopped)
            }
            Err(_) => Err(SignatureSubmitError::Stopped),
        }
    }

    fn try_recv_signature(&self) -> Option<FrameSignatureAck> {
        lock_unpoisoned(&self.signature_ack_rx).try_recv().ok()
    }
}

/// 识别调度中心：统一分配作业编号、按实例与通道路由 Ack。
pub struct RecognitionHub {
    dispatcher: Arc<dyn RecognitionDispatcher>,
    next_job_id: AtomicU64,
    inboxes: Mutex<HashMap<(InstanceId, RecognitionLane), VecDeque<RecognitionAck>>>,
    signature_inboxes: Mutex<HashMap<InstanceId, VecDeque<FrameSignatureAck>>>,
}

impl RecognitionHub {
    /// 使用自定义后端构造调度中心。
    pub fn new(dispatcher: Arc<dyn RecognitionDispatcher>) -> Self {
        Self {
            dispatcher,
            next_job_id: AtomicU64::new(1),
            inboxes: Mutex::new(HashMap::new()),
            signature_inboxes: Mutex::new(HashMap::new()),
        }
    }

    /// 构造同步内联调度中心（测试与默认配置）。
    pub fn inline(recognizer: Arc<dyn SnapshotRecognizer>) -> Self {
        Self::new(Arc::new(InlineRecognitionDispatcher::new(recognizer)))
    }

    /// 构造有界队列 + 工作线程池调度中心。
    pub fn threaded(
        recognizer: Arc<dyn SnapshotRecognizer>,
        workers: usize,
        queue_capacity: usize,
    ) -> Result<Self, String> {
        let dispatcher = ThreadedRecognitionDispatcher::new(recognizer, workers, queue_capacity)?;
        Ok(Self::new(Arc::new(dispatcher)))
    }

    /// 尝试提交识别请求并返回作业编号；后端拒绝时不阻塞。
    pub fn submit(&self, request: RecognitionRequest) -> Result<u64, String> {
        let job_id = self.next_job_id.fetch_add(1, Ordering::Relaxed);
        let job = RecognitionJob {
            job_id,
            lane: request.lane,
            instance_id: request.instance_id,
            epoch: request.epoch,
            plan: request.plan,
            template_id: request.template_id,
            items: request.items,
            window_handle: request.window_handle,
            window_fingerprint: request.window_fingerprint,
            history: request.history,
            requested_at_ms: request.requested_at_ms,
        };
        self.dispatcher.submit(job)?;
        Ok(job_id)
    }

    /// 尝试提交画面签名采集作业并返回作业编号；后端拒绝时不阻塞。
    pub fn submit_frame_signature(
        &self,
        instance_id: InstanceId,
        epoch: u64,
        window_handle: String,
        requested_at_ms: i64,
    ) -> Result<u64, SignatureSubmitError> {
        let job_id = self.next_job_id.fetch_add(1, Ordering::Relaxed);
        let job = FrameSignatureJob {
            job_id,
            instance_id,
            epoch,
            window_handle,
            requested_at_ms,
        };
        self.dispatcher.submit_signature(job)?;
        Ok(job_id)
    }

    /// 非阻塞收取指定实例的画面签名回执。
    pub fn try_recv_frame_signature(
        &self,
        instance_id: &InstanceId,
    ) -> Option<FrameSignatureAck> {
        let mut inboxes = lock_unpoisoned(&self.signature_inboxes);
        if let Some(inbox) = inboxes.get_mut(instance_id)
            && let Some(ack) = inbox.pop_front()
        {
            return Some(ack);
        }
        while let Some(ack) = self.dispatcher.try_recv_signature() {
            if ack.instance_id == *instance_id {
                return Some(ack);
            }
            inboxes
                .entry(ack.instance_id.clone())
                .or_default()
                .push_back(ack);
        }
        None
    }

    /// 非阻塞收取指定实例与通道的 Ack；其他实例/通道的 Ack 暂存到各自收件箱。
    pub fn try_recv(
        &self,
        instance_id: &InstanceId,
        lane: RecognitionLane,
    ) -> Option<RecognitionAck> {
        let mut inboxes = lock_unpoisoned(&self.inboxes);
        let key = (instance_id.clone(), lane);
        if let Some(inbox) = inboxes.get_mut(&key)
            && let Some(ack) = inbox.pop_front()
        {
            return Some(ack);
        }
        while let Some(ack) = self.dispatcher.try_recv() {
            if ack.instance_id == *instance_id && ack.lane == lane {
                return Some(ack);
            }
            inboxes
                .entry((ack.instance_id.clone(), ack.lane))
                .or_default()
                .push_back(ack);
        }
        None
    }
}

fn execute_job(recognizer: &dyn SnapshotRecognizer, job: RecognitionJob) -> RecognitionAck {
    let started = Instant::now();
    let mut history = job.history.clone();
    let outcome = catch_unwind(AssertUnwindSafe(|| {
        recognizer.snapshot(
            job.plan.as_ref(),
            &job.template_id,
            &job.items,
            &job.window_handle,
            &job.window_fingerprint,
            &mut history,
            job.requested_at_ms,
        )
    }));
    let (snapshot, history) = match outcome {
        Ok(snapshot) => {
            logging::debug(
                Some(&job.instance_id),
                format!(
                    "识别作业完成：job={} lane={:?} 耗时={}ms 结果项={}",
                    job.job_id,
                    job.lane,
                    started.elapsed().as_millis(),
                    snapshot.values.len()
                ),
            );
            (snapshot, history)
        }
        Err(_) => {
            logging::warn(
                Some(&job.instance_id),
                format!(
                    "识别作业异常，已转兜底快照：job={} lane={:?} 耗时={}ms",
                    job.job_id,
                    job.lane,
                    started.elapsed().as_millis()
                ),
            );
            let mut history = job.history.clone();
            let snapshot = fallback_snapshot(
                job.plan.as_ref(),
                &job.template_id,
                &job.items,
                &job.window_fingerprint,
                &mut history,
                job.requested_at_ms,
            );
            (snapshot, history)
        }
    };
    RecognitionAck {
        job_id: job.job_id,
        lane: job.lane,
        instance_id: job.instance_id,
        epoch: job.epoch,
        snapshot,
        history,
    }
}

fn fallback_snapshot(
    plan: &Plan,
    template_id: &TemplateId,
    items: &[RecognitionItemId],
    window_fingerprint: &str,
    history: &mut RecognitionHistory,
    now_ms: i64,
) -> Snapshot {
    let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
    let mut seen = BTreeSet::new();
    for item in items {
        if !seen.insert(*item) {
            continue;
        }
        let Some(effective) = plan.effective_config(template_id, *item) else {
            continue;
        };
        let result = history.fallback(*item, effective.config.fallback.clone());
        snapshot.insert(*item, result);
    }
    snapshot
}

#[cfg(test)]
mod tests {
    use std::sync::atomic::{AtomicBool, Ordering};
    use std::sync::{Arc, Condvar, Mutex};
    use std::thread::ThreadId;
    use std::time::{Duration, Instant};

    use crate::plan::{Plan, RecognitionItemId, TemplateId};
    use crate::runtime::{
        InstanceId, RecognitionHistory, RecognitionLane, RecognitionRequest, RecognitionResult,
        Snapshot, SnapshotRecognizer,
    };

    use super::*;

    struct Gate {
        open: Mutex<bool>,
        condvar: Condvar,
    }

    impl Gate {
        fn new(open: bool) -> Self {
            Self {
                open: Mutex::new(open),
                condvar: Condvar::new(),
            }
        }

        fn open(&self) {
            *self.open.lock().expect("锁可用") = true;
            self.condvar.notify_all();
        }

        fn wait_open(&self, timeout: Duration) -> bool {
            let deadline = Instant::now() + timeout;
            let mut open = self.open.lock().expect("锁可用");
            while !*open {
                let remaining = deadline.saturating_duration_since(Instant::now());
                if remaining.is_zero() {
                    return false;
                }
                let (guard, _) = self
                    .condvar
                    .wait_timeout(open, remaining)
                    .expect("等待条件变量");
                open = guard;
            }
            true
        }

        fn wait_until_open(&self) {
            let mut open = self.open.lock().expect("锁可用");
            while !*open {
                open = self.condvar.wait(open).expect("等待条件变量");
            }
        }
    }

    struct CountingRecognizer {
        calls: Arc<Mutex<Vec<(i64, Vec<RecognitionItemId>)>>>,
        threads: Arc<Mutex<Vec<ThreadId>>>,
        started: Option<Arc<Gate>>,
        release: Option<Arc<Gate>>,
        value: String,
        signature: Option<FrameSignature>,
    }

    impl CountingRecognizer {
        fn new() -> Self {
            Self {
                calls: Arc::new(Mutex::new(Vec::new())),
                threads: Arc::new(Mutex::new(Vec::new())),
                started: None,
                release: None,
                value: "100:100".to_string(),
                signature: None,
            }
        }

        fn with_signature(signature: FrameSignature) -> Self {
            Self {
                signature: Some(signature),
                ..Self::new()
            }
        }

        fn gated(started: Arc<Gate>, release: Arc<Gate>) -> Self {
            Self {
                started: Some(started),
                release: Some(release),
                ..Self::new()
            }
        }

        fn calls(&self) -> usize {
            self.calls.lock().expect("锁可用").len()
        }

        fn threads(&self) -> Vec<ThreadId> {
            self.threads.lock().expect("锁可用").clone()
        }
    }

    impl SnapshotRecognizer for CountingRecognizer {
        fn snapshot(
            &self,
            _plan: &Plan,
            _template_id: &TemplateId,
            items: &[RecognitionItemId],
            window_handle: &str,
            window_fingerprint: &str,
            history: &mut RecognitionHistory,
            now_ms: i64,
        ) -> Snapshot {
            self.calls
                .lock()
                .expect("锁可用")
                .push((now_ms, items.to_vec()));
            self.threads
                .lock()
                .expect("锁可用")
                .push(std::thread::current().id());
            if let Some(started) = &self.started {
                started.open();
            }
            if let Some(release) = &self.release {
                release.wait_until_open();
            }
            let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
            let result = RecognitionResult::Text {
                value: format!("{}-{}", self.value, window_handle),
            };
            snapshot.insert(RecognitionItemId::CharacterPosition, result.clone());
            let _ = history.resolve(
                RecognitionItemId::CharacterPosition,
                Some(result),
                Default::default(),
            );
            snapshot
        }

        fn frame_signature(&self, _window_handle: &str) -> Option<FrameSignature> {
            self.threads
                .lock()
                .expect("锁可用")
                .push(std::thread::current().id());
            self.signature.clone()
        }
    }

    struct PanicOnceRecognizer {
        panicked: AtomicBool,
        value: String,
    }

    impl SnapshotRecognizer for PanicOnceRecognizer {
        fn snapshot(
            &self,
            _plan: &Plan,
            _template_id: &TemplateId,
            _items: &[RecognitionItemId],
            _window_handle: &str,
            window_fingerprint: &str,
            history: &mut RecognitionHistory,
            now_ms: i64,
        ) -> Snapshot {
            if !self.panicked.swap(true, Ordering::SeqCst) {
                panic!("模拟 OCR 崩溃");
            }
            let mut snapshot = Snapshot::new(window_fingerprint, now_ms);
            let result = RecognitionResult::Text {
                value: self.value.clone(),
            };
            snapshot.insert(RecognitionItemId::CharacterPosition, result.clone());
            let _ = history.resolve(
                RecognitionItemId::CharacterPosition,
                Some(result),
                Default::default(),
            );
            snapshot
        }
    }

    fn request(
        instance_id: &str,
        lane: RecognitionLane,
        history: RecognitionHistory,
        now_ms: i64,
    ) -> RecognitionRequest {
        RecognitionRequest {
            lane,
            instance_id: InstanceId::from(instance_id),
            epoch: 0,
            plan: Arc::new(Plan::new("p1", "测试方案")),
            template_id: TemplateId::from("default"),
            items: vec![RecognitionItemId::CharacterPosition],
            window_handle: "0x1234".into(),
            window_fingerprint: "fp-1".into(),
            history,
            requested_at_ms: now_ms,
        }
    }

    fn wait_for_ack(
        hub: &RecognitionHub,
        instance_id: &InstanceId,
        lane: RecognitionLane,
        timeout: Duration,
    ) -> Option<RecognitionAck> {
        let deadline = Instant::now() + timeout;
        while Instant::now() < deadline {
            if let Some(ack) = hub.try_recv(instance_id, lane) {
                return Some(ack);
            }
            std::thread::sleep(Duration::from_millis(5));
        }
        hub.try_recv(instance_id, lane)
    }

    #[test]
    fn inline_hub_completes_jobs_immediately_and_isolates_lanes_and_instances() {
        let recognizer: Arc<dyn SnapshotRecognizer> = Arc::new(CountingRecognizer::new());
        let hub = RecognitionHub::inline(recognizer);
        let mut history = RecognitionHistory::default();
        history.resolve(
            RecognitionItemId::CharacterPosition,
            Some(RecognitionResult::Text {
                value: "1:1".into(),
            }),
            Default::default(),
        );

        let job_id = hub
            .submit(request(
                "i-1",
                RecognitionLane::Decision,
                history,
                1_000,
            ))
            .expect("内联提交应成功");

        assert!(
            hub.try_recv(&InstanceId::from("i-2"), RecognitionLane::Decision)
                .is_none(),
            "不同实例的 Ack 不得串扰"
        );
        assert!(
            hub.try_recv(&InstanceId::from("i-1"), RecognitionLane::Hud)
                .is_none(),
            "不同通道的 Ack 不得串扰"
        );

        let ack = hub
            .try_recv(&InstanceId::from("i-1"), RecognitionLane::Decision)
            .expect("内联 Ack 应立即可取");
        assert_eq!(ack.job_id, job_id);
        assert_eq!(ack.epoch, 0);
        assert_eq!(ack.snapshot.captured_at_ms, 1_000);
        assert_eq!(
            ack.snapshot.get(RecognitionItemId::CharacterPosition),
            Some(&RecognitionResult::Text {
                value: "100:100-0x1234".into()
            })
        );
        assert!(ack.history.last_valid(RecognitionItemId::CharacterPosition).is_some());
        assert!(
            hub.try_recv(&InstanceId::from("i-1"), RecognitionLane::Decision)
                .is_none(),
            "Ack 取走后不应重复返回"
        );
    }

    #[test]
    fn threaded_hub_runs_jobs_off_thread_and_rejects_when_queue_is_full() {
        let started = Arc::new(Gate::new(false));
        let release = Arc::new(Gate::new(false));
        let recognizer = Arc::new(CountingRecognizer::gated(
            Arc::clone(&started),
            Arc::clone(&release),
        ));
        let hub = RecognitionHub::threaded(recognizer.clone(), 1, 1).expect("启动线程池");

        let submit_started = Instant::now();
        let first_id = hub
            .submit(request(
                "i-1",
                RecognitionLane::Decision,
                RecognitionHistory::default(),
                100,
            ))
            .expect("第一个作业");
        assert!(
            started.wait_open(Duration::from_secs(2)),
            "工作线程应开始执行第一个作业"
        );
        assert!(
            submit_started.elapsed() < Duration::from_millis(500),
            "submit 不得阻塞等待 OCR"
        );
        assert!(
            hub.try_recv(&InstanceId::from("i-1"), RecognitionLane::Decision)
                .is_none(),
            "作业未完成前不应有 Ack"
        );

        let second_id = hub
            .submit(request(
                "i-1",
                RecognitionLane::Decision,
                RecognitionHistory::default(),
                200,
            ))
            .expect("队列容量内的第二个作业");
        let third = hub.submit(request(
            "i-1",
            RecognitionLane::Decision,
            RecognitionHistory::default(),
            300,
        ));
        assert!(third.is_err(), "队列满时应立即拒绝而不是阻塞");

        release.open();
        let first_ack = wait_for_ack(
            &hub,
            &InstanceId::from("i-1"),
            RecognitionLane::Decision,
            Duration::from_secs(2),
        )
        .expect("第一个 Ack");
        let second_ack = wait_for_ack(
            &hub,
            &InstanceId::from("i-1"),
            RecognitionLane::Decision,
            Duration::from_secs(2),
        )
        .expect("第二个 Ack");
        let mut ids = vec![first_ack.job_id, second_ack.job_id];
        ids.sort_unstable();
        let mut expected = vec![first_id, second_id];
        expected.sort_unstable();
        assert_eq!(ids, expected);
        assert_eq!(recognizer.calls(), 2);

        let main_thread = std::thread::current().id();
        assert!(
            recognizer
                .threads()
                .iter()
                .all(|thread| *thread != main_thread),
            "截图与 OCR 必须在工作线程执行"
        );
    }

    #[test]
    fn threaded_hub_turns_recognizer_panic_into_fallback_ack_and_worker_stays_alive() {
        let recognizer: Arc<dyn SnapshotRecognizer> = Arc::new(PanicOnceRecognizer {
            panicked: AtomicBool::new(false),
            value: "7:7".into(),
        });
        let hub = RecognitionHub::threaded(recognizer, 1, 4).expect("启动线程池");

        let first_id = hub
            .submit(request(
                "i-1",
                RecognitionLane::Decision,
                RecognitionHistory::default(),
                100,
            ))
            .expect("第一个作业");
        let first = wait_for_ack(
            &hub,
            &InstanceId::from("i-1"),
            RecognitionLane::Decision,
            Duration::from_secs(2),
        )
        .expect("panic 的作业也要有 Ack");
        assert_eq!(first.job_id, first_id);
        assert_eq!(first.snapshot.captured_at_ms, 100);

        let second_id = hub
            .submit(request(
                "i-1",
                RecognitionLane::Decision,
                RecognitionHistory::default(),
                200,
            ))
            .expect("第二个作业");
        let second = wait_for_ack(
            &hub,
            &InstanceId::from("i-1"),
            RecognitionLane::Decision,
            Duration::from_secs(2),
        )
        .expect("工作线程应继续存活");
        assert_eq!(second.job_id, second_id);
        assert_eq!(
            second.snapshot.get(RecognitionItemId::CharacterPosition),
            Some(&RecognitionResult::Text {
                value: "7:7".into()
            })
        );
    }

    #[test]
    fn threaded_hub_requires_worker_and_queue_capacity() {
        let recognizer: Arc<dyn SnapshotRecognizer> = Arc::new(CountingRecognizer::new());
        assert!(RecognitionHub::threaded(Arc::clone(&recognizer), 0, 4).is_err());
        assert!(RecognitionHub::threaded(recognizer, 1, 0).is_err());
    }

    #[test]
    fn threaded_hub_collects_frame_signature_ack_without_crossing_snapshot_lane() {
        let baseline = FrameSignature::from_image(&image::RgbaImage::from_pixel(
            64,
            48,
            image::Rgba([0, 0, 0, 255]),
        ));
        let recognizer = Arc::new(CountingRecognizer::with_signature(baseline.clone()));
        let hub = RecognitionHub::threaded(recognizer, 1, 4).expect("启动线程池");
        let instance = InstanceId::from("sig-i");
        let job_id = hub
            .submit_frame_signature(instance.clone(), 0, "0x1234".into(), 100)
            .expect("提交画面签名作业");
        let ack = {
            let deadline = std::time::Instant::now() + Duration::from_secs(2);
            loop {
                if let Some(ack) = hub.try_recv_frame_signature(&instance) {
                    break ack;
                }
                assert!(
                    std::time::Instant::now() < deadline,
                    "等待画面签名 Ack 超时"
                );
                std::thread::sleep(Duration::from_millis(5));
            }
        };
        assert_eq!(ack.job_id, job_id);
        assert_eq!(ack.epoch, 0);
        assert_eq!(ack.signature, Some(baseline));
        assert!(
            hub.try_recv(&instance, RecognitionLane::Decision)
                .is_none(),
            "画面签名 Ack 不得进入快照通道"
        );
    }

    #[test]
    fn inline_hub_frame_signature_returns_signature_immediately() {
        let signature = FrameSignature::from_image(&image::RgbaImage::from_pixel(
            64,
            48,
            image::Rgba([255, 255, 255, 255]),
        ));
        let recognizer: Arc<dyn SnapshotRecognizer> =
            Arc::new(CountingRecognizer::with_signature(signature.clone()));
        let hub = RecognitionHub::inline(recognizer);
        let instance = InstanceId::from("sig-inline");
        let job_id = hub
            .submit_frame_signature(instance.clone(), 3, "0x1234".into(), 42)
            .expect("提交画面签名作业");
        let ack = hub
            .try_recv_frame_signature(&instance)
            .expect("内联 Ack 应立即可取");
        assert_eq!(ack.job_id, job_id);
        assert_eq!(ack.epoch, 3);
        assert_eq!(ack.signature, Some(signature));
    }

    #[test]
    fn threaded_hub_logs_pool_lifecycle_job_start_and_completion() {
        let (job_id, logs) = crate::runtime::logging::test_capture::capture(|| {
            let recognizer: Arc<dyn SnapshotRecognizer> = Arc::new(CountingRecognizer::new());
            let hub = RecognitionHub::threaded(recognizer, 1, 4).expect("启动线程池");
            let job_id = hub
                .submit(request(
                    "log-thread-i",
                    RecognitionLane::Decision,
                    RecognitionHistory::default(),
                    100,
                ))
                .expect("提交作业");
            let ack = wait_for_ack(
                &hub,
                &InstanceId::from("log-thread-i"),
                RecognitionLane::Decision,
                Duration::from_secs(2),
            )
            .expect("Ack");
            assert_eq!(ack.job_id, job_id);
            job_id
        });
        assert!(
            logs.iter().any(|line| line.contains("识别线程池启动")
                && line.contains("workers=1")
                && line.contains("queue_capacity=4")),
            "缺少线程池启动日志: {logs:?}"
        );
        assert!(
            logs.iter().any(|line| line.contains("识别工作线程启动")),
            "缺少工作线程启动日志: {logs:?}"
        );
        assert!(
            logs.iter().any(|line| line.contains("[log-thread-i]")
                && line.contains("开始识别作业")
                && line.contains(&format!("job={job_id}"))),
            "缺少单作业开始日志: {logs:?}"
        );
        assert!(
            logs.iter().any(|line| line.contains("[log-thread-i]")
                && line.contains("识别作业完成")
                && line.contains(&format!("job={job_id}"))),
            "缺少单作业完成日志: {logs:?}"
        );
    }

    #[test]
    fn threaded_hub_logs_queue_full_rejection() {
        let started = Arc::new(Gate::new(false));
        let release = Arc::new(Gate::new(false));
        let recognizer = Arc::new(CountingRecognizer::gated(
            Arc::clone(&started),
            Arc::clone(&release),
        ));
        let (_, logs) = crate::runtime::logging::test_capture::capture(|| {
            let hub = RecognitionHub::threaded(recognizer.clone(), 1, 1).expect("启动线程池");
            hub.submit(request(
                "log-full-i",
                RecognitionLane::Decision,
                RecognitionHistory::default(),
                1,
            ))
            .expect("第一个作业");
            assert!(started.wait_open(Duration::from_secs(2)));
            hub.submit(request(
                "log-full-i",
                RecognitionLane::Decision,
                RecognitionHistory::default(),
                2,
            ))
            .expect("队列容量内");
            let rejected = hub.submit(request(
                "log-full-i",
                RecognitionLane::Decision,
                RecognitionHistory::default(),
                3,
            ));
            assert!(rejected.is_err());
            release.open();
        });
        assert!(
            logs.iter()
                .any(|line| line.contains("识别队列已满") && line.contains("[log-full-i]")),
            "缺少队列满日志: {logs:?}"
        );
    }
}
