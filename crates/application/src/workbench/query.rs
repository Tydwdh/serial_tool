//! Read-only projections of workbench state.
//!
//! Every method here borrows `&self` and returns an owned DTO; presentation
//! code never reaches into `TransportManager`, `PluginManager`, or `TaskManager`
//! directly.

use tool_platform::{PortId, SerialSettings};

use super::Workbench;
use crate::query::PluginView;
use crate::task::TaskSnapshot;
use crate::transport::{PortStatusView, PortView, SerialConfigView, TransportView};

impl Workbench {
    pub fn task_snapshots(&self) -> Vec<TaskSnapshot> {
        self.tasks.snapshots()
    }

    pub fn perf_snapshot(&self) -> crate::perf::ApplicationPerfSnapshot {
        crate::perf::ApplicationPerfSnapshot {
            databus: self.bus.perf_snapshot(),
        }
    }

    pub fn has_active_task_kind(&self, kind: &str) -> bool {
        self.tasks.snapshots().iter().any(|snapshot| {
            snapshot.kind == kind
                && matches!(
                    snapshot.state,
                    crate::task::TaskState::Pending | crate::task::TaskState::Running
                )
        })
    }

    pub fn query_transport(&self) -> TransportView {
        let statuses: Vec<PortStatusView> = self
            .transport
            .status_all()
            .into_iter()
            .map(PortStatusView::from)
            .collect();
        let selected = self.selected_port.as_deref();
        let selected_status = selected.and_then(|port| {
            statuses
                .iter()
                .find(|status| status.port_name.as_deref() == Some(port))
        });
        let mut view = TransportView::new(tool_platform::TransportCapabilities::NATIVE_SERIAL);
        view.ports = self.ports.iter().cloned().map(PortView::from).collect();
        view.open_ports = self.transport.open_ports();
        let connected = selected_status
            .filter(|status| status.open)
            .and_then(|_| selected.map(|port| PortId::new(port.to_owned())));
        let connecting = selected_status.is_some_and(|status| status.connecting);
        view.statuses = statuses;
        view.connected = connected;
        view.connecting = connecting;
        view.settings = self.platform_serial_settings();
        view.config = SerialConfigView {
            port_name: self.selected_port.clone().unwrap_or_default(),
            baud_rate: view.settings.baud_rate,
            data_bits: self.app_config.data_bits.clone(),
            stop_bits: self.app_config.stop_bits.clone(),
            parity: self.app_config.parity.clone(),
        };
        view.auto_reconnect = self.app_config.auto_reconnect;
        view
    }

    pub fn query_plugins(&self) -> PluginView {
        PluginView {
            summaries: self
                .plugin_manager
                .summaries()
                .into_iter()
                .map(Into::into)
                .collect(),
            diagnostics: self
                .plugin_manager
                .diagnostics()
                .iter()
                .cloned()
                .map(Into::into)
                .collect(),
        }
    }

    /// Persisted plugin enablement is application state, not a UI config
    /// implementation detail.  The Native composition uses this projection
    /// during startup to turn discovered plugins into running plugins.
    pub fn query_enabled_plugin_ids(&self) -> Vec<String> {
        self.app_config.enabled_plugins.clone()
    }

    pub fn open_port_names(&self) -> Vec<String> {
        self.transport.open_ports()
    }

    pub fn transport_status(&self, port: &str) -> PortStatusView {
        self.transport.status_port(port).into()
    }

    pub fn serial_settings(&self) -> SerialSettings {
        self.platform_serial_settings()
    }

    pub fn plugin_state(&self, plugin_id: &str) -> Option<crate::query::PluginStateView> {
        self.plugin_manager.plugin_state(plugin_id).map(Into::into)
    }

    pub fn plugin_ids(&self) -> Vec<String> {
        self.plugin_manager.plugin_ids()
    }
}
