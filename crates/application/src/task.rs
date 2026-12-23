//! 统一后台任务模型。
//!
//! 所有可能执行文件 IO、串口 IO 或大量数据处理的应用操作，都通过这里
//! 产生 `TaskId`，由 worker 线程执行，再把 `AppEvent` 投递回 Workbench。

use std::collections::BTreeMap;
use std::panic::{AssertUnwindSafe, catch_unwind};
use std::sync::{
    Arc, Mutex,
    atomic::{AtomicBool, AtomicU64, Ordering},
};

use crossbeam_channel::{Receiver, Sender, unbounded};
use tool_extension::PluginScan;
use tool_platform::storage::FileHandle;
use tool_platform::{PortDescriptor, PortId};
use tool_transport::SerialPortDescriptor;

use crate::task_model::prune_finished_snapshots;
pub use crate::task_model::{TaskId, TaskKind, TaskSnapshot, TaskState};

/// worker 完成后交给 UI/Workbench 应用的结果。
#[derive(Debug)]
pub enum TaskResult {
    PortsRefreshed(Vec<SerialPortDescriptor>),
    PlatformPortsRefreshed(Vec<PortDescriptor>),
    Connected { port_name: String },
    Disconnected { port_name: String },
    Reconnected { port_name: String },
    TransportConnected { port: PortId },
    TransportDisconnected { port: PortId },
    TransportSent { port: PortId, bytes: usize },
    TransportSignalChanged { port: PortId },
    PluginsDiscovered(PluginScan),
    FileExported { file: FileHandle },
}

#[derive(Debug)]
pub enum AppEvent {
    TaskStateChanged { snapshot: TaskSnapshot },
    TaskCompleted { id: TaskId, result: TaskResult },
    TaskFailed { id: TaskId, error: String },
    TaskCancelled { id: TaskId },
}

/// worker 可轮询的取消令牌。
#[derive(Debug, Clone)]
pub struct TaskContext {
    id: TaskId,
    cancelled: Arc<AtomicBool>,
}

impl TaskContext {
    pub fn id(&self) -> TaskId {
        self.id
    }

    pub fn is_cancelled(&self) -> bool {
        self.cancelled.load(Ordering::Relaxed)
    }

    pub fn check_cancelled(&self) -> Result<(), TaskCancelled> {
        if self.is_cancelled() {
            Err(TaskCancelled)
        } else {
            Ok(())
        }
    }
}

#[derive(Debug, Clone, Copy)]
pub struct TaskCancelled;

struct TaskControl {
    cancelled: Arc<AtomicBool>,
}

type TaskWork = Box<dyn FnOnce(TaskContext) -> Result<TaskResult, String> + Send + 'static>;
type WakeHook = Arc<dyn Fn() + Send + Sync>;
type SharedWakeHook = Arc<Mutex<Option<WakeHook>>>;

fn notify_wake(wake_hook: &SharedWakeHook) {
    let hook = wake_hook.lock().ok().and_then(|guard| guard.clone());
    if let Some(hook) = hook {
        hook();
    }
}

struct OrderedTask {
    id: TaskId,
    kind: String,
    context: TaskContext,
    work: TaskWork,
    events: Sender<AppEvent>,
    wake_hook: SharedWakeHook,
}

fn run_task(
    id: TaskId,
    kind: String,
    context: TaskContext,
    work: TaskWork,
    events: Sender<AppEvent>,
    wake_hook: SharedWakeHook,
) {
    let _ = events.send(AppEvent::TaskStateChanged {
        snapshot: TaskSnapshot {
            id,
            kind,
            state: TaskState::Running,
            message: "后台任务运行中".to_owned(),
        },
    });
    notify_wake(&wake_hook);

    // A queued transport task can be cancelled before it reaches its per-port
    // runner. Do not start the I/O in that case.
    if context.is_cancelled() {
        let _ = events.send(AppEvent::TaskCancelled { id });
        notify_wake(&wake_hook);
        return;
    }

    let outcome = catch_unwind(AssertUnwindSafe(|| work(context.clone())));
    match outcome {
        Ok(Ok(_result)) if context.is_cancelled() => {
            let _ = events.send(AppEvent::TaskCancelled { id });
        }
        Ok(Ok(result)) => {
            let _ = events.send(AppEvent::TaskCompleted { id, result });
        }
        Ok(Err(_error)) if context.is_cancelled() => {
            let _ = events.send(AppEvent::TaskCancelled { id });
        }
        Ok(Err(error)) => {
            let _ = events.send(AppEvent::TaskFailed { id, error });
        }
        Err(_) => {
            let _ = events.send(AppEvent::TaskFailed {
                id,
                error: "后台任务线程异常退出".to_owned(),
            });
        }
    }
    notify_wake(&wake_hook);
}

/// Workbench 持有的任务调度器。它本身只在 UI 线程访问，worker 只持有 channel
/// 和取消令牌，因此不会把 Workbench 或任何 UI 状态跨线程借出。
pub struct TaskManager {
    next_id: AtomicU64,
    events_tx: Sender<AppEvent>,
    events_rx: Receiver<AppEvent>,
    snapshots: BTreeMap<TaskId, TaskSnapshot>,
    controls: BTreeMap<TaskId, TaskControl>,
    ordered_queues: BTreeMap<String, Sender<OrderedTask>>,
    wake_hook: SharedWakeHook,
}

impl Default for TaskManager {
    fn default() -> Self {
        Self::new()
    }
}

impl TaskManager {
    pub fn new() -> Self {
        let (events_tx, events_rx) = unbounded();
        Self {
            next_id: AtomicU64::new(1),
            events_tx,
            events_rx,
            snapshots: BTreeMap::new(),
            controls: BTreeMap::new(),
            ordered_queues: BTreeMap::new(),
            wake_hook: Arc::new(Mutex::new(None)),
        }
    }

    /// 设置后台任务状态变化时的唤醒回调。
    pub fn set_wake_hook(&self, hook: WakeHook) {
        if let Ok(mut guard) = self.wake_hook.lock() {
            *guard = Some(hook);
        }
    }

    /// 统一登记一个任务：分配 id、写入 `Pending` 快照、登记取消令牌。
    ///
    /// `spawn` 与 `spawn_ordered` 只有在「谁执行」上不同（起线程 vs 投进 per-port
    /// 有序队列），登记必须同源，否则两条路径的初始状态会各自漂移。
    fn register(&mut self, kind: &str) -> (TaskId, TaskContext) {
        let id = TaskId(self.next_id.fetch_add(1, Ordering::Relaxed));
        let cancelled = Arc::new(AtomicBool::new(false));
        let context = TaskContext {
            id,
            cancelled: Arc::clone(&cancelled),
        };
        self.snapshots.insert(
            id,
            TaskSnapshot {
                id,
                kind: kind.to_owned(),
                state: TaskState::Pending,
                message: "等待后台任务启动".to_owned(),
            },
        );
        self.controls.insert(id, TaskControl { cancelled });
        (id, context)
    }

    pub fn spawn<F>(&mut self, kind: impl Into<String>, work: F) -> TaskId
    where
        F: FnOnce(TaskContext) -> Result<TaskResult, String> + Send + 'static,
    {
        let kind = kind.into();
        let (id, context) = self.register(&kind);

        let events = self.events_tx.clone();
        let wake_hook = Arc::clone(&self.wake_hook);
        let work: TaskWork = Box::new(work);
        if let Err(error) = std::thread::Builder::new()
            .name(format!("app-task-{}", id.0))
            .spawn(move || {
                run_task(id, kind, context, work, events, wake_hook);
            })
        {
            let _ = self.events_tx.send(AppEvent::TaskFailed {
                id,
                error: format!("启动后台任务失败：{error}"),
            });
            notify_wake(&self.wake_hook);
        }

        id
    }

    /// Submit a task to a FIFO runner identified by `key`.
    ///
    /// Transport commands use the port as the key. The task is submitted from
    /// the UI dispatch thread in command order, while the runner performs the
    /// blocking native operation off the UI thread. This closes the gap where
    /// one OS thread per send could otherwise start A/C/B out of order.
    pub fn spawn_ordered<F>(
        &mut self,
        key: impl Into<String>,
        kind: impl Into<String>,
        work: F,
    ) -> TaskId
    where
        F: FnOnce(TaskContext) -> Result<TaskResult, String> + Send + 'static,
    {
        let key = key.into();
        let kind = kind.into();
        let (id, context) = self.register(&kind);

        let sender = if let Some(sender) = self.ordered_queues.get(&key) {
            sender.clone()
        } else {
            let (sender, receiver) = unbounded::<OrderedTask>();
            let thread_receiver = receiver;
            if let Err(error) = std::thread::Builder::new()
                .name(format!(
                    "app-transport-{}",
                    key.replace([':', '/', '\\'], "_")
                ))
                .spawn(move || {
                    while let Ok(task) = thread_receiver.recv() {
                        run_task(
                            task.id,
                            task.kind,
                            task.context,
                            task.work,
                            task.events,
                            task.wake_hook,
                        );
                    }
                })
            {
                let _ = self.events_tx.send(AppEvent::TaskFailed {
                    id,
                    error: format!("启动后台任务队列失败：{error}"),
                });
                notify_wake(&self.wake_hook);
                return id;
            }
            self.ordered_queues.insert(key, sender.clone());
            sender
        };

        let task = OrderedTask {
            id,
            kind,
            context,
            work: Box::new(work),
            events: self.events_tx.clone(),
            wake_hook: Arc::clone(&self.wake_hook),
        };
        if sender.send(task).is_err() {
            let _ = self.events_tx.send(AppEvent::TaskFailed {
                id,
                error: "后台任务队列已停止".to_owned(),
            });
            notify_wake(&self.wake_hook);
        }
        id
    }

    pub fn cancel(&mut self, id: TaskId) -> bool {
        let Some(control) = self.controls.get(&id) else {
            return false;
        };
        control.cancelled.store(true, Ordering::Relaxed);
        true
    }

    pub fn drain_events(&mut self) -> Vec<AppEvent> {
        let events = self.events_rx.try_iter().collect::<Vec<_>>();
        for event in &events {
            match event {
                AppEvent::TaskStateChanged { snapshot } => {
                    self.snapshots.insert(snapshot.id, snapshot.clone());
                }
                AppEvent::TaskCompleted { id, .. } => {
                    if let Some(snapshot) = self.snapshots.get_mut(id) {
                        snapshot.state = TaskState::Completed;
                        snapshot.message = "后台任务完成".to_owned();
                    }
                    self.controls.remove(id);
                }
                AppEvent::TaskFailed { id, error } => {
                    if let Some(snapshot) = self.snapshots.get_mut(id) {
                        snapshot.state = TaskState::Failed;
                        snapshot.message = error.clone();
                    }
                    self.controls.remove(id);
                }
                AppEvent::TaskCancelled { id } => {
                    if let Some(snapshot) = self.snapshots.get_mut(id) {
                        snapshot.state = TaskState::Cancelled;
                        snapshot.message = "任务已取消".to_owned();
                    }
                    self.controls.remove(id);
                }
            }
        }
        self.prune_finished();
        events
    }

    /// 快照保留上限的淘汰规则在 `task_model::prune_finished_snapshots`（两端共用一份）。
    fn prune_finished(&mut self) {
        prune_finished_snapshots(&mut self.snapshots);
    }

    pub fn snapshots(&self) -> Vec<TaskSnapshot> {
        self.snapshots.values().cloned().collect()
    }

    pub fn active_task_id(&self, kind: &str) -> Option<TaskId> {
        self.snapshots.values().find_map(|snapshot| {
            (snapshot.kind == kind
                && matches!(snapshot.state, TaskState::Pending | TaskState::Running))
            .then_some(snapshot.id)
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn task_transitions_to_completed() {
        let mut manager = TaskManager::new();
        let id = manager.spawn("test", |_context| {
            Ok(TaskResult::FileExported {
                file: FileHandle::named("test.txt"),
            })
        });

        for _ in 0..100 {
            manager.drain_events();
            if manager
                .snapshots()
                .iter()
                .any(|snapshot| snapshot.id == id && snapshot.state == TaskState::Completed)
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("task did not complete");
    }

    #[test]
    fn cancelled_task_reports_cancelled() {
        let mut manager = TaskManager::new();
        let id = manager.spawn("cancel", |context| {
            loop {
                context
                    .check_cancelled()
                    .map_err(|_| "cancelled".to_owned())?;
                std::thread::sleep(std::time::Duration::from_millis(1));
            }
        });
        assert!(manager.cancel(id));

        for _ in 0..100 {
            manager.drain_events();
            if manager
                .snapshots()
                .iter()
                .any(|snapshot| snapshot.id == id && snapshot.state == TaskState::Cancelled)
            {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        panic!("task was not cancelled");
    }

    #[test]
    fn ordered_tasks_run_in_submission_order() {
        let mut manager = TaskManager::new();
        let order = Arc::new(std::sync::Mutex::new(Vec::new()));
        let task_count = 32;
        for index in 0..task_count {
            let order = Arc::clone(&order);
            manager.spawn_ordered("serial:COM1", "send_serial", move |_context| {
                order.lock().unwrap().push(index);
                Ok(TaskResult::FileExported {
                    file: FileHandle::named(format!("{index}.txt")),
                })
            });
        }

        for _ in 0..200 {
            manager.drain_events();
            if order.lock().unwrap().len() == task_count {
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(1));
        }
        assert_eq!(*order.lock().unwrap(), (0..task_count).collect::<Vec<_>>());
    }
}
