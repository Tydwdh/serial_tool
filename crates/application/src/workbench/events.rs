//! Bus-facing values owned by the application.
//!
//! `EventSink` publishes application events, `TransportEndpoint` exposes only
//! sending to background jobs, and `UiEventSubscriptions` hands presentation
//! code pre-defined event streams. None of them expose `DataBus` or the
//! transport manager itself.

use tool_core::LogLevel;
use tool_databus::{DataBus, TopicFilter};
use tool_transport::TransportManager;

use super::Workbench;
use crate::send_plan;

/// Application-owned handle for publishing an application event.
///
/// The underlying bus remains an implementation detail of `Workbench`; callers
/// only receive a cloneable publisher and cannot access transport state
/// through it.
#[derive(Clone)]
pub struct EventSink {
    bus: DataBus,
}

impl EventSink {
    pub fn publish(&self, event: tool_core::Event) {
        self.bus.publish(event);
    }
}

impl tool_databus::EventPublisher for EventSink {
    fn publish_event(&self, event: tool_core::Event) {
        self.publish(event);
    }
}

/// Application-owned transport endpoint used by long-lived presentation jobs.
///
/// It intentionally exposes only sending, not the transport manager itself.
#[derive(Clone)]
pub struct TransportEndpoint {
    transport: TransportManager,
}

/// UI 需要的应用事件订阅集合。订阅由 Application 创建，UI 只能消费已经
/// 定义好的事件流，不能自行访问 Application 的内部总线。
pub struct UiEventSubscriptions {
    file_browse: tool_databus::Subscription,
    contribution_set_value: tool_databus::Subscription,
    set_status: tool_databus::Subscription,
    serial_closed: tool_databus::Subscription,
}

impl UiEventSubscriptions {
    pub fn try_file_browse(&self) -> Option<tool_core::Event> {
        self.file_browse.try_recv()
    }

    pub fn drain_contribution_set_value(&self, limit: usize) -> Vec<tool_core::Event> {
        self.contribution_set_value.drain_limited(limit)
    }

    pub fn drain_status(&self, limit: usize) -> Vec<tool_core::Event> {
        self.set_status.drain_limited(limit)
    }

    /// 端口关闭/失联事件（`transport.serial.closed`）。
    ///
    /// 这是 UI 唯一能区分「用户关了端口」与「设备被拔/链路失效」的信号：
    /// 两者在 `status_port` 上都是 `open: false`，只有 `reason` 分得开。
    pub fn drain_serial_disconnects(&self, limit: usize) -> Vec<tool_transport::SerialClosed> {
        self.serial_closed
            .drain_limited(limit)
            .iter()
            .filter_map(tool_transport::serial_closed_from_event)
            .collect()
    }
}

impl TransportEndpoint {
    /// 周期发送等后台 job 的投递入口。签名不变，但内部不再自己判定「HEX 怎么解、
    /// 换行加在哪」：命令由 `send_plan::send_command` 构造、字节由 `send_plan::plan_send`
    /// 解码，与 `Workbench::dispatch_send`（点一次发送）同一份规则。
    ///
    /// `plan_send` 的 `is_network` 实参在本端点恒为 `false` 且不改变行为：那个标志只决定
    /// `PlannedSend::task_kind`（任务队列的标签），而本端点两条路径都是 `send_to(port_name, bytes)`，
    /// 真正的后端由 `TransportManager` 按端口名选。走哪个后端在这里判定过一次就是第二份规则。
    pub fn send(
        &self,
        port_name: &str,
        input: &str,
        hex_mode: bool,
        line_ending: &str,
        hex_strict: bool,
    ) -> Result<(), String> {
        let command = send_plan::send_command(port_name, input, hex_mode, line_ending, hex_strict);
        let plan = send_plan::plan_send(&command, false).map_err(|error| error.to_string())?;
        self.transport
            .send_to(port_name, plan.bytes)
            .map_err(|error| tool_transport::translate_error(&error))
    }
}

impl Workbench {
    /// 发布应用事件。UI/runtime 不需要持有 DataBus 或其他业务管理器。
    pub fn publish_event(&self, event: tool_core::Event) {
        self.bus.publish(event);
    }

    pub fn event_sink(&self) -> EventSink {
        EventSink {
            bus: self.bus.clone(),
        }
    }

    pub fn subscribe_ui_events(&self) -> UiEventSubscriptions {
        UiEventSubscriptions {
            file_browse: self.bus.subscribe_lossy_bounded(
                TopicFilter::exact(tool_core::topics::UI_FORM_FILE_BROWSE),
                1024,
            ),
            contribution_set_value: self.bus.subscribe_lossy_bounded(
                TopicFilter::exact(tool_core::topics::UI_CONTRIBUTION_SET_VALUE),
                1024,
            ),
            set_status: self.bus.subscribe_lossy_bounded(
                TopicFilter::exact(tool_core::topics::UI_SET_STATUS),
                1024,
            ),
            serial_closed: self
                .bus
                .subscribe_lossy_bounded(TopicFilter::exact(tool_core::topics::SERIAL_CLOSED), 128),
        }
    }

    /// 为后台 presentation job 创建一个只具备发送能力的端点。
    pub fn transport_endpoint(&self) -> TransportEndpoint {
        TransportEndpoint {
            transport: self.transport.clone(),
        }
    }

    pub fn log(&self, lv: LogLevel, msg: impl Into<String>) {
        self.bus
            .publish(tool_core::Event::system_log(lv, "app", msg.into()));
    }
}
