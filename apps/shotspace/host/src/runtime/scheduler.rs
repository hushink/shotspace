//! 前台租约调度：同一时刻只有一个实例独占键鼠输入。
//!
//! 步骤级租约：实例只在需要输入时申请前台，一次租约执行一个完整步骤；
//! 等待 / 识别 / 加载期间释放。等待队列按优先级（用户 > 异常插队 > 普通）
//! 排序，同优先级 FIFO；看门狗超时后强制释放并把租约转交给队首。

use std::collections::VecDeque;

use serde::{Deserialize, Serialize};

use super::error::RuntimeError;
use super::instance::InstanceId;
use super::lease::{ForegroundLease, LeaseWatchdog};

/// 租约优先级：用户操作优先于异常插队，异常插队优先于普通步骤。
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub enum LeasePriority {
    /// 普通步骤。
    Normal,
    /// 异常（死亡 / 回城 / 验证码）插队。
    Urgent,
    /// 用户操作。
    User,
}

/// 租约申请。
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct LeaseRequest {
    /// 申请实例。
    pub instance_id: InstanceId,
    /// 本次租约最长持有时间（毫秒）。
    pub max_duration_ms: i64,
    /// 优先级。
    pub priority: LeasePriority,
}

impl LeaseRequest {
    /// 构造租约申请。
    pub fn new(
        instance_id: impl Into<InstanceId>,
        max_duration_ms: i64,
        priority: LeasePriority,
    ) -> Self {
        Self {
            instance_id: instance_id.into(),
            max_duration_ms,
            priority,
        }
    }

    /// 普通优先级的租约申请。
    pub fn normal(instance_id: impl Into<InstanceId>, max_duration_ms: i64) -> Self {
        Self::new(instance_id, max_duration_ms, LeasePriority::Normal)
    }
}

/// 一次租约申请的结果。
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum LeaseDecision {
    /// 当前无租约，已立即授予。
    Granted(ForegroundLease),
    /// 已有实例持有租约，申请已排队等待。
    Queued,
}

/// 租约释放 / 过期 / 取消后的调度变化。
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LeaseStep {
    /// 本次释放的租约。
    pub released: Option<ForegroundLease>,
    /// 自动转交给队首实例的新租约。
    pub granted: Option<ForegroundLease>,
}

/// 前台租约调度器。
#[derive(Debug, Default, Clone)]
pub struct ForegroundScheduler {
    watchdog: LeaseWatchdog,
    queue: VecDeque<LeaseRequest>,
}

impl ForegroundScheduler {
    /// 构造空调度器。
    pub fn new() -> Self {
        Self::default()
    }

    /// 当前活跃租约。
    pub fn active(&self) -> Option<&ForegroundLease> {
        self.watchdog.active()
    }

    /// 按调度顺序读取等待队列。
    pub fn queue(&self) -> impl Iterator<Item = &LeaseRequest> {
        self.queue.iter()
    }

    /// 指定实例是否正在排队等待。
    pub fn is_queued(&self, instance_id: &InstanceId) -> bool {
        self.queue
            .iter()
            .any(|request| &request.instance_id == instance_id)
    }

    /// 申请租约：空闲时立即授予，否则按优先级排队。
    pub fn request(
        &mut self,
        request: LeaseRequest,
        now_ms: i64,
    ) -> Result<LeaseDecision, RuntimeError> {
        if request.max_duration_ms <= 0 {
            return Err(RuntimeError::InvalidLeaseDuration);
        }
        if self
            .watchdog
            .active()
            .is_some_and(|lease| lease.instance_id == request.instance_id)
            || self.is_queued(&request.instance_id)
        {
            return Err(RuntimeError::LeaseAlreadyRequested(request.instance_id));
        }

        if self.watchdog.active().is_none() {
            let lease = ForegroundLease::new(
                request.instance_id,
                now_ms,
                request.max_duration_ms,
            )?;
            self.watchdog.grant(lease.clone())?;
            return Ok(LeaseDecision::Granted(lease));
        }

        let insert_at = self
            .queue
            .iter()
            .position(|queued| queued.priority < request.priority)
            .unwrap_or(self.queue.len());
        self.queue.insert(insert_at, request);
        Ok(LeaseDecision::Queued)
    }

    /// 持有者主动释放租约；随后自动把租约转交给队首。
    pub fn release(
        &mut self,
        instance_id: &InstanceId,
        now_ms: i64,
    ) -> Result<LeaseStep, RuntimeError> {
        if self
            .watchdog
            .active()
            .is_none_or(|lease| &lease.instance_id != instance_id)
        {
            return Err(RuntimeError::LeaseNotHeld(instance_id.clone()));
        }

        let released = self.watchdog.release();
        let granted = self.hand_off(now_ms);
        Ok(LeaseStep { released, granted })
    }

    /// 取消实例的排队或持有租约（停止 / 冻结时调用）。
    pub fn cancel(&mut self, instance_id: &InstanceId, now_ms: i64) -> LeaseStep {
        if self.queue.iter().any(|request| &request.instance_id == instance_id) {
            self.queue
                .retain(|request| &request.instance_id != instance_id);
            return LeaseStep::default();
        }
        if self
            .watchdog
            .active()
            .is_some_and(|lease| &lease.instance_id == instance_id)
        {
            let released = self.watchdog.release();
            let granted = self.hand_off(now_ms);
            return LeaseStep { released, granted };
        }
        LeaseStep::default()
    }

    /// 看门狗检查：租约到期则强制释放并转交；没有到期租约时返回 `None`。
    pub fn tick(&mut self, now_ms: i64) -> Option<LeaseStep> {
        let released = self.watchdog.expire(now_ms)?;
        let granted = self.hand_off(now_ms);
        Some(LeaseStep {
            released: Some(released),
            granted,
        })
    }

    /// 把租约交给等待队列的队首。
    fn hand_off(&mut self, now_ms: i64) -> Option<ForegroundLease> {
        let request = self.queue.pop_front()?;
        let lease = ForegroundLease::new(
            request.instance_id,
            now_ms,
            request.max_duration_ms,
        )
        .ok()?;
        self.watchdog.grant(lease.clone()).ok()?;
        Some(lease)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn id(value: &str) -> InstanceId {
        InstanceId::from(value)
    }

    #[test]
    fn scheduler_grants_an_idle_lease_immediately() {
        let mut scheduler = ForegroundScheduler::new();
        let decision = scheduler
            .request(LeaseRequest::normal("i-1", 500), 1_000)
            .expect("申请租约");

        let LeaseDecision::Granted(lease) = decision else {
            panic!("空闲时应立即授予");
        };
        assert_eq!(lease.instance_id, id("i-1"));
        assert_eq!(lease.granted_at_ms, 1_000);
        assert_eq!(lease.expires_at_ms, 1_500);
        assert_eq!(scheduler.active(), Some(&lease));
        assert_eq!(scheduler.queue().count(), 0);
    }

    #[test]
    fn scheduler_queues_a_second_request_until_release() {
        let mut scheduler = ForegroundScheduler::new();
        scheduler
            .request(LeaseRequest::normal("i-1", 500), 1_000)
            .expect("授予 i-1");

        let decision = scheduler
            .request(LeaseRequest::normal("i-2", 400), 1_100)
            .expect("排队 i-2");
        assert_eq!(decision, LeaseDecision::Queued);
        assert!(scheduler.is_queued(&id("i-2")));
        assert_eq!(
            scheduler.active().map(|lease| &lease.instance_id),
            Some(&id("i-1"))
        );

        let step = scheduler.release(&id("i-1"), 1_200).expect("释放 i-1");
        assert_eq!(
            step.released.as_ref().map(|lease| &lease.instance_id),
            Some(&id("i-1"))
        );
        let granted = step.granted.expect("应转交给 i-2");
        assert_eq!(granted.instance_id, id("i-2"));
        assert_eq!(granted.granted_at_ms, 1_200);
        assert_eq!(granted.expires_at_ms, 1_600);
        assert_eq!(scheduler.active(), Some(&granted));
        assert!(!scheduler.is_queued(&id("i-2")));
    }

    #[test]
    fn scheduler_hands_off_fifo_within_same_priority() {
        let mut scheduler = ForegroundScheduler::new();
        scheduler
            .request(LeaseRequest::normal("i-1", 500), 0)
            .expect("授予 i-1");
        for name in ["i-2", "i-3", "i-4"] {
            scheduler
                .request(LeaseRequest::normal(name, 500), 0)
                .expect("排队");
        }

        let holders: Vec<String> = scheduler.queue().map(|r| r.instance_id.0.clone()).collect();
        assert_eq!(holders, vec!["i-2", "i-3", "i-4"]);

        let first = scheduler.release(&id("i-1"), 100).expect("释放").granted;
        assert_eq!(first.map(|lease| lease.instance_id), Some(id("i-2")));
        let second = scheduler.release(&id("i-2"), 200).expect("释放").granted;
        assert_eq!(second.map(|lease| lease.instance_id), Some(id("i-3")));
        let third = scheduler.release(&id("i-3"), 300).expect("释放").granted;
        assert_eq!(third.map(|lease| lease.instance_id), Some(id("i-4")));
        let last = scheduler.release(&id("i-4"), 400).expect("释放");
        assert!(last.granted.is_none());
        assert!(scheduler.active().is_none());
    }

    #[test]
    fn scheduler_lets_urgent_jump_ahead_of_normal() {
        let mut scheduler = ForegroundScheduler::new();
        scheduler
            .request(LeaseRequest::normal("i-1", 500), 0)
            .expect("授予 i-1");
        scheduler
            .request(LeaseRequest::normal("i-2", 500), 0)
            .expect("排队 i-2");
        scheduler
            .request(LeaseRequest::new("i-3", 500, LeasePriority::Urgent), 0)
            .expect("排队 i-3");

        let holders: Vec<&str> = scheduler
            .queue()
            .map(|request| request.instance_id.0.as_str())
            .collect();
        assert_eq!(holders, vec!["i-3", "i-2"]);
    }

    #[test]
    fn user_request_takes_priority_over_urgent_and_normal() {
        let mut scheduler = ForegroundScheduler::new();
        scheduler
            .request(LeaseRequest::normal("i-1", 500), 0)
            .expect("授予 i-1");
        scheduler
            .request(LeaseRequest::normal("i-2", 500), 0)
            .expect("排队普通");
        scheduler
            .request(LeaseRequest::new("i-3", 500, LeasePriority::Urgent), 0)
            .expect("排队异常");
        scheduler
            .request(LeaseRequest::new("i-4", 500, LeasePriority::User), 0)
            .expect("排队用户");

        let holders: Vec<&str> = scheduler
            .queue()
            .map(|request| request.instance_id.0.as_str())
            .collect();
        assert_eq!(holders, vec!["i-4", "i-3", "i-2"]);

        // 高优先级内部仍保持 FIFO。
        scheduler
            .request(LeaseRequest::new("i-5", 500, LeasePriority::User), 0)
            .expect("排队用户 2");
        let holders: Vec<&str> = scheduler
            .queue()
            .map(|request| request.instance_id.0.as_str())
            .collect();
        assert_eq!(holders, vec!["i-4", "i-5", "i-3", "i-2"]);
    }

    #[test]
    fn scheduler_rejects_duplicate_requests_and_invalid_duration() {
        let mut scheduler = ForegroundScheduler::new();
        assert!(matches!(
            scheduler.request(LeaseRequest::normal("i-1", 0), 0),
            Err(RuntimeError::InvalidLeaseDuration)
        ));

        scheduler
            .request(LeaseRequest::normal("i-1", 500), 0)
            .expect("授予 i-1");
        assert!(matches!(
            scheduler.request(LeaseRequest::normal("i-1", 500), 10),
            Err(RuntimeError::LeaseAlreadyRequested(_))
        ));

        scheduler
            .request(LeaseRequest::normal("i-2", 500), 10)
            .expect("排队 i-2");
        assert!(matches!(
            scheduler.request(LeaseRequest::normal("i-2", 500), 20),
            Err(RuntimeError::LeaseAlreadyRequested(_))
        ));
    }

    #[test]
    fn scheduler_rejects_release_from_a_non_holder() {
        let mut scheduler = ForegroundScheduler::new();
        let lease = match scheduler
            .request(LeaseRequest::normal("i-1", 500), 0)
            .expect("授予 i-1")
        {
            LeaseDecision::Granted(lease) => lease,
            LeaseDecision::Queued => panic!("应授予"),
        };

        assert!(matches!(
            scheduler.release(&id("i-2"), 100),
            Err(RuntimeError::LeaseNotHeld(_))
        ));
        assert_eq!(scheduler.active(), Some(&lease));
    }

    #[test]
    fn watchdog_tick_releases_expired_lease_and_hands_off() {
        let mut scheduler = ForegroundScheduler::new();
        scheduler
            .request(LeaseRequest::normal("i-1", 500), 1_000)
            .expect("授予 i-1");
        scheduler
            .request(LeaseRequest::normal("i-2", 500), 1_000)
            .expect("排队 i-2");

        assert!(scheduler.tick(1_499).is_none());
        assert_eq!(
            scheduler.active().map(|lease| &lease.instance_id),
            Some(&id("i-1"))
        );

        let step = scheduler.tick(1_500).expect("租约到期");
        assert_eq!(
            step.released.as_ref().map(|lease| &lease.instance_id),
            Some(&id("i-1"))
        );
        let granted = step.granted.expect("应转交给 i-2");
        assert_eq!(granted.instance_id, id("i-2"));
        assert_eq!(granted.granted_at_ms, 1_500);
        assert_eq!(granted.expires_at_ms, 2_000);
        assert_eq!(scheduler.active(), Some(&granted));
    }

    #[test]
    fn watchdog_tick_without_waiters_leaves_the_scheduler_idle() {
        let mut scheduler = ForegroundScheduler::new();
        scheduler
            .request(LeaseRequest::normal("i-1", 500), 0)
            .expect("授予 i-1");

        let step = scheduler.tick(500).expect("租约到期");
        assert!(step.released.is_some());
        assert!(step.granted.is_none());
        assert!(scheduler.active().is_none());
        assert!(scheduler.tick(600).is_none());
    }

    #[test]
    fn cancel_removes_a_queued_request() {
        let mut scheduler = ForegroundScheduler::new();
        scheduler
            .request(LeaseRequest::normal("i-1", 500), 0)
            .expect("授予 i-1");
        scheduler
            .request(LeaseRequest::normal("i-2", 500), 0)
            .expect("排队 i-2");

        let step = scheduler.cancel(&id("i-2"), 10);
        assert!(step.released.is_none());
        assert!(step.granted.is_none());
        assert!(!scheduler.is_queued(&id("i-2")));

        let step = scheduler.release(&id("i-1"), 20).expect("释放 i-1");
        assert!(step.granted.is_none());
    }

    #[test]
    fn cancel_releases_a_held_lease_and_hands_off() {
        let mut scheduler = ForegroundScheduler::new();
        scheduler
            .request(LeaseRequest::normal("i-1", 500), 0)
            .expect("授予 i-1");
        scheduler
            .request(LeaseRequest::normal("i-2", 500), 0)
            .expect("排队 i-2");

        let step = scheduler.cancel(&id("i-1"), 100);
        assert_eq!(
            step.released.as_ref().map(|lease| &lease.instance_id),
            Some(&id("i-1"))
        );
        let granted = step.granted.expect("应转交给 i-2");
        assert_eq!(granted.instance_id, id("i-2"));
        assert_eq!(granted.granted_at_ms, 100);
        assert_eq!(scheduler.active(), Some(&granted));
    }

    #[test]
    fn cancel_of_an_unknown_instance_is_a_no_op() {
        let mut scheduler = ForegroundScheduler::new();
        let step = scheduler.cancel(&id("missing"), 0);
        assert_eq!(step, LeaseStep::default());
    }
}
